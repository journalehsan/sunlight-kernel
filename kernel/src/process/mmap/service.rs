//! Service-file continuation. No user leaf exists during IPC.
use super::*;
#[path = "read_progress.rs"]
mod read_progress;
#[cfg(feature = "vfs_d2b_test")]
pub(crate) mod lifecycle;
use crate::process::fd_table::{release_service, retain_service, service_description};
use read_progress::{apply_reply, ReadProgress};
use sunlight_ipc::vfs_rpc::{file_transport::IO_BYTES, lifecycle::Caller};

// One pending transaction can stage one private image span. Keep the staging
// pages out of the kernel heap, which also serves executable acquisition.
const MAX_SPAN: u64 = 184 * 1024 * 1024;
pub(super) const MAX_FIXED_SPAN: u64 = 106 * 1024 * 1024;
static NEXT_FAULT: spin::Mutex<Option<(Caller, u64)>> = spin::Mutex::new(None);
static PENDING: spin::Mutex<Option<Transaction>> = spin::Mutex::new(None);

struct RetainedFile {
    handle: FileHandle,
    token: u64,
    epoch: u64,
    released: bool,
}

impl RetainedFile {
    fn release(&mut self) -> bool {
        self.released = true;
        release_service(self.handle)
    }
}

impl Drop for RetainedFile {
    fn drop(&mut self) {
        if !self.released {
            // Exact image retirement owns the remote file-owner barrier.
            self.release();
        }
    }
}

struct Transaction {
    caller: Caller,
    file: RetainedFile,
    args: [u64; 6],
    base: u64,
    bytes: Staging,
    done: usize,
    fault: u64,
}

struct Staging {
    frames: alloc::collections::VecDeque<PhysAddr>,
    hhdm: VirtAddr,
    len: usize,
}

impl Staging {
    fn new(len: usize) -> Result<Self, MmapError> {
        let hhdm = crate::HHDM_REQ
            .response()
            .ok_or(MmapError::InternalInvariant)?
            .offset;
        let mut frames = alloc::collections::VecDeque::new();
        frames
            .try_reserve_exact(len / 4096)
            .map_err(|_| MmapError::NoMemory)?;
        Ok(Self {
            frames,
            hhdm: VirtAddr::new(hhdm),
            len,
        })
    }

    fn len(&self) -> usize {
        self.len
    }

    fn append(
        &mut self,
        done: &mut usize,
        requested: usize,
        reported: u64,
        payload: &[u8],
    ) -> Result<ReadProgress, MmapError> {
        if reported != payload.len() as u64 || payload.len() > requested {
            return Err(MmapError::FileIo);
        }
        if payload.is_empty() {
            return Ok(ReadProgress::Complete);
        }
        let mut within = *done % 4096;
        if within == 0 {
            let frame = crate::PMM.lock().alloc_frame().ok_or(MmapError::NoMemory)?;
            self.frames.push_back(frame);
            unsafe {
                core::ptr::write_bytes((self.hhdm + frame.as_u64()).as_mut_ptr::<u8>(), 0, 4096)
            };
        }
        let frame = self.frames.back().ok_or(MmapError::InternalInvariant)?;
        let page = unsafe {
            core::slice::from_raw_parts_mut((self.hhdm + frame.as_u64()).as_mut_ptr(), 4096)
        };
        apply_reply(page, &mut within, requested, reported, payload)
            .map_err(|_| MmapError::FileIo)?;
        *done += payload.len();
        Ok(if *done == self.len {
            ReadProgress::Complete
        } else {
            ReadProgress::More
        })
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        let mut pmm = crate::PMM.lock();
        for frame in self.frames.drain(..) {
            pmm.free_frame(frame);
        }
    }
}

pub(crate) fn retire(caller: Caller) {
    let mut fault = NEXT_FAULT.lock();
    if fault.is_some_and(|(owner, _)| owner == caller) {
        fault.take();
    }
    drop(fault);
    let retired = {
        let mut pending = PENDING.lock();
        if pending.as_ref().is_some_and(|tx| tx.caller == caller) {
            pending.take()
        } else {
            None
        }
    };
    if let Some(tx) = retired {
        #[cfg(feature = "vfs_d2b_test")]
        let bytes = tx.done;
        drop(tx);
        #[cfg(feature = "vfs_d2b_test")]
        lifecycle::retired(caller, bytes);
    }
}

fn preflight(args: [u64; 6], sched: &mut Scheduler) -> Result<(u64, u64), MmapError> {
    let [addr, length, prot, flags, _, offset] = args;
    let flags = flags as u32;
    if flags != MAP_PRIVATE
        && flags != MAP_PRIVATE | MAP_FIXED
        && flags != MAP_PRIVATE | MAP_FIXED_NOREPLACE
    {
        return Err(MmapError::InvalidFlags);
    }
    let protection = normalize_protection(prot as u32)?;
    let (_, span) = checked_page_layout(length).map_err(|_| MmapError::InvalidAddress)?;
    if offset & 4095 != 0
        || offset
            .checked_add(span)
            .is_none_or(|end| end > i64::MAX as u64)
    {
        return Err(MmapError::InvalidAddress);
    }
    let limit = if flags & MAP_FIXED != 0 { MAX_FIXED_SPAN } else { MAX_SPAN };
    if span > limit {
        crate::serial_println!("[VFS-D2A] private span {} exceeds {}", span, limit);
        return Err(MmapError::NoMemory);
    }
    let owner = sched.current_memory_owner();
    let identity = owner.address_space.identity();
    if owner.pid != sched.current_pid()
        || sched.current_process().is_exiting()
        || sched.processes.iter().any(|p| {
            p.pid != owner.pid && !p.is_exiting() && p.address_space.identity() == identity
        })
    {
        return Err(MmapError::Unsupported);
    }
    let base = if flags == MAP_PRIVATE {
        DeferredCursor::new(owner.mmap_next, MMAP_REGION_BASE, span)
            .map_err(|_| MmapError::InvalidAddress)?
            .base()
    } else {
        addr
    };
    if base & 4095 != 0 {
        return Err(MmapError::InvalidAddress);
    }
    crate::memory::user::UserRange::new(base, span as usize)
        .map_err(|_| MmapError::InvalidAddress)?;
    let region = MappingRegion::new(
        base,
        base.checked_add(span).ok_or(MmapError::InvalidAddress)?,
        protection,
        MappingKind::Anonymous,
        RegionPolicy::MAY_UNMAP
            .union(RegionPolicy::MAY_REPLACE)
            .union(RegionPolicy::MAY_CHANGE_PROTECTION)
            .union(RegionPolicy::OWNER_MANAGED),
        RegionBacking::AnonymousOwner(owner.pid as u32),
    )
    .map_err(|_| MmapError::InvalidAddress)?;
    let space = &owner.address_space;
    if flags & MAP_FIXED != 0 {
        space.preflight_replace(region).map_err(mapping_error)?;
    } else {
        let hhdm = VirtAddr::new(
            crate::HHDM_REQ
                .response()
                .ok_or(MmapError::InternalInvariant)?
                .offset,
        );
        for address in (base..region.end).step_by(4096) {
            let page = Page::<Size4KiB>::containing_address(VirtAddr::new(address));
            if unsafe { space.is_occupied(page, hhdm) } {
                return Err(MmapError::AlreadyMapped);
            }
        }
        let reservation = space.preflight_region(region).map_err(mapping_error)?;
        // The exact image has one executor. No live ledger token is needed
        // across IPC. Recheck placement and reserve again before installation.
        space.cancel_region(reservation);
    }
    Ok((base, span))
}

impl Transaction {
    fn new(
        args: [u64; 6],
        caller: Caller,
        epoch: u64,
        sched: &mut Scheduler,
    ) -> Result<Self, MmapError> {
        let entry = sched
            .current_shared_process()
            .fd_table
            .get(args[4] as i32)
            .copied()
            .ok_or(MmapError::BadFd)?;
        if !entry.handle.is_service() {
            return Err(MmapError::Unsupported);
        }
        if !entry.rights.contains(CapRights::new(CapRights::READ)) {
            return Err(MmapError::PermissionDenied);
        }
        let (token, file_epoch) =
            service_description(entry.handle.service_index()).ok_or(MmapError::BadFd)?;
        if file_epoch != epoch {
            return Err(MmapError::FileIo);
        }
        let (base, span) = preflight(args, sched)?;
        let bytes = Staging::new(span as usize)?;
        retain_service(entry.handle);
        Ok(Self {
            caller,
            file: RetainedFile {
                handle: entry.handle,
                token,
                epoch,
                released: false,
            },
            args,
            base,
            bytes,
            done: 0,
            fault: NEXT_FAULT
                .lock()
                .take()
                .filter(|(owner, _)| *owner == caller)
                .map_or(0, |(_, fault)| fault),
        })
    }

    fn populate(
        &mut self,
        sched: &mut Scheduler,
        caps: &crate::capability::CapabilityBroker,
    ) -> Result<Option<u64>, MmapError> {
        loop {
            let length = (self.bytes.len() - self.done).min(IO_BYTES).min(4096 - self.done % 4096);
            if length == 0 {
                break;
            }
            match crate::ipc::vfs_file_call(
                sched.current_pid(),
                crate::ipc::FileOperation::Pread {
                    token: self.file.token,
                    offset: self.args[5] + self.done as u64,
                    length,
                },
                Some((self.caller, self.file.epoch)),
                sched,
                caps,
                |_, _, _| Err(5),
            )
            .map_err(|error| {
                crate::serial_println!(
                    "[VFS-D2A] PREAD transport pid={} bytes={} error={:?}",
                    self.caller.pid,
                    self.done,
                    error
                );
                MmapError::FileIo
            })? {
                crate::ipc::FileCall::Pending => return Ok(None),
                crate::ipc::FileCall::Complete(reply) => {
                    if reply.errno != 0 || reply.registration_epoch != self.file.epoch {
                        crate::serial_println!(
                            "[VFS-D2A] PREAD completion pid={} bytes={} errno={} epoch={}",
                            self.caller.pid,
                            self.done,
                            reply.errno,
                            reply.registration_epoch
                        );
                        return Err(MmapError::FileIo);
                    }
                    if self.fault == 1 && self.done > 0 {
                        return Err(MmapError::FileIo);
                    }
                    if self.bytes.append(
                        &mut self.done,
                        length,
                        reply.result0,
                        &reply.payload,
                    )? == ReadProgress::Complete
                    {
                        break;
                    }
                }
            }
        }
        let [addr, length, prot, flags, _, _] = self.args;
        let epoch = crate::ipc::vfs_mapping_epoch(sched, caps);
        let expected_epoch = if self.fault == 4 { 0 } else { self.file.epoch };
        if epoch != Some(expected_epoch) || preflight(self.args, sched)?.0 != self.base {
            return Err(MmapError::FileIo);
        }
        let flags = flags as u32;
        let addr = if flags == MAP_PRIVATE { 0 } else { addr };
        let staged = self.bytes.frames.len();
        let mut populate = |_: u64, frame: PhysAddr, hhdm: VirtAddr, pmm: &mut PhysicalMemoryManager| {
            if let Some(source) = self.bytes.frames.pop_front() {
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        (hhdm + source.as_u64()).as_ptr::<u8>(),
                        (hhdm + frame.as_u64()).as_mut_ptr(),
                        4096,
                    )
                };
                pmm.free_frame(source);
            }
            Ok(())
        };
        let mut pmm = crate::PMM.lock();
        if length >= 48 * 1024 * 1024 {
            crate::serial_println!("[PRIVATE-MMAP] staging pid={} addr={:#x} len={} prot={} flags={} fd={} off={} staged={} free_frames={} heap_free={}",
                self.caller.pid, addr, length, prot, flags, self.args[4], self.args[5], staged,
                pmm.free_page_count(), crate::memory::heap::heap_stats().free);
        }
        #[cfg(all(debug_assertions, feature = "mm2a_test_injection"))]
        let counts = |sched: &Scheduler, pmm: &PhysicalMemoryManager| {
            let owner = sched.current_memory_owner();
            (
                pmm.free_page_count(),
                pmm.owned_frame_count(owner.pid as u32),
                owner.address_space.region_count(),
                owner.mmap_next,
            )
        };
        #[cfg(all(debug_assertions, feature = "mm2a_test_injection"))]
        let before = counts(sched, &pmm);
        #[cfg(all(debug_assertions, feature = "mm2a_test_injection"))]
        let allocation_limit = match self.fault {
            2 => Some(0),
            3 | 5 => Some(1),
            6 => Some(4),
            _ => None,
        };
        #[cfg(all(debug_assertions, feature = "mm2a_test_injection"))]
        if let Some(limit) = allocation_limit {
            pmm.fail_test_allocations_after(limit);
        }
        let result = map_private_kind(
            addr,
            length,
            prot as u32,
            flags,
            &mut pmm,
            sched,
            MappingKind::Anonymous,
            false,
            Some(&mut populate),
        );
        #[cfg(all(debug_assertions, feature = "mm2a_test_injection"))]
        if allocation_limit.is_some() {
            pmm.clear_test_allocation_failure();
            assert_eq!(result, Err(MmapError::NoMemory));
            let mut expected = before;
            expected.0 += staged - self.bytes.frames.len();
            assert_eq!(expected, counts(sched, &pmm));
        }
        let mapped = result?;
        if self.bytes.len() >= 16 * 1024 * 1024 {
            crate::serial_println!("[PRIVATE-MMAP] pid={} hint={:#x} length={} flags={:#x} fd={} token={} epoch={} staged_pages={} resident_pages={} index_bytes={}",
                self.caller.pid, self.args[0], length, flags, self.args[4], self.file.token, self.file.epoch, staged, self.bytes.len()/4096, self.bytes.frames.capacity()*core::mem::size_of::<PhysAddr>());
        }
        crate::serial_println!(
            "[VFS-D2A] committed pid={} base={:#x} span={} bytes={} offset={} prot={:#x}",
            self.caller.pid,
            mapped,
            self.bytes.len(),
            self.done,
            self.args[5],
            prot
        );
        Ok(Some(mapped))
    }
}

pub(crate) fn step_if_owned(
    args: [u64; 6],
) -> Option<(bool, Result<Option<u64>, MmapError>)> {
    let mut sched = crate::sched::SCHEDULER.lock();
    let process = sched.current_process();
    let caller = crate::ipc::vfs_process_identity(process);
    let linux = process.is_linux_compat();
    let replay = PENDING.lock().as_ref().is_some_and(|tx| tx.caller == caller);
    let service_fd = sched.current_shared_process().fd_table.get(args[4] as i32)
        .is_some_and(|entry| entry.handle.is_service());
    if !replay && !service_fd {
        return None;
    }
    let result = step(args, &mut sched);
    if option_env!("SUNLIGHT_HELIOS_QT11_TRACE") == Some("1")
        && linux
        && (result.is_err() || (args[1] == 18_664 && matches!(result, Ok(Some(_)))))
    {
        let descriptor = sched.current_shared_process().fd_table.get(args[4] as i32)
            .filter(|entry| entry.handle.is_service())
            .and_then(|entry| service_description(entry.handle.service_index()));
        crate::serial_println!(
            "[QT11] service mmap pid={} args={:x?} description={:?} result={:?}",
            caller.pid, args, descriptor, result
        );
        let space = &sched.current_memory_owner().address_space;
        let start = args[0];
        let end = start.saturating_add(args[1].saturating_add(4095) & !4095);
        for index in 0..space.region_count() {
            if let Some(region) = space.region_at(index) {
                if region.start < end && start < region.end {
                    crate::serial_println!("[QT11] overlap {:?}", region);
                }
            }
        }
    }
    Some((linux, result))
}

fn step(args: [u64; 6], sched: &mut Scheduler) -> Result<Option<u64>, MmapError> {
    // A cross-core reply can mark the caller Ready before the owning CPU
    // has parked its syscall frame. Let dispatch restore Running before
    // consuming the reply or publishing another chunk.
    if sched.current_process().state == crate::process::ProcessState::Ready {
        return Ok(None);
    }
    let caps = crate::capability::CAP_BROKER.lock();
    let caller = crate::ipc::vfs_process_identity(sched.current_process());
    let epoch = crate::ipc::vfs_mapping_epoch(sched, &caps);
    let previous = {
        let mut pending = PENDING.lock();
        match pending.as_ref() {
            Some(tx) if tx.caller != caller => return Err(MmapError::Unsupported),
            _ => pending.take(),
        }
    };
    let mut tx = match previous {
        Some(tx) => tx,
        None => Transaction::new(args, caller, epoch.ok_or(MmapError::FileIo)?, sched)?,
    };
    let result = if epoch == Some(tx.file.epoch) && tx.args == args {
        tx.populate(sched, &caps)
    } else {
        crate::ipc::vfs_registration::cancel_mapping_read(caller, tx.file.epoch, tx.file.token);
        Err(MmapError::FileIo)
    };
    if matches!(result, Ok(None)) {
        *PENDING.lock() = Some(tx);
        sched.account_and_apply_churn_penalty();
        let tick = sched.global_tick;
        if let Some(idx) = sched.current_process_index() {
            sched.processes[idx].block_start_tick = tick;
            sched.remove_from_ready_queues(idx);
        }
    } else {
        if tx.fault != 0 {
            assert!(result.is_err());
            crate::serial_println!(
                "[VFS-D2A] rollback pid={} fault={} staged_bytes={} error={:?}",
                caller.pid,
                tx.fault,
                tx.done,
                result
            );
        }
        if tx.file.release() {
            crate::ipc::close_vfs_file_owner(
                caller,
                tx.file.token,
                tx.file.epoch,
                sched,
                &caps,
            );
        }
        #[cfg(feature = "vfs_d2b_test")]
        lifecycle::terminal(&tx, sched, result);
    }
    result
}

/// Sample the disposable StorageCtl callers without modifying their mappings.
#[cfg(feature = "vfs_c1e12_test")]
pub(crate) fn fat_checkpoint(address: u64) -> u64 {
    use crate::process::fd_table::FdTable;
    use sunlight_ipc::storage::{FIXTURE_CALLER_PID, FIXTURE_LINUX_PID};
    use x86_64::structures::paging::PageTable;

    let sched = crate::sched::SCHEDULER.lock();
    let process = sched.current_process();
    let pid = process.pid as u64;
    if !matches!(pid, FIXTURE_CALLER_PID | FIXTURE_LINUX_PID) || !process.vfs_file_routed {
        return u64::MAX;
    }
    let hhdm = VirtAddr::new(crate::HHDM_REQ.response().unwrap().offset);
    if address == 0 {
        // Walk only the private lower-half tree. System-wide page-table counts
        // also reflect unrelated early boot services starting and retiring.
        fn count_tables(table: &PageTable, limit: usize, depth: usize, hhdm: VirtAddr) -> usize {
            if depth == 0 {
                return 0;
            }
            table
                .iter()
                .take(limit)
                .filter(|entry| {
                    let flags = entry.flags();
                    flags.contains(PageTableFlags::PRESENT)
                        && !flags.contains(PageTableFlags::HUGE_PAGE)
                })
                .map(|entry| {
                    // The scheduler serializes this caller's private address space.
                    let child = unsafe { &*(hhdm + entry.addr().as_u64()).as_ptr::<PageTable>() };
                    1 + count_tables(child, 512, depth - 1, hhdm)
                })
                .sum()
        }

        let root = unsafe {
            &*(hhdm + process.address_space.pml4_phys.as_u64()).as_ptr::<PageTable>()
        };
        let tables = 1 + count_tables(root, 256, 3, hhdm);
        let frames = crate::PMM.lock().owned_frame_count(pid as u32);
        let (rows, refs) = FdTable::service_description_counts();
        crate::serial_println!(
            "[VFS-C1E12] accounting pid={} frames={} regions={} page_tables={} rows={} refs={}",
            pid,
            frames,
            process.address_space.region_count(),
            tables,
            rows,
            refs
        );
        return 0;
    }
    let Ok(address) = VirtAddr::try_new(address) else {
        return u64::MAX;
    };
    let page = Page::<Size4KiB>::containing_address(address);
    let mask = PageTableFlags::PRESENT
        | PageTableFlags::USER_ACCESSIBLE
        | PageTableFlags::WRITABLE
        | PageTableFlags::NO_EXECUTE;
    unsafe { process.address_space.lookup_entry(page, hhdm) }
        .map_or(0, |(_, flags)| (flags & mask).bits())
}

/// Ring-3 fixture checkpoints. The syscall path remains the only installer.
#[cfg(feature = "vfs_d2a_test")]
pub(crate) fn checkpoint(mode: u64, arg: u64) -> u64 {
    let sched = crate::sched::SCHEDULER.lock();
    let process = sched.current_process();
    if !crate::ipc::vfs_registration::spawn::fixture::is_d2a_caller(process.pid) {
        return u64::MAX;
    }
    match mode {
        24 => {
            assert!((1..=6).contains(&arg));
            let caller = crate::ipc::vfs_process_identity(process);
            assert!(NEXT_FAULT.lock().replace((caller, arg)).is_none());
            1
        }
        25 => {
            let hhdm = VirtAddr::new(crate::HHDM_REQ.response().unwrap().offset);
            let Ok(address) = VirtAddr::try_new(arg) else {
                return u64::MAX;
            };
            let page = Page::<Size4KiB>::containing_address(address);
            unsafe { process.address_space.lookup_entry(page, hhdm) }
                .map_or(0, |(_, flags)| flags.bits())
                & (PageTableFlags::PRESENT
                    | PageTableFlags::USER_ACCESSIBLE
                    | PageTableFlags::WRITABLE
                    | PageTableFlags::NO_EXECUTE)
                    .bits()
        }
        26 => {
            let pmm = crate::PMM.lock();
            let frames = pmm.owned_frame_count(process.pid as u32);
            let (rows, refs) = super::super::fd_table::FdTable::service_description_counts();
            crate::serial_println!("[VFS-D2A] checkpoint pid={} sample={} owned_frames={} regions={} service_rows={} service_refs={}",
                process.pid, arg, frames, process.address_space.region_count(), rows, refs);
            frames as u64
        }
        _ => unreachable!(),
    }
}
