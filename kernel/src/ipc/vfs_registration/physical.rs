use super::{owner_matches, process_identity, Scheduler};
use alloc::vec::Vec;
use sunlight_ipc::vfs_rpc::file_transport as api;

#[cfg(not(test))]
use native as vm;
#[cfg(test)]
use crate::backing_test_vm as vm;

pub(super) struct Frames {
    pages: Vec<vm::Frame>,
    #[cfg(not(test))]
    range: (u64, u64),
    #[cfg(not(test))]
    view: Option<(crate::process::address_space::SharedAddressSpaceHandle, u64)>,
}

impl Frames {
    pub(super) fn acquire(
        sched: &Scheduler,
        request: &api::Request<'_>,
        reply: &api::Reply<'_>,
    ) -> Option<Self> {
        let count = api::backing_page_count(request.arg0, request.arg1)?;
        if reply.length != count * 8 {
            return None;
        }
        let owner = request.registration.owner;
        let provider = sched.processes.iter().find(|process| {
            process.trusted_vfs_service && !process.is_exiting()
                && owner_matches(owner, process_identity(process))
        })?;
        let mut frames = Vec::new();
        frames.try_reserve_exact(count).ok()?;
        for address in reply.payload.chunks_exact(8) {
            let address = u64::from_le_bytes(address.try_into().ok()?);
            if address == 0 || address % 4096 != 0 {
                return None;
            }
            let frame = vm::resolve(provider, address)?;
            if frames.contains(&frame) {
                return None;
            }
            frames.push(frame);
        }
        vm::retain(u32::try_from(owner.pid).ok()?, &frames, request.request_id).then_some(Self {
            pages: frames,
            #[cfg(not(test))]
            range: (request.arg0, request.arg1),
            #[cfg(not(test))]
            view: None,
        })
    }

    pub(super) fn release(self, id: u64) {
        vm::release(&self.pages, id);
    }

    #[cfg(not(test))]
    pub(super) fn install(&mut self, space: &mut crate::process::address_space::AddressSpace, id: u64, qualify_rollback: bool) -> Option<u64> {
        use crate::process::region::{RegionBacking, RegionProtection};
        use x86_64::structures::paging::{Page, PhysFrame, PageTableFlags as Flags};
        let hhdm = crate::memory::user::current_hhdm().ok()?;
        let tail = (self.range.1 % 4096) as usize;
        if tail != 0 {
            let last = self.pages.last()?.as_u64();
            let padding = unsafe { core::slice::from_raw_parts((hhdm + last + tail as u64).as_ptr::<u8>(), 4096 - tail) };
            if padding.iter().any(|byte| *byte != 0) { return None; }
        }
        let mut frames = Vec::new();
        frames.try_reserve_exact(self.pages.len()).ok()?;
        for &address in &self.pages { frames.push(PhysFrame::from_start_address(address).ok()?); }
        let base = unsafe { space.install_shared_region(&frames, RegionBacking::Immutable(id),
            RegionProtection::READ_ONLY, &mut crate::PMM.lock(), hhdm, qualify_rollback) }.ok()?;
        for (index, &frame) in self.pages.iter().enumerate() {
            let page = Page::containing_address(base + index as u64 * 4096);
            let (actual, flags) = unsafe { space.lookup_entry(page, hhdm) }.expect("immutable leaf missing");
            assert_eq!(actual, frame);
            assert_eq!(flags - (Flags::ACCESSED | Flags::DIRTY), Flags::PRESENT | Flags::USER_ACCESSIBLE | Flags::NO_EXECUTE);
        }
        self.view = Some((space.shared_handle(), base.as_u64()));
        if matches!(option_env!("SUNLIGHT_QT27_CASE"), Some("vm" | "linux-cycle" | "wayland")) {
            crate::serial_println!("[QT29] map id={} vm={} base={:#x} offset={} frames={:?} ro_user_nx=true",
                id, space.identity().generation, base.as_u64(), self.range.0, self.pages);
        }
        Some(base.as_u64())
    }

    #[cfg(not(test))]
    pub(super) fn live(&self, id: u64) -> bool {
        let (handle, _) = self.view.expect("mapped backing missing VM identity");
        crate::process::address_space::AddressSpace::immutable_view_live(handle, id)
    }

    #[cfg(test)]
    pub(super) fn live(&self, id: u64) -> bool {
        crate::backing_test_vm::LIVE_VIEW.get() == Some(id)
    }
}

#[cfg(not(test))]
mod native {
    use crate::memory::user::{current_hhdm, UserRange};
    use crate::process::{region::{MappingKind, RegionBacking, RegionPolicy}, Process};
    use x86_64::{structures::paging::{Page, PageTableFlags as Flags}, PhysAddr, VirtAddr};

    pub(super) type Frame = PhysAddr;

    pub(super) fn resolve(process: &Process, address: u64) -> Option<Frame> {
        UserRange::new(address, 4096).ok()?;
        let space = &process.address_space;
        let region = space.lookup_region(address)?;
        if region.kind != MappingKind::Anonymous || region.end < address + 4096
            || !region.protection.readable() || region.protection.executable()
            || region.policy.contains(RegionPolicy::SHARED)
            || region.backing != RegionBacking::AnonymousOwner(u32::try_from(process.pid).ok()?)
        {
            return None;
        }
        let page = Page::containing_address(VirtAddr::new(address));
        let (frame, flags) = unsafe { space.lookup_entry(page, current_hhdm().ok()?) }?;
        flags.contains(Flags::PRESENT | Flags::USER_ACCESSIBLE | Flags::NO_EXECUTE).then_some(frame)
    }

    pub(super) fn retain(owner: u32, frames: &[Frame], id: u64) -> bool {
        let mut pmm = crate::PMM.lock();
        if !pmm.retain_backing_frames(owner, frames) { return false; }
        if option_env!("SUNLIGHT_QT27") == Some("1") {
            crate::serial_println!("[QT28] retain id={} frames={:?} refs={}", id, frames, pmm.backing_reference_count());
        }
        true
    }

    pub(super) fn release(frames: &[Frame], id: u64) {
        let mut pmm = crate::PMM.lock();
        pmm.release_backing_frames(frames);
        if option_env!("SUNLIGHT_QT27") == Some("1") {
            crate::serial_println!("[QT28] release id={} frames={:?} refs={}", id, frames, pmm.backing_reference_count());
        }
    }
}
