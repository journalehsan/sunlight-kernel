//! Legacy bearer SHM has aggregate accounting but no two-endpoint isolation;
//! that contract belongs to restricted channel mappings. Native receive stays
//! bounded-copy because cooperative leases do not make producer-writable
//! mappings safe for zero-copy reads.

use crate::capability::{CapabilityBroker, CapabilityToken};
use crate::memory::pmm::PhysicalMemoryManager;
use crate::process::Process;
use x86_64::structures::paging::{Page, PhysFrame, Size4KiB};
use x86_64::VirtAddr;

pub const PAGE_SIZE: usize = 4096;
pub const SHARED_REGION_BASE: u64 = 0x0000_0003_0000_0000;
pub const SHARED_REGION_MAX_SIZE: usize = 0x1_0000_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedMemError {
    OutOfMemory,
    InvalidToken,
    InvalidAddress,
    InvalidArgument,
    AlreadyMapped,
    PageTableAllocationFailed,
    InternalInvariant,
    AuthorityUnavailable,
}

impl From<crate::process::address_space::MappingError> for SharedMemError {
    fn from(error: crate::process::address_space::MappingError) -> Self {
        use crate::process::address_space::MappingError;
        match error {
            MappingError::AlreadyMapped => Self::AlreadyMapped,
            MappingError::LedgerOverlap => Self::AlreadyMapped,
            MappingError::FrameAllocationFailed | MappingError::LedgerCapacityExhausted => {
                Self::OutOfMemory
            }
            MappingError::PageTableAllocationFailed => Self::PageTableAllocationFailed,
            MappingError::InvalidAddress
            | MappingError::NonCanonical
            | MappingError::Overflow
            | MappingError::Misaligned => Self::InvalidAddress,
            _ => Self::InternalInvariant,
        }
    }
}

/// A shared memory region grant (1 or more pages). Owner tracks for exit cleanup.
pub struct SharedRegion {
    pub token: CapabilityToken,
    pub owner: usize,
    pub size: usize,
}

pub fn alloc_shared_region(
    caller: &mut Process,
    pmm: &mut PhysicalMemoryManager,
    caps: &mut CapabilityBroker,
    hhdm_offset: VirtAddr,
    size: usize,
) -> Result<(VirtAddr, CapabilityToken), SharedMemError> {
    let page_size = PAGE_SIZE;
    let requested = size.max(1);
    let rounded = requested
        .checked_add(page_size - 1)
        .ok_or(SharedMemError::InvalidArgument)?;
    let num_pages = rounded / page_size;
    if num_pages == 0 {
        return Err(SharedMemError::InvalidArgument);
    }

    let actual_size = num_pages
        .checked_mul(page_size)
        .ok_or(SharedMemError::InvalidArgument)?;
    if actual_size > SHARED_REGION_MAX_SIZE {
        return Err(SharedMemError::InvalidArgument);
    }
    // Descriptor-sharing owner PIDs do not establish process identity. Charge
    // the authenticated process incarnation (captured at worker creation);
    // authenticated PTY descendants also
    // share a cumulative session ceiling. Sessionless services are bounded by
    // their own process lifetime, including backing retained by peer views.
    let owner = caller.shared_quota_owner.unwrap_or(
        crate::memory::shared_quota::ProcessIdentity {
            pid: caller.pid,
            incarnation: caller.foreground.incarnation,
        },
    );
    let f = &caller.foreground;
    let session = if let Some(reference) = caller.account_membership {
        if !caps.session_allocation_live(reference, crate::timekeeping::global_ticks()) {
            return Err(SharedMemError::InvalidArgument);
        }
        Some(crate::memory::shared_quota::SessionIdentity::Account {
            id: reference.id,
            epoch: reference.epoch,
        })
    } else if !caller.system_allocation {
        return Err(SharedMemError::InvalidArgument);
    } else if f.session_broker == 0 && f.session == 0 && f.generation == 0 {
        None
    } else {
        Some(crate::memory::shared_quota::SessionIdentity::Pty {
            broker: f.session_broker, id: f.session, generation: f.generation,
        })
    };
    let quota = crate::memory::shared_quota::reserve(owner, session, actual_size)
        .ok_or(SharedMemError::OutOfMemory)?;
    caller
        .owned_shared
        .try_reserve(1)
        .map_err(|_| SharedMemError::OutOfMemory)?;
    caller
        .mapped_shared
        .try_reserve(1)
        .map_err(|_| SharedMemError::OutOfMemory)?;
    let prepared = caps
        .prepare_shared_region()
        .map_err(|_| SharedMemError::AuthorityUnavailable)?;

    let mut frames: alloc::vec::Vec<PhysFrame<Size4KiB>> = alloc::vec::Vec::new();
    frames
        .try_reserve_exact(num_pages)
        .map_err(|_| SharedMemError::OutOfMemory)?;
    for _ in 0..num_pages {
        // SharedMemory is the unique global primary class: one charge regardless
        // of how many processes map the object.
        let phys = match pmm.alloc_frame_owned_class(
            caller.pid as u32,
            crate::memory::accounting::PhysicalMemoryClass::SharedMemory,
        ) {
            Some(phys) => phys,
            None => {
                crate::process::address_space::note_frame_allocation_failure();
                for frame in &frames {
                    pmm.free_frame(frame.start_address());
                }
                if !frames.is_empty() {
                    crate::process::address_space::note_shm_create_rollback();
                }
                return Err(SharedMemError::OutOfMemory);
            }
        };
        if !crate::memory::security::sanitize_user_frame(phys, hhdm_offset) {
            pmm.free_frame(phys);
            for frame in &frames {
                pmm.free_frame(frame.start_address());
            }
            crate::process::address_space::note_shm_create_rollback();
            return Err(SharedMemError::OutOfMemory);
        }
        let frame = unsafe { PhysFrame::<Size4KiB>::from_start_address_unchecked(phys) };
        frames.push(frame);
    }

    #[cfg(all(debug_assertions, feature = "quota_lifecycle_test"))]
    let lifecycle_id = quota.lifecycle_id();
    #[cfg(all(debug_assertions, feature = "quota_lifecycle_test"))]
    super::quota_lifecycle::event(lifecycle_id, "before-mapping-publication", actual_size as u64, 0);
    let virt = match unsafe {
        caller.address_space.map_shared_region(
            &frames,
            crate::process::region::RegionBacking::None,
            pmm,
            hhdm_offset,
        )
    } {
        Ok(virt) => virt,
        Err(error) => {
            for frame in &frames {
                pmm.free_frame(frame.start_address());
            }
            crate::process::address_space::note_shm_create_rollback();
            return Err(error);
        }
    };

    // Publication is the commit point: backing frames and the complete owner
    // mapping exist before the token becomes observable.
    #[cfg(all(debug_assertions, feature = "quota_lifecycle_test"))]
    for frame in &frames {
        super::quota_lifecycle::event(lifecycle_id, "backing", frame.start_address().as_u64(), actual_size as u64);
    }
    let token = prepared.commit(frames, actual_size, caller.pid, Some(quota));

    caller
        .address_space
        .update_region_backing(
            virt.as_u64(),
            virt.as_u64() + actual_size as u64,
            crate::process::region::MappingKind::SharedMemory,
            crate::process::region::RegionBacking::None,
            crate::process::region::RegionBacking::SharedMemory(token.as_u64()),
        )
        .expect("committed SHM owner ledger record disappeared");

    // Track this mapping so the ref count starts at 1 (owner's own mapping).
    caps.increment_map_count(token);

    caller.owned_shared.push(SharedRegion {
        token,
        owner: caller.pid,
        size: actual_size,
    });
    caller.mapped_shared.push((token, virt, actual_size));
    #[cfg(feature = "gpu-comp-settlement")]
    trace_gpu_view(caps, caller, token, virt, actual_size, "create");
    #[cfg(all(debug_assertions, feature = "fastlane_census_trace"))]
    caps.trace_view_add(caller, token, virt.as_u64(), actual_size);

    #[cfg(all(debug_assertions, feature = "quota_lifecycle_test"))]
    super::quota_lifecycle::view(caps, caller, token, virt.as_u64(), "published");
    Ok((virt, token))
}

/// Backward-compat wrapper for single-page (4 KiB) allocations used by existing bulk IPC.
pub fn alloc_shared_page(
    caller: &mut Process,
    pmm: &mut PhysicalMemoryManager,
    caps: &mut CapabilityBroker,
    hhdm_offset: VirtAddr,
) -> Result<(VirtAddr, CapabilityToken), SharedMemError> {
    alloc_shared_region(caller, pmm, caps, hhdm_offset, PAGE_SIZE)
}

pub fn map_shared_page(
    receiver: &mut Process,
    token: CapabilityToken,
    pmm: &mut PhysicalMemoryManager,
    caps: &mut CapabilityBroker,
    hhdm_offset: VirtAddr,
) -> Result<VirtAddr, SharedMemError> {
    // Check admission and count overflow before installing even one PTE.
    if caps.resolve_shared_region(token).is_none() {
        return Err(SharedMemError::InvalidToken);
    }
    if !caps.preflight_shared_mapping(token) {
        return Err(SharedMemError::OutOfMemory);
    }
    receiver
        .mapped_shared
        .try_reserve(1)
        .map_err(|_| SharedMemError::OutOfMemory)?;

    let (virt, size) = {
        let obj = caps
            .resolve_shared_region(token)
            .ok_or(SharedMemError::InvalidToken)?;
        let virt = match unsafe {
            receiver.address_space.map_shared_region(
                &obj.frames,
                crate::process::region::RegionBacking::SharedMemory(token.as_u64()),
                pmm,
                hhdm_offset,
            )
        } {
            Ok(virt) => virt,
            Err(error) => {
                crate::process::address_space::note_shm_peer_rollback();
                return Err(error);
            }
        };
        (virt, obj.size)
    };

    // Each new mapping increments the ref count; frames won't be freed until
    // every mapping has been released via free_shared_page / cleanup_shared_pages.
    caps.increment_map_count(token);

    receiver.mapped_shared.push((token, virt, size));
    #[cfg(feature = "gpu-comp-settlement")]
    trace_gpu_view(caps, receiver, token, virt, size, "map");
    #[cfg(all(debug_assertions, feature = "quota_lifecycle_test"))]
    super::quota_lifecycle::view(caps, receiver, token, virt.as_u64(), "attached");
    #[cfg(all(debug_assertions, feature = "fastlane_census_trace"))]
    caps.trace_view_add(receiver, token, virt.as_u64(), size);
    #[cfg(feature = "authenticated_exec_test")]
    crate::capability::exec_retirement_trace::unmap(
        receiver,
        token,
        virt.as_u64(),
        "new-map",
        caps.shared_region_map_count(token).unwrap_or(0),
    );

    Ok(virt)
}

pub fn free_shared_page(
    process: &mut Process,
    token: CapabilityToken,
    pmm: &mut PhysicalMemoryManager,
    caps: &mut CapabilityBroker,
    hhdm_offset: VirtAddr,
) -> Result<(), SharedMemError> {
    // Release the newest local view. A temporary map/copy/free must not
    // invalidate an older persistent surface mapped with the same token.
    let pos = process
        .mapped_shared
        .iter()
        .rposition(|(t, _, _)| *t == token)
        .ok_or(SharedMemError::InvalidToken)?;
    {
        let object = caps
            .shared_region_for_cleanup(token)
            .ok_or(SharedMemError::InternalInvariant)?;
        let (_, base_virt, sz) = process.mapped_shared[pos];
        if sz == 0
            || sz % PAGE_SIZE != 0
            || sz != object.size
            || object.frames.len() != sz / PAGE_SIZE
            || caps.shared_region_map_count(token).unwrap_or(0) == 0
        {
            return Err(SharedMemError::InternalInvariant);
        }
        for (index, expected_frame) in object.frames.iter().enumerate() {
            let offset = index
                .checked_mul(PAGE_SIZE)
                .ok_or(SharedMemError::InternalInvariant)?;
            let vaddr = base_virt
                .as_u64()
                .checked_add(offset as u64)
                .ok_or(SharedMemError::InternalInvariant)?;
            let page = Page::<Size4KiB>::from_start_address(VirtAddr::new(vaddr))
                .map_err(|_| SharedMemError::InternalInvariant)?;
            let mapped = unsafe { process.address_space.lookup_entry(page, hhdm_offset) };
            if !matches!(
                mapped,
                Some((physical, flags))
                    if physical == expected_frame.start_address()
                        && flags.contains(x86_64::structures::paging::PageTableFlags::PRESENT)
            ) {
                return Err(SharedMemError::InternalInvariant);
            }
        }
    }

    let (_, expected_base, expected_size) = process.mapped_shared[pos];
    #[cfg(all(debug_assertions, feature = "quota_lifecycle_test"))]
    super::quota_lifecycle::view(caps, process, token, expected_base.as_u64(), "before-unmap");
    let expected_region = process
        .address_space
        .lookup_region(expected_base.as_u64())
        .filter(|region| {
            region.start == expected_base.as_u64()
                && region.end == expected_base.as_u64() + expected_size as u64
                && region.kind == crate::process::region::MappingKind::SharedMemory
                && region.backing
                    == crate::process::region::RegionBacking::SharedMemory(token.as_u64())
        })
        .ok_or(SharedMemError::InternalInvariant)?;

    #[cfg(feature = "authenticated_exec_test")]
    crate::capability::exec_retirement_trace::unmap(
        process,
        token,
        expected_base.as_u64(),
        "request",
        caps.shared_region_map_count(token).unwrap_or(0),
    );
    #[cfg(all(debug_assertions, feature = "fastlane_mapping_test"))]
    crate::capability::channel_mapping::trace_unmap(
        caps,
        process,
        token,
        expected_base.as_u64(),
        "request",
    );
    #[cfg(all(debug_assertions, feature = "fastlane_census_trace"))]
    caps.trace_view_unmap(process, token, expected_base.as_u64(), expected_size, 0);
    {
        let (_, base_virt, sz) = process.mapped_shared[pos];
        let object = caps
            .shared_region_for_cleanup(token)
            .expect("preflighted SHM backing disappeared under broker lock");
        for (i, expected_frame) in object.frames.iter().enumerate() {
            let v = VirtAddr::new(base_virt.as_u64() + (i * PAGE_SIZE) as u64);
            let page = Page::<Size4KiB>::from_start_address(v)
                .expect("preflighted SHM page became unaligned");
            // unmap_page synchronously acknowledges remote invalidations.
            // After preflight, mutation cannot fail under the caller's VM /
            // scheduler lock. Fail-stop on an invariant breach: never publish
            // released references or let exit reclaim an uncertain mapping.
            let removed = unsafe { process.address_space.unmap_page(page, hhdm_offset) };
            assert_eq!(
                removed,
                Some(expected_frame.start_address()),
                "preflighted SHM unmap changed under scheduler lock"
            );
            // The leaf shootdown above has completed synchronously, so this
            // lower table is no longer reachable through any live translation.
            // Reclaim it only when it became empty, exactly as the munmap path
            // does; tables shared by any surviving mapping are retained.
            //
            // The debug-only `fastlane_m31_prerepair` evidence feature omits
            // this reclaim so the pre-repair retention mechanism can be
            // reproduced on demand. It is off by default, requires the M3.1B
            // fixture feature, and changes no authority or mapping decision.
            #[cfg(not(all(
                debug_assertions,
                feature = "fastlane_m31_retention_test",
                feature = "fastlane_m31_prerepair"
            )))]
            unsafe {
                process
                    .address_space
                    .reclaim_empty_tables_for_page(page, pmm, hhdm_offset);
            }
        }
        #[cfg(feature = "authenticated_exec_test")]
        crate::capability::exec_retirement_trace::unmap(
            process,
            token,
            base_virt.as_u64(),
            "complete",
            caps.shared_region_map_count(token).unwrap_or(0),
        );
        #[cfg(all(debug_assertions, feature = "fastlane_mapping_test"))]
        crate::capability::channel_mapping::trace_unmap(
            caps,
            process,
            token,
            base_virt.as_u64(),
            "complete",
        );
        #[cfg(all(debug_assertions, feature = "fastlane_census_trace"))]
        caps.trace_view_unmap(process, token, base_virt.as_u64(), sz, 1);
        debug_assert_eq!(sz / PAGE_SIZE, object.frames.len());
        process
            .address_space
            .remove_region_exact(expected_region)
            .expect("preflighted SHM ledger changed under scheduler lock");
        #[cfg(all(debug_assertions, feature = "quota_lifecycle_test"))]
        super::quota_lifecycle::view(caps, process, token, base_virt.as_u64(), "after-unmap");
        process.mapped_shared.remove(pos);
        // Decrement the mapping ref count; the broker returns the frames only
        // when this was the last live mapping, so the PMM is safe to reclaim them.
        #[cfg(all(debug_assertions, feature = "quota_lifecycle_test"))]
        let lifecycle_id = caps.lifecycle_resource(token);
        let released = caps.decrement_map_count(token);
        #[cfg(feature = "gpu-comp-settlement")]
        trace_gpu_view(caps, process, token, base_virt, sz, "unmap");
        #[cfg(all(debug_assertions, feature = "quota_lifecycle_test"))]
        super::quota_lifecycle::event(
            lifecycle_id,
            "reference-committed",
            process.pid as u64,
            caps.shared_region_map_count(token).unwrap_or(0) as u64,
        );
        #[cfg(feature = "authenticated_exec_test")]
        crate::capability::exec_retirement_trace::unmap(
            process,
            token,
            base_virt.as_u64(),
            if released.is_some() {
                "transfer-to-pmm"
            } else {
                "retained"
            },
            caps.shared_region_map_count(token).unwrap_or(0),
        );
        if let Some(backing) = released {
            backing.reclaim(pmm, caps);
        }
    }

    // Remove ownership tracking without freeing frames here — ref counting handles that.
    if !process.mapped_shared.iter().any(|(t, _, _)| *t == token) {
        if let Some(pos) = process.owned_shared.iter().position(|sp| sp.token == token) {
            process.owned_shared.remove(pos);
        }
    }
    Ok(())
}

#[cfg(feature = "gpu-comp-settlement")]
fn trace_gpu_view(
    caps: &mut CapabilityBroker,
    process: &Process,
    token: CapabilityToken,
    base: VirtAddr,
    size: usize,
    event: &str,
) {
    let publish = event == "create"
        && process.service_identity == ::sunlight_ipc::service_identity::GPU_COMP;
    if caps.trace_gpu_shared(token, publish) {
        crate::serial_println!(
            "[05I-SHM] {event} token={} pid={} vm={} va={} pages={} views={}",
            token.0, process.pid, process.address_space.identity().generation, base.as_u64(),
            size / PAGE_SIZE, caps.shared_region_map_count(token).unwrap_or(0)
        );
    }
}

/// Called on process exit (under sched lock) to release owned frames and unmap views.
pub fn cleanup_shared_pages(
    process: &mut Process,
    pmm: &mut PhysicalMemoryManager,
    caps: &mut CapabilityBroker,
) {
    if process.mapped_shared.is_empty() {
        process.owned_shared.clear();
        return;
    }
    let hhdm_offset = VirtAddr::new(
        crate::HHDM_REQ
            .response()
            .expect("SHM cleanup requires initialized HHDM")
            .offset,
    );
    // Use the same verified path for explicit free and exit. Do not drain the
    // tracking vector first: a failed preflight must keep backing pinned, and
    // the reaper must not proceed to reclaim an uncertain address space.
    while let Some(&(token, _, _)) = process.mapped_shared.last() {
        free_shared_page(process, token, pmm, caps, hhdm_offset)
            .expect("SHM exit cleanup invariant failed; backing remains pinned");
    }
    process.owned_shared.clear();
}
