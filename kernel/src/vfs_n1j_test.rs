//! Disposable queues driven by the existing authenticated VFS lifecycle.
use crate::{
    capability::delivery::RecipientIdentity,
    device_lease::*,
    vfs_n1i_test::{initialize, sector, Probe},
};
use alloc::vec::Vec;
#[cfg(feature = "vfs_c2i1_candidate")]
use alloc::boxed::Box;
use spin::Mutex;
use sunlight_block::{contract::Operation as WireOp, quiesce::DrainOutcome};
use sunlight_ipc::vfs_rpc::{lifecycle::Caller, registration::Registration};
use sunlight_virtio::{ResetState, VirtioBlk, QUEUE_PAGES};
use x86_64::PhysAddr;

struct Binding {
    #[cfg(feature = "vfs_c2i1_candidate")]
    committed_generation: Option<u64>,
    #[cfg(feature = "vfs_c1e1_test")]
    storage: Option<StorageReservation>,
    #[cfg(feature = "vfs_c2i1_candidate")]
    wire_generation: Option<u64>,
    registration: Registration,
    session: Session,
    pending: Option<(Lease, Operation, sunlight_block::contract::RequestId)>,
    retirement: Option<Transition>,
    image_retired: bool,
    #[cfg(feature = "vfs-n1m-test")]
    active: Option<Lease>,
    #[cfg(feature = "vfs-n1m-test")]
    settled: Option<Transition>,
}

#[cfg(feature = "vfs_c1e1_test")]
struct StorageReservation {
    caller: Caller,
    request: u64,
    source: u64,
    media: Media,
    generation: u64,
    cancelled: bool,
    #[cfg(feature = "vfs_c1e2_test")]
    received: bool,
    #[cfg(feature = "vfs_c1e2_test")]
    ready: bool,
}

#[cfg(feature = "vfs_c2i1_candidate")]
type UsbDisk = sunlight_block::usb_msc::Disk<crate::usb_xhci::Controller>;

struct Qualification {
    direct_connection: Option<u64>,
    #[cfg(feature = "vfs_c2j3a_candidate")]
    protected_target: Option<&'static str>,
    #[cfg(feature = "vfs_c2j2b_candidate")]
    automatic: bool,
    #[cfg(feature = "vfs_c2j2b_candidate")]
    reserved: bool,
    #[cfg(feature = "vfs_c2i1_candidate")]
    usb: Option<Box<UsbDisk>>,
    probe: Probe,
    media: Media,
    #[cfg(feature = "vfs_c1c_test")]
    source: sunlight_block::registry::DeviceInfo,
    #[cfg(feature = "vfs_c1c_test")]
    physical: sunlight_block::registry::DeviceInfo,
    binding: Option<Binding>,
    queue: PhysAddr,
    bounce: PhysAddr,
    done: bool,
}

static TEST: Mutex<Vec<Qualification>> = Mutex::new(Vec::new());

#[cfg(feature = "vfs_c2i1_candidate")]
pub(crate) fn direct_attachment_live(identity: (u64, u64, u64), generation: u64, connection: u64, committed: bool) -> bool {
    TEST.lock().iter().any(|test| {
        !test.done && test.direct_connection == Some(connection)
            && test.binding.as_ref().is_some_and(|binding| {
                let owner = binding.registration.owner;
                (owner.pid, owner.incarnation, owner.address_space_generation) == identity
                    && binding.retirement.is_none() && binding.settled.is_none()
                    && matches_generation(binding, generation)
                    && if committed { binding.committed_generation == Some(generation) } else {
                        binding.storage.as_ref().is_some_and(|entry| !entry.cancelled
                            && entry.source == test.source.id && entry.generation == generation)
                    }
                    && crate::storage::direct_connection(test.physical.id) == Some(connection)
            })
    })
}

#[cfg(feature = "vfs_c2j3a_candidate")]
static SHUTDOWN_STARTED: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

#[cfg(feature = "vfs_c2j3a_candidate")]
pub(crate) fn shutdown_started() -> bool {
    SHUTDOWN_STARTED.load(core::sync::atomic::Ordering::Acquire)
}

#[cfg(feature = "vfs_c2j3a_candidate")]
pub(crate) fn orderly_shutdown_required() -> bool {
    shutdown_started() || !TEST.lock().is_empty()
}

#[cfg(feature = "vfs_c2j3a_candidate")]
pub(crate) fn begin_shutdown() {
    if !SHUTDOWN_STARTED.swap(true, core::sync::atomic::Ordering::AcqRel) {
        shutdown_inventory("before", false);
        if crate::process::fd_table::FdTable::service_description_counts().1 != 0 {
            crate::sched::with_scheduler(|scheduler| {
                crate::process::fd_table::FdTable::log_service_descriptions();
                for process in &scheduler.processes {
                    for fd in 0..256 {
                        if let Some(entry) = process.fd_table.get(fd) {
                            if entry.handle.is_service() {
                                crate::serial_println!(
                                    "[VFS-SHUTDOWN] fd owner={:?} fd={fd} slot={}",
                                    crate::ipc::vfs_process_identity(process),
                                    entry.handle.service_index(),
                                );
                            }
                        }
                    }
                }
            });
        }
    }
}

#[cfg(feature = "vfs_c2j3a_candidate")]
pub(crate) fn shutdown_inventory(boundary: &str, require_settled: bool) -> bool {
    let (rows, refs) = crate::process::fd_table::FdTable::service_description_counts();
    crate::serial_println!("[VFS-SHUTDOWN] {boundary} descriptions={rows} refs={refs}");
    let tests = TEST.lock();
    let mut settled = rows == 0 && refs == 0;
    for test in tests.iter() {
        let snapshot = test.probe.authority.snapshot();
        let committed = test.binding.as_ref().and_then(|binding| binding.committed_generation);
        let obligations = test.binding.as_ref().is_some_and(|binding| {
            binding.storage.is_some() || binding.active.is_some() || binding.pending.is_some()
                || binding.settled.is_some() || binding.retirement.is_some()
        });
        let (pending, mappings, retained) = if let Some(disk) = test.probe.device.as_ref() {
            (disk.outstanding().is_some(), disk.mapping_users(), (QUEUE_PAGES + 1) * 4096)
        } else {
            (false, None, if test.direct_connection.is_some() { 0 } else { crate::usb_xhci::DMA_PAGES * 4096 })
        };
        let retired_direct = test.direct_connection.is_some() && test.done;
        let idle = (retired_direct || test.transport_idle()) && !pending
            && (mappings == Some(0) || test.is_usb());
        crate::serial_println!(
            "[VFS-SHUTDOWN] {boundary} parent={} status={:?} committed={committed:?} active_lease={} pending_blocks={} transport_pending={pending} mapping_users={mappings:?} flush_pending={} retained_data={} unresolved={obligations} retained_dma={retained} reclaimed_dma=0",
            test.physical.id, snapshot.status, snapshot.lease.is_some(), snapshot.outstanding,
            snapshot.flush_pending, snapshot.retained_data,
        );
        settled &= committed.is_none() && !obligations && snapshot.status == Status::Vacant
            && snapshot.outstanding == 0 && snapshot.retained_data == 0
            && !snapshot.flush_pending && idle;
    }
    !require_settled || settled
}

#[cfg(feature = "vfs_c2j3a_native_io_test")]
static BOOT_IO_CLOSE_ACKS: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

#[cfg(feature = "vfs_c2j3a_native_io_test")]
pub(crate) fn record_boot_io_close_ack() {
    BOOT_IO_CLOSE_ACKS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
}

#[cfg(feature = "vfs_c2j3a_native_io_test")]
pub(crate) fn check_pre_poweroff() -> bool {
    let tests = TEST.lock();
    let closed = BOOT_IO_CLOSE_ACKS.load(core::sync::atomic::Ordering::Relaxed);
    crate::serial_println!("[BOOT-IO] pre-poweroff acknowledged service closes={}", closed);
    let mut ready = tests.len() == 2 && closed == 18;
    for test in tests.iter() {
        let snapshot = test.probe.authority.snapshot();
        let binding = test.binding.as_ref().expect("registered qualification parent");
        let (pending, mappings, retained) = test.probe.device.as_ref().map_or(
            (false, None, crate::usb_xhci::DMA_PAGES * 4096),
            |disk| (
                disk.outstanding().is_some(),
                disk.mapping_users(),
                (QUEUE_PAGES + 1) * 4096,
            ),
        );
        crate::serial_println!(
            "[BOOT-IO] pre-poweroff parent={} status={:?} lease={:?} committed={:?} outstanding={} transport_outstanding={} mapping_users={:?} flush_pending={} retained_data={} settling={} retained_dma={}",
            test.physical.id, snapshot.status, snapshot.lease.as_ref().map(Lease::generation),
            binding.committed_generation, snapshot.outstanding, pending,
            mappings, snapshot.flush_pending, snapshot.retained_data,
            binding.settled.is_some() || binding.retirement.is_some(),
            retained,
        );
        let expected = if test.protected_target.is_some() {
            snapshot.status == Status::Active && binding.committed_generation.is_some()
        } else {
            snapshot.status == Status::Vacant && binding.committed_generation.is_none()
        };
        ready &= expected && binding.retirement.is_none() && binding.settled.is_none()
            && snapshot.outstanding == 0 && snapshot.retained_data == 0 && !snapshot.flush_pending
            && test.transport_idle();
    }
    ready
}

#[cfg(feature = "vfs_c2i1_candidate")]
pub(crate) fn has_storage_parent() -> bool {
    #[cfg(feature = "vfs_c2j2b_candidate")]
    return TEST.lock().iter().any(|test| test.automatic);
    #[cfg(not(feature = "vfs_c2j2b_candidate"))]
    !TEST.lock().is_empty()
}

#[cfg(feature = "vfs_c2j2b_candidate")]
pub(crate) fn automatic_storage_parent(parent: u64) -> bool {
    TEST.lock().iter().any(|test| test.physical.id == parent && test.automatic && !test.done)
}

#[cfg(feature = "vfs_c2i1_candidate")]
static NEXT_GENERATION: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(1);

#[cfg(feature = "vfs_c2i1_candidate")]
fn next_generation() -> Result<u64, Error> {
    use core::sync::atomic::Ordering::Relaxed;
    NEXT_GENERATION.fetch_update(Relaxed, Relaxed, |id| id.checked_add(1))
        .map_err(|_| Error::Busy)
}

#[cfg(feature = "vfs_c1e1_test")]
fn transaction(test: &Qualification, registration: Registration, caller: Caller, request: u64) -> bool {
    test.binding.as_ref().is_some_and(|binding| {
        binding.registration == registration && binding.storage.as_ref().is_some_and(|entry| {
            entry.request == request && entry.caller == caller
        })
    })
}

#[cfg(feature = "vfs-n1m-test")]
fn matches_generation(binding: &Binding, generation: u64) -> bool {
    #[cfg(feature = "vfs_c2i1_candidate")]
    return binding.active.is_some() && binding.wire_generation == Some(generation);
    #[cfg(not(feature = "vfs_c2i1_candidate"))]
    binding.active.as_ref().is_some_and(|lease| lease.generation() == generation)
}

#[cfg(feature = "vfs_c1e2_test")]
pub(crate) fn reserves_storage_parent(parent: u64) -> bool {
    // Installed ownership authority fences legacy construction even before an
    // exclusive on-demand reservation settles. Automatic publication uses the
    // separate automatic flag; reserved tracks exclusive lease ownership.
    TEST.lock().iter().any(|test| test.physical.id == parent && !test.done)
}

#[cfg(not(feature = "vfs_c1c_test"))]
const WHOLE: Extent = Extent {
    offset: 0,
    length: BLOCKS * 512,
};
#[cfg(not(feature = "vfs_c1c_test"))]
const BLOCKS: u64 = if cfg!(feature = "vfs-n1o-test") {
    131072
} else {
    8192
};
const READ_WRITE: Rights = Rights {
    read: true,
    write: true,
    flush: true,
};

#[cfg(not(feature = "vfs_c2j3a_candidate"))]
pub(crate) fn install(
    device: VirtioBlk,
    queue: PhysAddr,
    bounce: PhysAddr,
    #[cfg(feature = "vfs_c1c_test")] source: u64,
    #[cfg(feature = "vfs_c2j2b_candidate")] automatic: bool,
) {
    install_inner(device, queue, bounce,
        #[cfg(feature = "vfs_c1c_test")] source,
        #[cfg(feature = "vfs_c2j2b_candidate")] automatic,
        None,
        false,
    );
}

#[cfg(feature = "vfs_c2j3a_candidate")]
pub(crate) fn install_protected_boot(
    device: VirtioBlk, queue: PhysAddr, bounce: PhysAddr, source: u64, target: &'static str,
) {
    install_inner(device, queue, bounce, source, false, Some(target), true);
}

#[cfg(feature = "vfs_c2j3a_candidate")]
pub(crate) fn install_configured_boot_parent(
    device: VirtioBlk, queue: PhysAddr, bounce: PhysAddr, parent: u64,
) {
    install_inner(device, queue, bounce, parent, false, None, true);
}

#[cfg(feature = "vfs_c2j3a_candidate")]
pub(crate) fn install_discovered_parent(
    device: VirtioBlk, queue: PhysAddr, bounce: PhysAddr, parent: u64, automatic: bool,
) {
    install_inner(device, queue, bounce, parent, automatic, None, true);
}

#[cfg(feature = "vfs_c2j3a_candidate")]
pub(crate) fn protected_boot() -> Option<(u64, &'static str)> {
    TEST.lock().iter().find_map(|test| {
        (!test.done).then_some((test.source.id, test.protected_target?))
    })
}

fn install_inner(
    mut device: VirtioBlk,
    queue: PhysAddr,
    bounce: PhysAddr,
    #[cfg(feature = "vfs_c1c_test")] source: u64,
    #[cfg(feature = "vfs_c2j2b_candidate")] automatic: bool,
    _protected_target: Option<&'static str>,
    settled_boot_transport: bool,
) {
    // The disposable qualification initializer is scoped to its UP fixture.
    // Boot hands off a settled queue before AP startup. Runtime requests and
    // retirement both take TEST, the sole owner of the polled queue and bounce
    // frame. No interrupt handler consumes its used ring.
    if !settled_boot_transport {
        assert!(crate::MP_REQ
            .response()
            .is_none_or(|response| response.cpus().len() == 1));
    }
    #[cfg(feature = "vfs_c1c_test")]
    let (physical, source) = crate::storage::DEVICES.lock().resolve_extent(source).unwrap();
    #[cfg(feature = "vfs_c1c_test")]
    assert_eq!(physical.blocks, device.block_count());
    let probe = if settled_boot_transport {
        if device.outstanding().is_some() || device.has_uncertain_io()
            || device.mapping_users() != Some(0) || !device.supports_write()
            || !device.supports_flush() || device.geometry().logical_block != 512
        {
            return;
        }
        let mut sector = [0; 512];
        let receipt = unsafe { device.read_typed(0, &mut sector) };
        if receipt.legacy().is_err() || device.has_uncertain_io() {
            return;
        }
        let mut previous = None;
        crate::vfs_n1h_test::verify(&device, &mut previous, receipt, WireOp::Read, 0);
        Probe { device: Some(device), authority: DeviceLease::new(), previous, data: 0, barriers: 0 }
    } else {
        initialize(device)
    };
    let media = probe
        .authority
        .register_media(Geometry {
            #[cfg(feature = "vfs_c1c_test")]
            blocks: physical.blocks,
            #[cfg(not(feature = "vfs_c1c_test"))]
            blocks: BLOCKS,
            block_bytes: 512,
        })
        .unwrap();
    let mut slots = TEST.lock();
    #[cfg(feature = "vfs_c1c_test")]
    assert!(!slots.iter().any(|test| test.physical.id == physical.id));
    #[cfg(not(feature = "vfs_c2i1_candidate"))]
    assert!(slots.is_empty());
    slots.push(Qualification {
        direct_connection: None,
        #[cfg(feature = "vfs_c2j3a_candidate")]
        protected_target: _protected_target,
        #[cfg(feature = "vfs_c2j2b_candidate")]
        automatic,
        #[cfg(feature = "vfs_c2j2b_candidate")]
        reserved: automatic || _protected_target.is_some(),
        #[cfg(feature = "vfs_c2i1_candidate")]
        usb: None,
        probe,
        media,
        #[cfg(feature = "vfs_c1c_test")]
        physical,
        #[cfg(feature = "vfs_c1c_test")]
        source,
        binding: None,
        queue,
        bounce,
        done: false,
    });
    #[cfg(feature = "vfs_c2i1_candidate")]
    let virtio_count = slots.iter().filter(|test| !test.is_usb()).count();
    #[cfg(feature = "vfs_c2i1_candidate")]
    crate::serial_println!(
        "[VFS-C2J1A] retained parent={} queue={:#x} bounce={:#x} bytes={} bindings={} aggregate_bytes={}",
        physical.id, queue.as_u64(), bounce.as_u64(), (QUEUE_PAGES + 1) * 4096,
        virtio_count, virtio_count * (QUEUE_PAGES + 1) * 4096
    );
}

#[cfg(feature = "vfs_c2i1_candidate")]
pub(crate) fn install_usb(disk: UsbDisk, dma: PhysAddr, source: u64, #[cfg(feature = "vfs_c2j2b_candidate")] automatic: bool) {
    let (physical, source) = crate::storage::DEVICES.lock().resolve_extent(source).unwrap();
    let authority = DeviceLease::new();
    let media = authority.register_media(Geometry { blocks: physical.blocks, block_bytes: 512 }).unwrap();
    TEST.lock().push(Qualification {
        direct_connection: None,
        #[cfg(feature = "vfs_c2j3a_candidate")]
        protected_target: None,
        #[cfg(feature = "vfs_c2j2b_candidate")]
        automatic,
        #[cfg(feature = "vfs_c2j2b_candidate")]
        reserved: automatic,
        usb: Some(Box::new(disk)),
        probe: Probe { device: None, authority, previous: None, data: 0, barriers: 0 },
        media,
        physical,
        source,
        binding: None,
        queue: dma,
        bounce: dma + 0x4000u64,
        done: false,
    });
}

impl Qualification {
    #[cfg(feature = "vfs_c2i1_candidate")]
    fn is_usb(&self) -> bool {
        self.physical.operations & sunlight_block::registry::USB != 0
    }

    #[cfg(feature = "vfs_c1e2_test")]
    fn transport_idle(&self) -> bool {
        #[cfg(feature = "vfs_c2j2b_candidate")]
        if self.direct_connection.is_some() {
            return crate::storage::direct_connection(self.physical.id) == self.direct_connection;
        }
        #[cfg(feature = "vfs_c2i1_candidate")]
        if self.is_usb() {
            return self.usb.as_ref().is_some_and(|disk| disk.transport().media_present()) && !self.done;
        }
        let disk = self.probe.device.as_ref().unwrap();
        disk.outstanding().is_none() && disk.mapping_users() == Some(0)
    }
}

pub(crate) fn bind(registration: Registration) {
    let mut slot = TEST.lock();
    for test in slot.iter_mut().filter(|test| test.binding.is_none() && !test.done) {
        bind_parent(test, registration);
    }
}

fn bind_parent(test: &mut Qualification, registration: Registration) {
    let session = test
        .probe
        .authority
        .bind_registration(registration)
        .unwrap();
    test.binding = Some(Binding {
        #[cfg(feature = "vfs_c2i1_candidate")]
        committed_generation: None,
        #[cfg(feature = "vfs_c1e1_test")]
        storage: None,
        #[cfg(feature = "vfs_c2i1_candidate")]
        wire_generation: None,
        registration,
        session,
        pending: None,
        retirement: None,
        image_retired: false,
        #[cfg(feature = "vfs-n1m-test")]
        active: None,
        #[cfg(feature = "vfs-n1m-test")]
        settled: None,
    });
    crate::serial_println!("[VFS-N1J] authenticated {:?}", registration);
}

#[cfg(feature = "vfs_c1e1_test")]
pub(crate) fn acquire_storage(
    registration: Registration,
    caller: Caller,
    request: u64,
    source: u64,
    #[cfg(feature = "vfs_c2j3a_candidate")] protected_path: Option<&str>,
) -> Result<u64, Error> {
    #[cfg(feature = "vfs_c2j3a_candidate")]
    let boot = protected_path.is_some();
    #[cfg(all(feature = "vfs_c2j2b_candidate", not(feature = "vfs_c2j3a_candidate")))]
    let boot = false;
    #[cfg(feature = "vfs_c2j2b_candidate")]
    let (physical, extent) = if boot {
        crate::storage::DEVICES.lock().resolve_extent(source).ok_or(Error::Stale)?
    } else {
        crate::storage::service_mount_extent(source).map_err(|_| Error::Unauthorized)?
    };
    let mut slot = TEST.lock();
    #[cfg(feature = "vfs_c2j2b_candidate")]
    if let Some(connection) = crate::storage::direct_connection(source) {
        if !slot.iter().any(|entry| entry.physical.id == source) {
            let authority = DeviceLease::new();
            let media = authority.register_media(Geometry { blocks: physical.blocks, block_bytes: 512 })?;
            let mut entry = Qualification {
                direct_connection: Some(connection),
                #[cfg(feature = "vfs_c2j3a_candidate")]
                protected_target: None,
                automatic: false,
                reserved: false, usb: None,
                probe: Probe { device: None, authority, previous: None, data: 0, barriers: 0 },
                media, physical, source: extent, binding: None,
                queue: PhysAddr::zero(), bounce: PhysAddr::zero(), done: false,
            };
            bind_parent(&mut entry, registration);
            slot.push(entry);
        }
    }
    #[cfg(feature = "vfs_c2j2b_candidate")]
    let test = slot.iter_mut().find(|test| !test.done && test.physical == physical).ok_or(Error::Stale)?;
    #[cfg(feature = "vfs_c2j3a_candidate")]
    if test.protected_target != protected_path
        || (boot && (test.source != extent || !test.transport_idle()
            || test.probe.device.as_ref().is_none_or(VirtioBlk::has_uncertain_io)))
    {
        return Err(Error::Unauthorized);
    }
    #[cfg(not(feature = "vfs_c2j2b_candidate"))]
    let test = slot.iter_mut().find(|test| !test.done && test.source.id == source).ok_or(Error::Stale)?;
    #[cfg(feature = "vfs_c2i1_candidate")]
    if test.is_usb() && !test.transport_idle() {
        return Err(Error::NoMedia);
    }
    let binding = test.binding.as_mut()
        .filter(|binding| binding.registration == registration && binding.retirement.is_none())
        .ok_or(Error::Unauthorized)?;
    if binding.active.is_some() || binding.settled.is_some() || binding.storage.is_some() {
        return Err(Error::Busy);
    }
    #[cfg(feature = "vfs_c2j2b_candidate")]
    if crate::storage::DEVICES.lock().resolve_extent(source) != Some((physical, extent)) {
        return Err(Error::Stale);
    }
    #[cfg(not(feature = "vfs_c2j2b_candidate"))]
    if test.source.id != source
        || crate::storage::DEVICES.lock().resolve_extent(source) != Some((test.physical, test.source))
    {
        return Err(Error::Stale);
    }
    #[cfg(feature = "vfs_c2i1_candidate")]
    let generation = next_generation()?;
    let lease = test.probe.authority.acquire_authenticated(
        &test.media,
        &binding.session,
        Extent { offset: 0, length: test.physical.blocks.checked_mul(512).ok_or(Error::Unauthorized)? },
        if test.direct_connection.is_some() { Rights { read: true, write: false, flush: false } } else { READ_WRITE },
    )?;
    #[cfg(feature = "vfs_c2j2b_candidate")]
    {
        if !test.reserved {
            crate::serial_println!("[VFS-C2J2C] on-demand parent={} source={} lease={}", physical.id, source, generation);
        }
        test.reserved = true;
        test.source = extent;
    }
    #[cfg(not(feature = "vfs_c2i1_candidate"))]
    let generation = lease.generation();
    #[cfg(feature = "vfs_c2i1_candidate")]
    { binding.wire_generation = Some(generation); }
    binding.storage = Some(StorageReservation {
        caller, request, source, media: test.media.clone(), generation, cancelled: false,
        #[cfg(feature = "vfs_c1e2_test")]
        received: false,
        #[cfg(feature = "vfs_c1e2_test")]
        ready: false,
    });
    binding.active = Some(lease);
    #[cfg(any(feature = "vfs_c2j1a_native_test", feature = "vfs_c2j1b_candidate"))]
    crate::serial_println!(
        "[VFS-C2J1A-NATIVE] acquired parent={} source={} start={} blocks={} lease={} epoch={}",
        test.physical.id, source, test.source.start, test.source.blocks, generation, registration.epoch
    );
    Ok(generation)
}

#[cfg(feature = "vfs_c1e1_test")]
pub(crate) fn storage_reply(
    registration: Registration,
    caller: Caller,
    request: u64,
    source: u64,
    generation: u64,
    errno: u64,
    consume: bool,
) -> bool {
    let mut slot = TEST.lock();
    let Some(test) = slot.iter_mut().find(|test| transaction(test, registration, caller, request)) else { return errno != 0 };
    #[cfg(feature = "vfs_c1e2_test")]
    let transport_idle = test.transport_idle();
    let Some(binding) = test.binding.as_mut()
        .filter(|binding| binding.registration == registration && binding.retirement.is_none())
    else { return false };
    let Some(reservation) = binding.storage.as_ref().filter(|entry| entry.request == request)
    else { return errno != 0 };
    let retained = cfg!(feature = "vfs_c1e2_test") && errno == 0;
    let snapshot = test.probe.authority.snapshot();
    let ownership_valid = if retained {
        #[cfg(feature = "vfs_c1e2_test")]
        if !reservation.ready || !transport_idle
        {
            return false;
        }
        matches_generation(binding, generation)
            && snapshot.status == Status::Active
            && snapshot.outstanding == 0 && snapshot.retained_data == 0 && !snapshot.flush_pending
    } else {
        binding.active.is_none() && snapshot.status == Status::Vacant
    };
    if reservation.cancelled || reservation.caller != caller || reservation.source != source
        || !ownership_valid || binding.settled.is_some()
        || (errno == 0 && (reservation.generation != generation
            || reservation.media != test.media
            || crate::storage::DEVICES.lock().resolve_extent(source) != Some((test.physical, test.source))))
    {
        return false;
    }
    #[cfg(feature = "vfs_c1e2_test")]
    if consume && retained {
        binding.storage.as_mut().unwrap().received = true;
    }
    if consume && !retained {
        binding.storage = None;
    }
    true
}

#[cfg(feature = "vfs_c1e1_test")]
pub(crate) fn cancel_storage(registration: Registration, caller: Caller, request: u64) {
    let mut slot = TEST.lock();
    let Some(binding) = slot.iter_mut().find(|test| transaction(test, registration, caller, request)).and_then(|test| test.binding.as_mut())
        .filter(|binding| binding.registration == registration)
    else { return };
    if let Some(reservation) = binding.storage.as_mut()
        .filter(|reservation| reservation.caller == caller && reservation.request == request)
    {
        if binding.active.is_some() || binding.settled.is_some() {
            reservation.cancelled = true;
        } else {
            binding.storage = None;
        }
    }
}

#[cfg(feature = "vfs_c1e2_test")]
pub(crate) fn validate_storage_publication(
    registration: Registration,
    caller: Caller,
    cookie: u64,
    commit_generation: Option<u64>,
) -> bool {
    let mut slot = TEST.lock();
    let Some(test) = slot.iter_mut().find(|test| !test.done && transaction(test, registration, caller, cookie)) else { return false };
    let transport_idle = test.transport_idle();
    let Some(binding) = test.binding.as_mut().filter(|binding| {
        binding.registration == registration && binding.retirement.is_none()
    }) else { return false };
    let Some(entry) = binding.storage.as_ref() else { return false };
    let snapshot = test.probe.authority.snapshot();
    let valid = entry.caller == caller && entry.request == cookie && entry.received && entry.ready
        && !entry.cancelled && entry.media == test.media && entry.source == test.source.id
        && binding.settled.is_none()
        && matches_generation(binding, entry.generation)
        && binding.active.as_ref().is_some_and(|lease| lease.owner() == registration)
        && snapshot.status == Status::Active && snapshot.outstanding == 0
        && snapshot.retained_data == 0 && !snapshot.flush_pending
        && transport_idle
        && crate::storage::DEVICES.lock().resolve_extent(entry.source)
            == Some((test.physical, test.source));
    if let Some(generation) = commit_generation {
        if !cfg!(feature = "vfs_c1e10_test") || !valid || entry.generation != generation {
            return false;
        }
        binding.storage = None;
        #[cfg(feature = "vfs_c2i1_candidate")]
        {
            binding.committed_generation = Some(generation);
            #[cfg(any(feature = "vfs_c2j1a_native_test", feature = "vfs_c2j1b_candidate"))]
            crate::serial_println!(
                "[VFS-C2J1A-NATIVE] committed parent={} lease={}",
                test.physical.id, generation
            );
        }
    }
    valid
}

#[cfg(feature = "vfs_c2i1_candidate")]
pub(crate) fn committed_storage_live(source: u64) -> bool {
    let slot = TEST.lock();
    slot.iter().filter(|test| !test.done && test.source.id == source).any(|test| {
        test.binding.as_ref().is_some_and(|binding| {
            binding.retirement.is_none()
                && binding.settled.is_none()
                && binding.committed_generation.is_some_and(|generation| {
                    matches_generation(binding, generation)
                })
                && test.probe.authority.snapshot().status == Status::Active
        })
    })
}

#[cfg(not(feature = "vfs-n1m-test"))]
pub(crate) fn run_registered(caller: Caller) {
    let mut slot = TEST.lock();
    let Some(test) = slot.first_mut().filter(|test| !test.done) else {
        return;
    };
    let Some(binding) = test.binding.as_mut() else {
        return;
    };
    let owner = binding.registration.owner;
    if owner.pid != caller.pid
        || owner.incarnation != caller.incarnation
        || owner.address_space_generation != caller.address_space_generation
        || binding.pending.is_some()
        || binding.retirement.is_some()
    {
        return;
    }
    let probe = &mut test.probe;
    let mut generation = 0;
    let mut previous_write = None;
    for cycle in 0..64u8 {
        let lease = probe
            .authority
            .acquire_authenticated(&test.media, &binding.session, WHOLE, READ_WRITE)
            .unwrap();
        assert_eq!(lease.owner(), binding.registration);
        assert!(lease.generation() > generation);
        generation = lease.generation();
        if let Some((range, bytes)) = previous_write.take() {
            let read = probe
                .authority
                .read_authenticated(&binding.session, &lease, range)
                .unwrap();
            assert_eq!(probe.execute(read), bytes);
        }
        let range = sector(128 + u64::from(cycle));
        let bytes = core::array::from_fn(|index| cycle ^ index as u8);
        let write = probe
            .authority
            .write_authenticated(&binding.session, &lease, range, bytes)
            .unwrap();
        probe.execute(write);
        let flush = probe
            .authority
            .request_flush(&binding.session, &lease)
            .unwrap();
        probe.barrier(&flush);
        let release = probe.authority.begin_release(&lease).unwrap();
        assert_eq!(probe.authority.finish(&release), Err(Error::Busy));
        probe.barrier(&release);
        assert_eq!(probe.authority.finish(&release), Ok(None));
        assert_eq!(probe.authority.snapshot().status, Status::Vacant);
        previous_write = Some((range, bytes));
    }

    let lease = probe
        .authority
        .acquire_authenticated(&test.media, &binding.session, WHOLE, READ_WRITE)
        .unwrap();
    assert_eq!(lease.owner(), binding.registration);
    assert!(lease.generation() > generation);
    let (range, bytes) = previous_write.unwrap();
    let read = probe
        .authority
        .read_authenticated(&binding.session, &lease, range)
        .unwrap();
    assert_eq!(probe.execute(read), bytes);
    let write = probe
        .authority
        .write_authenticated(&binding.session, &lease, range, bytes)
        .unwrap();
    let (lba, payload) = probe.authority.command(&write).unwrap();
    let id = unsafe { probe.device.as_mut().unwrap().start_write(lba, &payload.unwrap()) }.unwrap();
    assert_eq!(probe.device.as_mut().unwrap().outstanding(), Some(id));
    assert_eq!(probe.device.as_mut().unwrap().mapping_users(), Some(1));
    binding.pending = Some((lease, write, id));
}

#[cfg(feature = "vfs-n1m-test")]
pub(crate) fn native_block(
    caller: Caller,
    op: u64,
    lba: u64,
    generation: u64,
    bytes: &mut Block,
) -> Result<u64, Error> {
    let mut slot = TEST.lock();
    let test = slot
        .iter_mut()
        .find(|test| !test.done && test.binding.as_ref().is_some_and(|binding| {
            let owner = binding.registration.owner;
            owner.pid == caller.pid && owner.incarnation == caller.incarnation
                && owner.address_space_generation == caller.address_space_generation
                && (op == 0x100 && !cfg!(feature = "vfs_c1e1_test")
                    || matches_generation(binding, generation))
        }))
        .ok_or(Error::Unauthorized)?;
    #[cfg(feature = "vfs_c2i1_candidate")]
    if test.is_usb() && test.usb.as_ref().is_some_and(|disk| !disk.transport().media_present()) {
        let parent = test.physical.id;
        let index = slot.iter().position(|test| test.physical.id == parent).ok_or(Error::Stale)?;
        run_usb_work(slot, index, UsbWork::Remove, bytes)?;
        return Err(Error::NoMedia);
    }
    #[cfg(feature = "vfs_c2i1_candidate")]
    if test.direct_connection.is_none() && test.is_usb() && matches!(op, 0x101..=0x103 | 0x106) {
        let parent = test.physical.id;
        return usb_block(slot, parent, op, lba, bytes);
    }
    let binding = test.binding.as_mut().ok_or(Error::Unauthorized)?;
    let owner = binding.registration.owner;
    if owner.pid != caller.pid
        || owner.incarnation != caller.incarnation
        || owner.address_space_generation != caller.address_space_generation
        || binding.pending.is_some()
        || binding.retirement.is_some()
    {
        return Err(Error::Unauthorized);
    }
    let probe = &mut test.probe;
    if op == 0x100 {
        if cfg!(feature = "vfs_c1e1_test") {
            return Err(Error::Unauthorized);
        }
        if generation != 0 || binding.active.is_some() {
            return Err(Error::Busy);
        }
        #[cfg(feature = "vfs_c1c_test")]
        let whole = {
            let registry = crate::storage::DEVICES.lock();
            if registry.resolve_extent(test.source.id) != Some((test.physical, test.source)) {
                return Err(Error::Stale);
            }
            Extent {
                offset: 0,
                length: test.physical.blocks.checked_mul(512).ok_or(Error::Unauthorized)?,
            }
        };
        #[cfg(not(feature = "vfs_c1c_test"))]
        let whole = WHOLE;
        let lease = probe.authority.acquire_authenticated(
            &test.media,
            &binding.session,
            whole,
            READ_WRITE,
        )?;
        let generation = lease.generation();
        binding.active = Some(lease);
        #[cfg(feature = "vfs_c1c_test")]
        crate::serial_println!(
            "[VFS-C1C] lease={} disk={} source={} start={} blocks={} whole={}",
            generation, test.physical.id, test.source.id, test.source.start,
            test.source.blocks, test.physical.blocks
        );
        return Ok(generation);
    }
    let lease = binding
        .active
        .as_ref()
        .ok_or(Error::Stale)?;
    if let Some(connection) = test.direct_connection {
        match op {
            #[cfg(feature = "vfs_c2i1_candidate")]
            0x111 => return Ok(u64::from(binding.committed_generation == Some(generation))),
            0x110 if binding.settled.is_none() => return Ok(u64::from(
                crate::storage::direct_connection(test.physical.id) != Some(connection))),
            0x101..=0x105 => return Err(Error::Unauthorized),
            0x106 => {
                binding.settled = Some(probe.authority.settle_read_only(lease)?);
                return Ok(0);
            }
            0x10f if binding.settled.is_none()
                && crate::storage::direct_connection(test.physical.id) == Some(connection) => return Ok(connection),
            0x10f => return Err(Error::NoMedia),
            _ => {}
        }
    } else if op == 0x10f { return Ok(0); }
    #[cfg(feature = "vfs_c2i1_candidate")]
    if matches!(op, 0x101..=0x103 | 0x10d | 0x10e) {
        if binding.settled.is_some()
            || crate::storage::DEVICES.lock().resolve_extent(test.source.id)
                != Some((test.physical, test.source))
        {
            return Err(Error::Stale);
        }
        match op {
            0x10d => return Ok(test.source.start),
            0x10e => return Ok(test.source.blocks),
            _ => {}
        }
    }
    if cfg!(feature = "vfs-n1o-test") && matches!(op, 0x104 | 0x105) {
        return Err(Error::Unauthorized);
    }
    match op {
        0x101..=0x102 | 0x105 => {
            #[cfg(feature = "vfs_c1c_test")]
            let window = test.source.start..test.source.start.checked_add(test.source.blocks).ok_or(Error::Stale)?;
            #[cfg(not(feature = "vfs_c1c_test"))]
            let window = if cfg!(feature = "vfs-n1o-test") {
                2048..BLOCKS
            } else {
                128..192
            };
            if !window.contains(&lba) || (op == 0x105 && lba != 191) {
                return Err(Error::Unauthorized);
            }
            let range = sector(lba);
            if op == 0x101 {
                let ticket = probe
                    .authority
                    .read_authenticated(&binding.session, lease, range)?;
                *bytes = probe.execute(ticket);
            } else {
                let ticket =
                    probe
                        .authority
                        .write_authenticated(&binding.session, lease, range, *bytes)?;
                if op == 0x105 {
                    let (lba, payload) = probe.authority.command(&ticket)?;
                    let id = unsafe { probe.device.as_mut().unwrap().start_write(lba, &payload.unwrap()) }
                        .unwrap_or_else(|_| {
                            probe.fence_transport();
                            panic!("VFS-N1M: submission failed; medium remains fenced");
                        });
                    binding.pending = Some((binding.active.take().unwrap(), ticket, id));
                    return Ok(id.generation);
                }
                probe.execute(ticket);
            }
        }
        0x103 => {
            let flush = probe.authority.request_flush(&binding.session, lease)?;
            probe.barrier(&flush);
        }
        0x104 if !cfg!(feature = "vfs_c1e1_test") => {
            let release = probe.authority.begin_release(lease)?;
            probe.barrier(&release);
            probe.authority.finish(&release)?;
            binding.active = None;
        }
        0x106 => {
            let release = probe.authority.begin_release(lease)?;
            probe.barrier(&release);
            let snapshot = probe.authority.snapshot();
            assert_eq!(
                (
                    snapshot.outstanding,
                    snapshot.retained_data,
                    snapshot.flush_pending
                ),
                (0, 0, false)
            );
            assert_eq!(probe.device.as_mut().unwrap().outstanding(), None);
            assert_eq!(probe.device.as_mut().unwrap().mapping_users(), Some(0));
            binding.settled = Some(release);
            crate::serial_println!(
                "[VFS-N1O] settled lease={} pending=0 mapping_users=0 queue={:#x} bounce={:#x} retained_bytes={}",
                generation, test.queue.as_u64(), test.bounce.as_u64(), (QUEUE_PAGES + 1) * 4096
            );
        }
        0x107 => {
            probe
                .authority
                .finish(binding.settled.as_ref().ok_or(Error::Stale)?)?;
            let snapshot = probe.authority.snapshot();
            assert_eq!(
                (snapshot.status, snapshot.outstanding, snapshot.retained_data, snapshot.flush_pending),
                (Status::Vacant, 0, 0, false)
            );
            if let Some(disk) = probe.device.as_ref() {
                assert_eq!(disk.outstanding(), None);
                assert_eq!(disk.mapping_users(), Some(0));
            }
            binding.settled = None;
            binding.active = None;
            #[cfg(feature = "vfs_c2i1_candidate")]
            { binding.wire_generation = None; binding.committed_generation = None; }
            if test.direct_connection.is_some_and(|generation|
                crate::storage::direct_connection(test.physical.id) != Some(generation)) {
                test.done = true;
            }
            #[cfg(feature = "vfs_c1e1_test")]
            if binding.storage.as_ref().is_some_and(|entry| {
                entry.cancelled || {
                    #[cfg(feature = "vfs_c1e2_test")]
                    { entry.received }
                    #[cfg(not(feature = "vfs_c1e2_test"))]
                    { false }
                }
            }) {
                binding.storage = None;
            }
            crate::serial_println!("[VFS-N1O] released lease={}", generation);
        }
        0x108 => probe.authority.transport_lost(lease)?,
        0x109 => {
            probe.authority.with_attachment_pin(&binding.session, lease, || ())?;
            #[cfg(feature = "vfs_c1e2_test")]
            {
                let entry = binding.storage.as_mut().ok_or(Error::Stale)?;
                if entry.cancelled {
                    return Err(Error::Stale);
                }
                entry.ready = true;
            }
        }
        #[cfg(feature = "vfs_c1e2_test")]
        0x10b => {
            let entry = binding.storage.as_ref().ok_or(Error::Stale)?;
            return Ok(u64::from(entry.cancelled));
        }
        _ => return Err(Error::Unauthorized),
    }
    Ok(0)
}

pub(crate) fn withdraw(registration: Registration) {
    let mut slot = TEST.lock();
    for test in slot.iter_mut() {
        withdraw_parent(test, registration);
    }
}

fn withdraw_parent(test: &mut Qualification, registration: Registration) {
    let Some(binding) = test
        .binding
        .as_mut()
        .filter(|binding| binding.registration == registration)
    else {
        return;
    };
    let authority = &test.probe.authority;
    authority.withdraw_registration(&binding.session).unwrap();
    #[cfg(feature = "vfs-n1m-test")]
    if let Some(lease) = binding.active.take() {
        if binding.settled.is_some() || matches!(authority.snapshot().status, Status::Fenced(_)) {
            let _ = authority.transport_lost(&lease);
        } else {
            binding.retirement = Some(authority.retire(&lease).unwrap());
        #[cfg(feature = "vfs_c2j1a_native_test")]
        {
            assert!(binding.storage.is_none());
            assert_eq!(binding.committed_generation, binding.wire_generation);
            crate::serial_println!(
                "[VFS-C2J1A-NATIVE] retiring parent={} lease={} reservations=0 attachments=1",
                test.physical.id, binding.wire_generation.unwrap()
            );
        }
        }
        return;
    }
    let Some((lease, write, _)) = &binding.pending else {
        test.binding = None;
        return;
    };
    assert_eq!(
        authority
            .read_authenticated(&binding.session, lease, sector(191))
            .unwrap_err(),
        Error::Unauthorized,
    );
    authority.abandon(write).unwrap();
    let snapshot = authority.snapshot();
    assert_eq!((snapshot.outstanding, snapshot.retained_data), (0, 1));
    binding.retirement = Some(authority.retire(lease).unwrap());
    crate::serial_println!("[VFS-N1J] withdrawn credit=0 retained=1");
}

pub(crate) fn image_retired(image: RecipientIdentity) {
    let mut slot = TEST.lock();
    for binding in slot.iter_mut().filter_map(|test| test.binding.as_mut()) {
    let owner = binding.registration.owner;
    if binding.retirement.is_some()
        && owner.pid == image.pid as u64
        && owner.incarnation == image.incarnation
        && owner.address_space_generation == image.vm_generation
    {
        binding.image_retired = true;
    }
    }
}

pub(crate) fn settle_retired() {
    #[cfg(feature = "vfs_c2i1_candidate")]
    settle_usb_retired();
    let mut slot = TEST.lock();
    for test in slot.iter_mut() {
        settle_parent(test);
    }
    #[cfg(feature = "vfs_c2j1a_native_test")]
    if FIXTURE_REAPED.load(core::sync::atomic::Ordering::Acquire) == 0b111
        && slot.len() == 2
        && slot.iter().all(|test| {
            let snapshot = test.probe.authority.snapshot();
            test.binding.is_none() && snapshot.status == Status::Vacant
                && snapshot.outstanding == 0 && snapshot.retained_data == 0
                && !snapshot.flush_pending && test.transport_idle()
        })
    {
        drop(slot);
        #[cfg(debug_assertions)]
        {
            let (rows, refs) = crate::process::fd_table::FdTable::service_description_counts();
            crate::serial_println!("[VFS-C2J1A-NATIVE] shutdown global service_description_rows={rows} refs={refs}");
        }
        crate::serial_println!("[VFS-C2J1A-NATIVE] shutdown fenced_parents=2 active_leases=0");
        crate::arch::x86_64::acpi::shutdown();
    }
}

#[cfg(feature = "vfs_c2j1a_native_test")]
static FIXTURE_REAPED: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);

#[cfg(feature = "vfs_c2j1a_native_test")]
pub(crate) fn fixture_reaped(pid: usize, status: i32) {
    use sunlight_ipc::storage::{FIXTURE_CALLER_PID, FIXTURE_LINUX_PID};
    if status == 0 {
        let bit = match pid as u64 {
            3 => 0b001,
            FIXTURE_CALLER_PID => 0b010,
            FIXTURE_LINUX_PID => 0b100,
            _ => return,
        };
        FIXTURE_REAPED.fetch_or(bit, core::sync::atomic::Ordering::Release);
    }
}

fn settle_parent(test: &mut Qualification) {
    #[cfg(feature = "vfs_c2i1_candidate")]
    if test.is_usb() { return; }
    if !test
        .binding
        .as_ref()
        .is_some_and(|binding| binding.image_retired)
    {
        return;
    }
    let binding = test.binding.as_ref().unwrap();
    #[cfg(feature = "vfs-n1m-test")]
    if binding.pending.is_none() {
        test.probe.barrier(binding.retirement.as_ref().unwrap());
        #[cfg(feature = "vfs_c1e2_test")]
        {
            let snapshot = test.probe.authority.snapshot();
            assert_eq!(snapshot.status, Status::Vacant);
            assert_eq!((snapshot.outstanding, snapshot.retained_data, snapshot.flush_pending), (0, 0, false));
            assert_eq!(test.probe.device.as_mut().unwrap().outstanding(), None);
            assert_eq!(test.probe.device.as_mut().unwrap().mapping_users(), Some(0));
            crate::serial_println!(
                "[VFS-C1E2] exact service image retired lease=vacant pending=0 mapping_users=0 queue={:#x} bounce={:#x} retained_bytes={}",
                test.queue.as_u64(), test.bounce.as_u64(), (QUEUE_PAGES + 1) * 4096
            );
        }
        test.binding = None;
        #[cfg(feature = "vfs_c2j1a_native_test")]
        crate::serial_println!(
            "[VFS-C2J1A-NATIVE] retired parent={} preparations=0 leases=0 attachments=0 commands=0 mapping_users=0 retained_data=0 flush_pending=0",
            test.physical.id
        );
        return;
    }
    let (_, write, id) = binding.pending.as_ref().unwrap();
    let retirement = binding.retirement.as_ref().unwrap();
    let probe = &mut test.probe;
    assert_eq!(
        probe.authority.start_flush(retirement).unwrap_err(),
        Error::Busy
    );
    let receipt = (0..1_000_000).find_map(|_| unsafe { probe.device.as_mut().unwrap().poll_write(*id) });
    let Some(receipt) = receipt else {
        probe.fence_transport();
        panic!("N1J: write did not settle; the medium and DMA remain fenced");
    };
    assert_eq!(receipt.request, Some(*id));
    probe.confirm(receipt, WireOp::Write, 191);
    probe.authority.complete_live(write, None).unwrap();
    assert_eq!(
        probe.authority.complete_live(write, None),
        Err(Error::Stale)
    );
    assert_eq!(probe.device.as_mut().unwrap().drain(1), DrainOutcome::Complete);
    probe.barrier(retirement);
    let snapshot = probe.authority.snapshot();
    assert_eq!(snapshot.status, Status::Vacant);
    assert_eq!(
        (
            snapshot.outstanding,
            snapshot.retained_data,
            snapshot.flush_pending
        ),
        (0, 0, false)
    );
    probe.authority.remove_media(&test.media).unwrap();
    assert!(!probe.device.as_mut().unwrap().has_uncertain_io());
    let mut reset = unsafe { probe.device.as_mut().unwrap().begin_terminal_reset() };
    while reset.state == ResetState::Waiting {
        reset = unsafe { probe.device.as_mut().unwrap().poll_terminal_reset() };
    }
    let last = probe.previous.unwrap();
    assert_eq!(reset.state, ResetState::VerifiedRetained);
    assert_eq!(
        (reset.device, reset.queue_incarnation, reset.outstanding),
        (last.device, last.queue_incarnation, None)
    );
    assert_eq!(probe.device.as_mut().unwrap().mapping_users(), Some(0));
    assert_eq!((probe.data, probe.barriers), (128, 129));
    test.done = true;
    test.binding = None;
    crate::serial_println!(
        "[VFS-N1J] retained queue={:#x} queue_pages={} bounce={:#x} bounce_pages=1",
        test.queue.as_u64(),
        QUEUE_PAGES,
        test.bounce.as_u64()
    );
    #[cfg(not(feature = "vfs-n1m-test"))]
    crate::serial_println!("[VFS-N1J] PASS cycles=64 data=129 barriers=129 image_retired=1 pending=0 mapping_users=0 reset=VerifiedRetained");
    #[cfg(feature = "vfs-n1m-test")]
    crate::serial_println!("[VFS-N1M] PASS cycles=64 data=129 barriers=129 image_retired=1 pending=0 mapping_users=0 reset=VerifiedRetained");
}

#[cfg(feature = "vfs_c2i1_candidate")]
enum UsbWork {
    Data(Operation, u64, Option<Block>),
    Flush(Flush, Option<Transition>),
    Remove,
}

#[cfg(feature = "vfs_c2i1_candidate")]
fn usb_block(
    mut slots: spin::MutexGuard<'_, Vec<Qualification>>,
    parent: u64,
    op: u64,
    lba: u64,
    bytes: &mut Block,
) -> Result<u64, Error> {
    let index = slots.iter().position(|test| test.physical.id == parent).ok_or(Error::Stale)?;
    let test = &mut slots[index];
    let binding = test.binding.as_ref().ok_or(Error::Unauthorized)?;
    let lease = binding.active.as_ref().ok_or(Error::Stale)?;
    if binding.retirement.is_some() || binding.settled.is_some() || test.usb.is_none() {
        return Err(Error::Busy);
    }
    if crate::storage::DEVICES.lock().resolve_extent(test.source.id) != Some((test.physical, test.source)) {
        return Err(Error::Stale);
    }
    let authority = &test.probe.authority;
    let work = if !test.usb.as_ref().unwrap().transport().media_present() {
        UsbWork::Remove
    } else if op == 0x103 || op == 0x106 {
        let transition = if op == 0x103 {
            authority.request_flush(&binding.session, lease)?
        } else {
            authority.begin_release(lease)?
        };
        let ticket = authority.start_flush(&transition)?;
        UsbWork::Flush(ticket, (op == 0x106).then_some(transition))
    } else {
        let end = test.source.start.checked_add(test.source.blocks).ok_or(Error::OutOfRange)?;
        if !(test.source.start..end).contains(&lba) {
            return Err(Error::OutOfRange);
        }
        let range = Extent { offset: lba.checked_mul(512).ok_or(Error::OutOfRange)?, length: 512 };
        let ticket = if op == 0x101 {
            authority.read_authenticated(&binding.session, lease, range)?
        } else {
            authority.write_authenticated(&binding.session, lease, range, *bytes)?
        };
        let (absolute, payload) = authority.command(&ticket)?;
        UsbWork::Data(ticket, absolute, payload)
    };
    run_usb_work(slots, index, work, bytes)?;
    Ok(0)
}

#[cfg(feature = "vfs_c2i1_candidate")]
fn run_usb_work(
    mut slots: spin::MutexGuard<'_, Vec<Qualification>>,
    index: usize,
    work: UsbWork,
    bytes: &mut Block,
) -> Result<(), Error> {
    use sunlight_block::BlockDevice;

    // Taking the transport excludes other submitters while leaving admission,
    // cancellation and retirement accessible. Only xHCI's bounce area is DMA
    // visible. The caller's copied block stays on the synchronous kernel stack.
    let mut disk = slots[index].usb.take().ok_or(Error::Busy)?;
    drop(slots);
    let result = match &work {
        UsbWork::Data(_, lba, Some(payload)) => disk.write_block(*lba, payload),
        UsbWork::Data(_, lba, None) => disk.read_block(*lba, bytes),
        UsbWork::Flush(..) => disk.flush(),
        UsbWork::Remove => Err(sunlight_block::BlockError::Unavailable),
    };
    let mut slots = TEST.lock();
    let test = &mut slots[index];
    let authority = &test.probe.authority;
    if result.is_ok() && disk.transport().media_present() {
        test.usb = Some(disk);
        match work {
            UsbWork::Data(ticket, _, payload) => {
                authority.complete_live(&ticket, payload.is_none().then_some(*bytes))?;
                let binding = test.binding.as_ref().ok_or(Error::Stale)?;
                if binding.retirement.is_some()
                    || binding.storage.as_ref().is_some_and(|entry| entry.cancelled)
                {
                    return Err(Error::Stale);
                }
            }
            UsbWork::Flush(ticket, release) => {
                authority.complete_flush(&ticket, Outcome::Success)?;
                if let Some(release) = release {
                    let binding = test.binding.as_mut().ok_or(Error::Stale)?;
                    if binding.retirement.is_none() {
                        binding.settled = Some(release);
                        crate::serial_println!("[VFS-C2J2A] settled parent={} lease={} pending=0 mapping_users=0 retained_dma={}",
                            test.physical.id, binding.wire_generation.unwrap(), crate::usb_xhci::DMA_PAGES * 4096);
                    }
                }
            }
            UsbWork::Remove => unreachable!(),
        }
        return Ok(());
    }

    // Invalidate before attempting reset. Reset settles DMA ownership only. It
    // cannot confirm a write's media effect or a cache synchronization.
    let parent = test.physical.id;
    let dma = test.queue;
    authority.remove_media(&test.media)?;
    if let UsbWork::Data(ticket, ..) = &work {
        authority.abandon(ticket)?;
    }
    test.done = true;
    crate::storage::DEVICES.lock().remove_disk(parent);
    drop(slots);
    let reset_confirmed = (*disk).into_transport().terminal_reset();
    if reset_confirmed {
        let mut pmm = crate::PMM.lock();
        #[cfg(feature = "vfs_c2j2b_native_test")]
        let before = pmm.free_page_count();
        for page in 0..crate::usb_xhci::DMA_PAGES {
            let frame = dma + (page * 4096) as u64;
            #[cfg(feature = "vfs_c2j2b_native_test")]
            assert!(pmm.owner_of(frame).is_some());
            pmm.free_frame(frame);
            #[cfg(feature = "vfs_c2j2b_native_test")]
            assert!(pmm.owner_of(frame).is_none());
        }
        #[cfg(feature = "vfs_c2j2b_native_test")]
        let reclaimed = pmm.free_page_count() - before;
        drop(pmm);
        #[cfg(feature = "vfs_c2j2b_native_test")]
        {
            assert_eq!(reclaimed, crate::usb_xhci::DMA_PAGES);
            crate::serial_println!("[VFS-C2J2B] USB parent={} PMM reclaimed_pages={}", parent, reclaimed);
        }
        let slots = TEST.lock();
        let authority = &slots[index].probe.authority;
        match work {
            UsbWork::Data(ticket, ..) => authority.settle_lost_data(&ticket)?,
            UsbWork::Flush(ticket, _) => authority.complete_flush(&ticket, Outcome::Ambiguous { applied: false })?,
            UsbWork::Remove => {}
        }
    }
    let retained = if reset_confirmed { 0 } else { crate::usb_xhci::DMA_PAGES * 4096 };
    let snapshot = TEST.lock()[index].probe.authority.snapshot();
    crate::serial_println!(
        "[VFS-C2J2A] invalidated parent={} reset_confirmed={} retained_dma={} retained_data={} flush_pending={} status={:?} result={:?}",
        parent, reset_confirmed, retained, snapshot.retained_data, snapshot.flush_pending, snapshot.status, result
    );
    Err(Error::Fenced)
}

#[cfg(feature = "vfs_c2i1_candidate")]
fn settle_usb_retired() {
    let mut slots = TEST.lock();
    let Some((index, test)) = slots.iter_mut().enumerate().find(|(_, test)| {
        test.usb.as_ref().is_some_and(|disk| !disk.transport().media_present()
            || test.binding.as_ref().is_some_and(|binding| binding.image_retired))
    }) else {
        return;
    };
    let work = if !test.usb.as_ref().unwrap().transport().media_present() {
        UsbWork::Remove
    } else {
        let Some(retirement) = test.binding.as_ref().and_then(|binding| binding.retirement.as_ref()) else {
            return;
        };
        let Ok(ticket) = test.probe.authority.start_flush(retirement) else {
            if test.probe.authority.snapshot().status == Status::Vacant {
                test.binding = None;
            }
            return;
        };
        UsbWork::Flush(ticket, None)
    };
    if run_usb_work(slots, index, work, &mut [0; 512]).is_ok() {
        let mut slots = TEST.lock();
        let test = &mut slots[index];
        if test.probe.authority.snapshot().status == Status::Vacant {
            test.binding = None;
            crate::serial_println!("[VFS-C2J2A] retired parent={} pending=0 mapping_users=0 retained_dma={}",
                test.physical.id, crate::usb_xhci::DMA_PAGES * 4096);
        }
    }
}
