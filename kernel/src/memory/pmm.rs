use core::sync::atomic::{AtomicUsize, Ordering};
use limine::memmap::Entry;
use x86_64::PhysAddr;

use super::accounting::{self, PhysicalMemoryClass};

const FRAME_SIZE: usize = 4096;
pub(crate) const MAX_FRAMES: usize = 4 * 1024 * 1024; // 16 GiB (bitmap-tracked region)
const BITMAP_SIZE: usize = MAX_FRAMES / 8;
const MAX_BACKING_FRAMES: usize = 64;

#[derive(Clone, Copy)]
struct BackingReference {
    frame: usize,
    count: usize,
    owner_released: bool,
}

static mut BITMAP: [u8; BITMAP_SIZE] = [0; BITMAP_SIZE];
/// Packed: high 8 bits = PhysicalMemoryClass, low 24 bits = owner PID.
/// FREE sentinel is u32::MAX (all bits set).
static mut FRAME_OWNER: [u32; MAX_FRAMES] = [u32::MAX; MAX_FRAMES];
static mut TOTAL_FRAMES: usize = 0;
static mut FREE_FRAMES: usize = 0;
#[cfg(feature = "boot_resources")]
pub(crate) static BOOT_MIN_FREE: AtomicUsize = AtomicUsize::new(usize::MAX);

// === Diagnostic counters for memory leak detection ===
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static FREE_COUNT: AtomicUsize = AtomicUsize::new(0);

extern "C" {
    static __kernel_start: u8;
    static __kernel_end: u8;
}

pub struct PhysicalMemoryManager {
    scan_cursor: usize,
    backing_references: [Option<BackingReference>; MAX_BACKING_FRAMES],
    #[cfg(feature = "mm2a_test_injection")]
    test_allocations_before_failure: Option<usize>,
}

pub const PMM_OWNER_FREE: u32 = u32::MAX;
pub const PMM_OWNER_KERNEL: u32 = 0;

const OWNER_PID_MASK: u32 = 0x00FF_FFFF;
const OWNER_CLASS_SHIFT: u32 = 24;

#[inline]
fn pack_owner(owner_pid: u32, class: PhysicalMemoryClass) -> u32 {
    ((class.as_u8() as u32) << OWNER_CLASS_SHIFT) | (owner_pid & OWNER_PID_MASK)
}

#[inline]
fn unpack_pid(packed: u32) -> u32 {
    packed & OWNER_PID_MASK
}

#[inline]
fn unpack_class(packed: u32) -> PhysicalMemoryClass {
    PhysicalMemoryClass::from_u8((packed >> OWNER_CLASS_SHIFT) as u8)
        .unwrap_or(PhysicalMemoryClass::OtherAccounted)
}

#[derive(Clone, Copy, Debug)]
pub struct KernelReservedSpan {
    pub phys_start: u64,
    pub phys_end: u64,
    pub frame_count: usize,
}

impl PhysicalMemoryManager {
    pub const fn new() -> Self {
        Self {
            scan_cursor: 0,
            backing_references: [None; MAX_BACKING_FRAMES],
            #[cfg(feature = "mm2a_test_injection")]
            test_allocations_before_failure: None,
        }
    }

    /// Initialize from Limine memory map entries.
    /// SAFETY: Must be called exactly once before any alloc/free operations.
    pub unsafe fn init(&mut self, entries: &[&Entry], kernel_span: KernelReservedSpan) {
        // Mark all as used initially (not free; class will be set for kernel span only).
        BITMAP.fill(0xFF);
        FRAME_OWNER.fill(PMM_OWNER_FREE);

        let mut total = 0usize;
        let mut free = 0usize;
        let mut installed: u64 = 0;
        let mut usable: u64 = 0;
        let mut reserved_firmware: u64 = 0;

        for entry in entries {
            let len = entry.length;
            // Count only ranges identified as RAM. Reserved ranges can
            // describe address space rather than installed memory.
            match entry.type_ {
                limine::memmap::MEMMAP_USABLE
                | limine::memmap::MEMMAP_BOOTLOADER_RECLAIMABLE
                | limine::memmap::MEMMAP_ACPI_RECLAIMABLE
                | limine::memmap::MEMMAP_ACPI_NVS
                | limine::memmap::MEMMAP_BAD_MEMORY
                | limine::memmap::MEMMAP_EXECUTABLE_AND_MODULES => {
                    installed = installed.saturating_add(len);
                }
                _ => {
                    // Framebuffer / MMIO etc.: do not count as ordinary RAM.
                }
            }
            if entry.type_ == limine::memmap::MEMMAP_RESERVED
                || entry.type_ == limine::memmap::MEMMAP_BAD_MEMORY
            {
                reserved_firmware = reserved_firmware.saturating_add(len);
            }

            if entry.type_ == limine::memmap::MEMMAP_USABLE {
                usable = usable.saturating_add(len);
                let start_frame = (entry.base / FRAME_SIZE as u64) as usize;
                let end_frame = ((entry.base + entry.length + FRAME_SIZE as u64 - 1)
                    / FRAME_SIZE as u64) as usize;

                for f in start_frame..end_frame {
                    // Only frames the bitmap can actually track count toward
                    // total/free. Counting frames beyond MAX_FRAMES in `total`
                    // (but never in `free`, since the bitmap can't represent
                    // them) would make `used = total - free` report that RAM as
                    // permanently allocated — the source of the bogus ~80% on
                    // machines with more than MAX_FRAMES of RAM.
                    if f < MAX_FRAMES {
                        BITMAP[f / 8] &= !(1 << (f % 8));
                        FRAME_OWNER[f] = PMM_OWNER_FREE;
                        free += 1;
                        total += 1;
                    }
                }
            }
        }

        accounting::set_installed_bytes(installed.max(usable));
        accounting::set_reserved_firmware_bytes(reserved_firmware);

        let start_frame = kernel_span.phys_start as usize / FRAME_SIZE;
        let end_frame = (kernel_span.phys_end as usize).div_ceil(FRAME_SIZE);

        // The managed accounting domain includes the pinned image. Count its
        // tracked frames in total exactly once, but never in the free pool.
        let mut kernel_managed_frames = 0u64;
        for f in start_frame..end_frame {
            if f < MAX_FRAMES {
                let was_free = BITMAP[f / 8] & (1 << (f % 8)) == 0;
                if was_free {
                    free -= 1;
                } else {
                    total += 1;
                }
                kernel_managed_frames += 1;
                BITMAP[f / 8] |= 1 << (f % 8);
                FRAME_OWNER[f] =
                    pack_owner(PMM_OWNER_KERNEL, PhysicalMemoryClass::ReservedKernelImage);
            }
        }
        accounting::note_alloc(
            PhysicalMemoryClass::ReservedKernelImage,
            kernel_managed_frames,
        );

        TOTAL_FRAMES = total;
        FREE_FRAMES = free;
        #[cfg(feature = "boot_resources")]
        BOOT_MIN_FREE.store(free, Ordering::Relaxed);
    }

    /// Allocate one 4 KiB physical frame. Returns physical address.
    /// Default class: OtherAccounted (callers that know better should use
    /// `alloc_frame_class` / `alloc_frame_owned_class`).
    pub fn alloc_frame(&mut self) -> Option<PhysAddr> {
        self.alloc_frame_owned_class(PMM_OWNER_KERNEL, PhysicalMemoryClass::OtherAccounted)
    }

    /// Allocate one frame with an explicit primary accounting class.
    pub fn alloc_frame_class(&mut self, class: PhysicalMemoryClass) -> Option<PhysAddr> {
        self.alloc_frame_owned_class(PMM_OWNER_KERNEL, class)
    }

    /// Allocate one 4 KiB physical frame and record an owner PID.
    /// Default class for process-owned frames: UserPrivate.
    pub fn alloc_frame_owned(&mut self, owner_pid: u32) -> Option<PhysAddr> {
        self.alloc_frame_owned_class(owner_pid, PhysicalMemoryClass::UserPrivate)
    }

    /// Allocate one frame with owner PID and primary accounting class.
    pub fn alloc_frame_owned_class(
        &mut self,
        owner_pid: u32,
        class: PhysicalMemoryClass,
    ) -> Option<PhysAddr> {
        #[cfg(feature = "mm2a_test_injection")]
        if let Some(remaining) = self.test_allocations_before_failure.as_mut() {
            if *remaining == 0 {
                return None;
            }
            *remaining -= 1;
        }

        let free = unsafe { FREE_FRAMES };
        if free == 0 {
            return None;
        }

        unsafe {
            let cursor = self.scan_cursor;
            let (left, right) = BITMAP.split_at_mut(cursor);

            // First pass: scan from cursor to end
            for (rel_idx, byte) in right.iter_mut().enumerate() {
                if *byte != 0xFF {
                    let byte_idx = cursor + rel_idx;
                    for bit in 0..8 {
                        if *byte & (1 << bit) == 0 {
                            return self.claim_frame(byte_idx, bit, owner_pid, class);
                        }
                    }
                }
            }

            // Second pass: wrap around and scan from 0 to cursor
            for (byte_idx, byte) in left.iter_mut().enumerate() {
                if *byte != 0xFF {
                    for bit in 0..8 {
                        if *byte & (1 << bit) == 0 {
                            return self.claim_frame(byte_idx, bit, owner_pid, class);
                        }
                    }
                }
            }
        }

        None
    }

    #[cfg(feature = "mm2a_test_injection")]
    pub fn fail_test_allocations_after(&mut self, successful_allocations: usize) {
        self.test_allocations_before_failure = Some(successful_allocations);
    }

    #[cfg(feature = "mm2a_test_injection")]
    pub fn clear_test_allocation_failure(&mut self) {
        self.test_allocations_before_failure = None;
    }

    unsafe fn claim_frame(
        &mut self,
        byte_idx: usize,
        bit: usize,
        owner_pid: u32,
        class: PhysicalMemoryClass,
    ) -> Option<PhysAddr> {
        let frame = byte_idx * 8 + bit;
        #[cfg(all(debug_assertions, feature = "kfp2a2_fault_test"))]
        kfp_event(frame as u64 * FRAME_SIZE as u64, false);
        BITMAP[byte_idx] |= 1 << bit;
        FRAME_OWNER[frame] = pack_owner(owner_pid, class);
        FREE_FRAMES -= 1;
        #[cfg(feature = "boot_resources")]
        BOOT_MIN_FREE.fetch_min(FREE_FRAMES, Ordering::Relaxed);
        self.scan_cursor = byte_idx;
        accounting::note_alloc(class, 1);
        #[cfg(all(
            debug_assertions,
            any(feature = "fastlane_census_trace", feature = "quota_lifecycle_test")
        ))]
        super::census_trace::physical(
            super::census_trace::CLAIM,
            frame as u64 * FRAME_SIZE as u64,
            class.as_u8(),
            owner_pid,
            class.as_u8(),
        );
        let count = ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        if cfg!(feature = "verbose_diag") && (count % 100 == 0 || count < 10) {
            crate::serial_println!(
                "[PMM] ALLOC #{} addr={:#x} free_now={} class={}",
                count + 1,
                frame as u64 * FRAME_SIZE as u64,
                FREE_FRAMES,
                class.as_u8()
            );
        }
        #[cfg(feature = "authenticated_exec_test")]
        crate::capability::exec_retirement_trace::physical(
            frame as u64 * FRAME_SIZE as u64,
            "claim",
            class.as_u8(),
        );
        #[cfg(all(debug_assertions, feature = "fastlane_mapping_test"))]
        crate::capability::mapping_trace::physical(frame as u64 * FRAME_SIZE as u64, "claim");
        Some(PhysAddr::new(frame as u64 * FRAME_SIZE as u64))
    }

    /// Private evidence allocation of one *already free* retired fixture frame.
    /// Does not move scan_cursor or change the ordinary search policy. The sole
    /// caller derives the address from its authorized retired channel, never
    /// from a user-supplied physical address. Caller holds PMM.
    #[cfg(all(debug_assertions, feature = "restricted_remote_test"))]
    pub(crate) fn claim_retired_test_frame(&mut self, address: u64) -> Option<PhysAddr> {
        let frame = usize::try_from(address / FRAME_SIZE as u64).ok()?;
        if address & 4095 != 0 || frame >= MAX_FRAMES {
            return None;
        }
        unsafe {
            if BITMAP[frame / 8] & (1 << (frame % 8)) != 0 || FRAME_OWNER[frame] != PMM_OWNER_FREE {
                return None;
            }
            let cursor = self.scan_cursor;
            let result = self.claim_frame(
                frame / 8,
                frame % 8,
                PMM_OWNER_KERNEL,
                PhysicalMemoryClass::KernelCore,
            );
            self.scan_cursor = cursor;
            result
        }
    }

    /// Allocate `count` physically-contiguous 4 KiB frames.
    /// Returns the physical address of the first frame on success.
    pub fn alloc_frames(&mut self, count: usize) -> Option<PhysAddr> {
        self.alloc_frames_owned_class(count, PMM_OWNER_KERNEL, PhysicalMemoryClass::OtherAccounted)
    }

    pub fn alloc_frames_class(
        &mut self,
        count: usize,
        class: PhysicalMemoryClass,
    ) -> Option<PhysAddr> {
        self.alloc_frames_owned_class(count, PMM_OWNER_KERNEL, class)
    }

    /// Allocate `count` physically-contiguous 4 KiB frames and record an owner PID.
    pub fn alloc_frames_owned(&mut self, count: usize, owner_pid: u32) -> Option<PhysAddr> {
        self.alloc_frames_owned_class(count, owner_pid, PhysicalMemoryClass::UserPrivate)
    }

    pub fn alloc_frames_owned_class(
        &mut self,
        count: usize,
        owner_pid: u32,
        class: PhysicalMemoryClass,
    ) -> Option<PhysAddr> {
        if count == 0 {
            return None;
        }
        let total = unsafe { TOTAL_FRAMES };
        'search: for start in 0..total {
            let end = start + count;
            if end > total {
                break;
            }
            // Verify all frames in [start, end) are free
            for f in start..end {
                // SAFETY: BITMAP is only mutated under PMM lock (single-threaded kernel).
                if unsafe { BITMAP[f / 8] & (1 << (f % 8)) != 0 } {
                    continue 'search;
                }
            }
            // Mark all frames as allocated
            for f in start..end {
                // SAFETY: same as above.
                unsafe {
                    BITMAP[f / 8] |= 1 << (f % 8);
                    FRAME_OWNER[f] = pack_owner(owner_pid, class);
                    FREE_FRAMES -= 1;
                    #[cfg(all(
                        debug_assertions,
                        any(feature = "fastlane_census_trace", feature = "quota_lifecycle_test")
                    ))]
                    super::census_trace::physical(
                        super::census_trace::CLAIM,
                        f as u64 * FRAME_SIZE as u64,
                        class.as_u8(),
                        owner_pid,
                        class.as_u8(),
                    );
                }
            }
            accounting::note_alloc(class, count as u64);
            #[cfg(feature = "boot_resources")]
            BOOT_MIN_FREE.fetch_min(unsafe { FREE_FRAMES }, Ordering::Relaxed);
            return Some(PhysAddr::new(start as u64 * FRAME_SIZE as u64));
        }
        None
    }

    pub(crate) fn backing_reference_count(&self) -> usize {
        self.backing_references.iter().flatten().map(|reference| reference.count as usize).sum()
    }

    /// Retain a batch of private frames. The caller must hold the provider's
    /// VM identity stable from translation through this call.
    #[allow(dead_code)]
    pub(crate) fn retain_backing_frames(&mut self, owner: u32, frames: &[PhysAddr]) -> bool {
        if owner == PMM_OWNER_KERNEL || frames.is_empty() || frames.len() > MAX_BACKING_FRAMES {
            return false;
        }
        for (index, &address) in frames.iter().enumerate() {
            if !self.retain_backing_frame(owner, address) {
                for &retained in frames[..index].iter().rev() {
                    self.release_backing_frame(retained);
                }
                return false;
            }
        }
        true
    }

    fn retain_backing_frame(&mut self, owner: u32, address: PhysAddr) -> bool {
        if address.as_u64() % FRAME_SIZE as u64 != 0
            || self.owner_of(address) != Some(owner)
            || self.class_of(address) != Some(PhysicalMemoryClass::UserPrivate)
        {
            return false;
        }
        let frame = (address.as_u64() / FRAME_SIZE as u64) as usize;
        if let Some(reference) = self.backing_references.iter_mut().flatten().find(|r| r.frame == frame) {
            if reference.owner_released {
                return false;
            }
            let Some(count) = reference.count.checked_add(1) else {
                return false;
            };
            reference.count = count;
            return true;
        }
        let Some(slot) = self.backing_references.iter_mut().find(|slot| slot.is_none()) else {
            return false;
        };
        *slot = Some(BackingReference { frame, count: 1, owner_released: false });
        true
    }

    /// The caller releases these references before relinquishing the VFS hold.
    #[allow(dead_code)]
    pub(crate) fn release_backing_frames(&mut self, frames: &[PhysAddr]) {
        for &address in frames.iter().rev() {
            self.release_backing_frame(address);
        }
    }

    fn release_backing_frame(&mut self, address: PhysAddr) {
        assert_eq!(address.as_u64() % FRAME_SIZE as u64, 0, "unaligned backing release");
        let frame = (address.as_u64() / FRAME_SIZE as u64) as usize;
        let slot = self.backing_references.iter_mut().find(|slot| {
            slot.is_some_and(|reference| reference.frame == frame)
        }).expect("backing reference must be live");
        let reference = slot.as_mut().unwrap();
        reference.count -= 1;
        if reference.count == 0 {
            let owner_released = reference.owner_released;
            *slot = None;
            if owner_released {
                self.free_frame(address);
            }
        }
    }

    /// Release the allocation owner. Physical reuse waits for backing references.
    #[allow(dead_code)]
    pub fn free_frame(&mut self, addr: PhysAddr) {
        let frame = (addr.as_u64() / FRAME_SIZE as u64) as usize;
        if let Some(reference) = self.backing_references.iter_mut().flatten().find(|r| r.frame == frame) {
            assert!(!reference.owner_released, "duplicate owner release for retained frame");
            reference.owner_released = true;
            return;
        }
        #[cfg(all(debug_assertions, feature = "kfp2a2_fault_test"))]
        unsafe { kfp_event(addr.as_u64(), true); }
        if frame < MAX_FRAMES {
            unsafe {
                let packed = FRAME_OWNER[frame];
                if packed != PMM_OWNER_FREE {
                    let class = unpack_class(packed);
                    #[cfg(all(
                        debug_assertions,
                        any(feature = "fastlane_census_trace", feature = "quota_lifecycle_test")
                    ))]
                    super::census_trace::physical(
                        super::census_trace::FREE,
                        addr.as_u64(),
                        class.as_u8(),
                        unpack_pid(packed),
                        0,
                    );
                    accounting::note_free(class, 1);
                }
                BITMAP[frame / 8] &= !(1 << (frame % 8));
                FRAME_OWNER[frame] = PMM_OWNER_FREE;
                FREE_FRAMES += 1;
            }
            #[cfg(feature = "authenticated_exec_test")]
            crate::capability::exec_retirement_trace::physical(
                addr.as_u64(),
                "free",
                PhysicalMemoryClass::Free.as_u8(),
            );
            #[cfg(all(debug_assertions, feature = "fastlane_mapping_test"))]
            crate::capability::mapping_trace::physical(addr.as_u64(), "free");
            let count = FREE_COUNT.fetch_add(1, Ordering::Relaxed);
            if cfg!(feature = "verbose_diag") && (count % 100 == 0 || count < 10) {
                crate::serial_println!(
                    "[PMM] FREE #{} addr={:#x} free_now={}",
                    count + 1,
                    addr.as_u64(),
                    unsafe { FREE_FRAMES }
                );
            }
        }
    }

    /// Explicit class transition for an allocated frame that stays allocated.
    pub fn reclass_frame(&mut self, addr: PhysAddr, new_class: PhysicalMemoryClass) {
        let frame = (addr.as_u64() / FRAME_SIZE as u64) as usize;
        if frame >= MAX_FRAMES {
            return;
        }
        unsafe {
            let packed = FRAME_OWNER[frame];
            if packed == PMM_OWNER_FREE {
                return;
            }
            let old = unpack_class(packed);
            let pid = unpack_pid(packed);
            if old == new_class {
                return;
            }
            #[cfg(all(
                debug_assertions,
                any(feature = "fastlane_census_trace", feature = "quota_lifecycle_test")
            ))]
            super::census_trace::physical(
                super::census_trace::RECLASS,
                addr.as_u64(),
                old.as_u8(),
                pid,
                new_class.as_u8(),
            );
            accounting::note_reclass(old, new_class, 1);
            FRAME_OWNER[frame] = pack_owner(pid, new_class);
        }
    }

    /// Caller holds PMM: identities and counters refer to the same boundary.
    #[cfg(all(
        debug_assertions,
        any(feature = "fastlane_census_trace", feature = "quota_lifecycle_test")
    ))]
    pub(crate) fn trace_census(&self, checkpoint: u64) {
        for frame in 0..MAX_FRAMES {
            let packed = unsafe { FRAME_OWNER[frame] };
            if packed == PMM_OWNER_FREE {
                continue;
            }
            let class = unpack_class(packed);
            if matches!(
                class,
                PhysicalMemoryClass::PageTable | PhysicalMemoryClass::SharedMemory
            ) {
                super::census_trace::record(
                    super::census_trace::LIVE,
                    [
                        frame as u64 * FRAME_SIZE as u64,
                        class.as_u8() as u64,
                        unpack_pid(packed) as u64,
                        checkpoint,
                        0,
                        0,
                        0,
                        0,
                    ],
                );
            }
        }
    }

    pub fn class_of(&self, addr: PhysAddr) -> Option<PhysicalMemoryClass> {
        let frame = (addr.as_u64() / FRAME_SIZE as u64) as usize;
        if frame >= MAX_FRAMES {
            return None;
        }
        let packed = unsafe { FRAME_OWNER[frame] };
        if packed == PMM_OWNER_FREE {
            return Some(PhysicalMemoryClass::Free);
        }
        Some(unpack_class(packed))
    }

    #[inline]
    pub(crate) fn private_frame_mask(&self, start: usize, count: usize) -> u64 {
        debug_assert!(count <= 64 && start + count <= MAX_FRAMES);
        let mut mask = 0;
        for offset in 0..count {
            let owner = unsafe { FRAME_OWNER[start + offset] };
            mask |= u64::from(owner >> OWNER_CLASS_SHIFT == PhysicalMemoryClass::UserPrivate as u32)
                << offset;
        }
        mask
    }

    /// Return (total_frames, free_frames) for diagnostics.
    pub fn stats(&self) -> (usize, usize) {
        unsafe { (TOTAL_FRAMES, FREE_FRAMES) }
    }

    /// Convenience: free page count (4KiB frames).
    pub fn free_page_count(&self) -> usize {
        unsafe { FREE_FRAMES }
    }

    /// Owner PID of a frame (class bits stripped).
    pub fn owner_of(&self, addr: PhysAddr) -> Option<u32> {
        let frame = (addr.as_u64() / FRAME_SIZE as u64) as usize;
        if frame >= MAX_FRAMES {
            return None;
        }
        let packed = unsafe { FRAME_OWNER[frame] };
        (packed != PMM_OWNER_FREE).then_some(unpack_pid(packed))
    }

    pub fn owned_frame_count(&self, owner_pid: u32) -> usize {
        let pid = owner_pid & OWNER_PID_MASK;
        unsafe {
            FRAME_OWNER
                .iter()
                .filter(|&&packed| packed != PMM_OWNER_FREE && unpack_pid(packed) == pid)
                .count()
        }
    }

    pub fn diagnostic_report_pid(&self, owner_pid: u32) {
        crate::serial_println!(
            "[PMM-DIAG] pid={} owned_frames={}",
            owner_pid,
            self.owned_frame_count(owner_pid)
        );
    }

    /// Print diagnostic information about memory allocation
    pub fn diagnostic_report(&self) {
        let (total, free) = self.stats();
        let allocated = total.saturating_sub(free);
        let alloc_ops = ALLOC_COUNT.load(Ordering::Relaxed);
        let free_ops = FREE_COUNT.load(Ordering::Relaxed);
        crate::serial_println!(
            "[PMM-DIAG] total={} free={} allocated={} alloc_ops={} free_ops={} delta={}",
            total,
            free,
            allocated,
            alloc_ops,
            free_ops,
            alloc_ops.saturating_sub(free_ops)
        );
    }
}

#[cfg(test)]
mod backing_tests {
    use super::*;
    use std::panic::{catch_unwind, AssertUnwindSafe};

    #[test]
    fn backing_batch_lifecycle() {
        let _guard = accounting::TEST_COUNTERS.lock().unwrap();
        let mut pmm = PhysicalMemoryManager::new();
        let entry = Entry {
            base: 0,
            length: (2 * FRAME_SIZE) as u64,
            type_: limine::memmap::MEMMAP_USABLE,
        };
        unsafe {
            pmm.init(&[&entry], KernelReservedSpan {
                phys_start: 0,
                phys_end: 0,
                frame_count: 0,
            });
        }
        let owner = 42;
        let first = pmm.alloc_frame_owned(owner).unwrap();
        let second = pmm.alloc_frame_owned(owner).unwrap();
        let batch = [first, second];
        let invalid = PhysAddr::new(second.as_u64() + 1);

        assert!(!pmm.retain_backing_frames(owner, &[first; MAX_BACKING_FRAMES + 1]));
        assert!(!pmm.retain_backing_frames(owner, &[first, invalid]));
        assert!(pmm.backing_references.iter().all(Option::is_none));
        assert!(pmm.retain_backing_frames(owner, &batch));
        assert!(pmm.retain_backing_frames(owner, &batch));

        for frame in batch {
            pmm.free_frame(frame);
        }
        assert!(pmm.alloc_frame_owned(owner).is_none());
        assert!(!pmm.retain_backing_frames(owner, &batch));
        assert!(catch_unwind(AssertUnwindSafe(|| pmm.free_frame(first))).is_err());
        assert!(catch_unwind(AssertUnwindSafe(|| pmm.release_backing_frames(&[invalid]))).is_err());
        pmm.release_backing_frames(&batch);
        assert!(pmm.alloc_frame_owned(owner).is_none());
        pmm.release_backing_frames(&batch);
        assert_eq!(pmm.free_page_count(), 2);
        assert!(pmm.backing_references.iter().all(Option::is_none));
        assert!(catch_unwind(AssertUnwindSafe(|| pmm.release_backing_frames(&batch))).is_err());
        assert_eq!(pmm.alloc_frames_owned(2, owner), Some(first));
        pmm.free_frame(second);
        pmm.free_frame(first);
        assert_eq!(pmm.stats(), (2, 2));
    }
}

pub fn kernel_reserved_span(physical_base: u64, virtual_base: u64) -> KernelReservedSpan {
    let translate = |address: *const u8| {
        (address as u64)
            .checked_sub(virtual_base)
            .and_then(|offset| physical_base.checked_add(offset))
            .expect("kernel image outside Limine load span")
    };
    let phys_start = translate(core::ptr::addr_of!(__kernel_start));
    let phys_end = translate(core::ptr::addr_of!(__kernel_end));
    let frame_size = FRAME_SIZE as u64;
    let frame_count = (phys_end.div_ceil(frame_size) - phys_start / frame_size) as usize;
    KernelReservedSpan {
        phys_start,
        phys_end,
        frame_count,
    }
}

impl Default for PhysicalMemoryManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Independent bitmap observation; caller must already hold PMM exclusion.
#[cfg(all(debug_assertions, feature = "kfp2a2_fault_test"))]
pub(crate) unsafe fn retirement_allocation(frame: u64) -> (bool, u32, u64, u64) {
    let index = frame as usize / FRAME_SIZE;
    assert!(index < MAX_FRAMES && frame & 4095 == 0);
    {
        let observation = KFP_TRACKED.iter().find(|e| e.0 == frame).expect("unregistered frame");
        (BITMAP[index / 8] & (1 << (index % 8)) != 0, FRAME_OWNER[index], observation.1, observation.2)
    }
}

#[cfg(all(debug_assertions, feature = "kfp2a2_fault_test"))]
static mut KFP_TRACKED: [(u64,u64,u64); 32] = [(0,0,0);32];
#[cfg(all(debug_assertions, feature = "kfp2a2_fault_test"))]
unsafe fn kfp_event(frame: u64, release: bool) {
    if let Some(entry) = KFP_TRACKED.iter_mut().find(|e| e.0 == frame) {
        if release { entry.1 += 1; } else { entry.2 += 1; }
    }
}
#[cfg(all(debug_assertions, feature = "kfp2a2_fault_test"))]
pub(crate) unsafe fn retirement_track(entries: &[super::retirement::Entry]) {
    KFP_TRACKED.fill((0,0,0));
    for (slot, entry) in KFP_TRACKED.iter_mut().zip(entries) {
        if let super::retirement::Backing::Frame(frame) = entry.backing { slot.0 = frame; }
    }
}
