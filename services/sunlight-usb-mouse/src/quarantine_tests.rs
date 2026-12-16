//! Deterministic integration of production FAT containment, VFS attachment
//! ownership, and provider admission. This is hosted evidence; it is not
//! native hardware qualification.

use core::cell::{Cell, RefCell};
use std::rc::Rc;
use std::vec::Vec;

use sunlight_block::{BlockDevice, BlockError, BLOCK_SIZE};
use sunlight_fat::testimg::FatImageBuilder;
use sunlight_fat::Fat32;
use sunlight_fs::{FatFs, FsError, RamFs, Vfs};
use sunlight_ipc::usb_storage::{
    ACQUIRE_EXCLUSIVE, FLUSH, READ, RELEASE_EXCLUSIVE, REQUEST_FLUSH, REQUEST_VFS_READ,
    REQUEST_WRITE, REVOKE_GRANT, WRITE,
};
use crate::lease::{admit, Attachment};

const ROOT: u64 = 10;
const FAT: u64 = 8;
const INFO: [u64; 2] = [1, 7];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Write(u64),
    Flush,
}

#[derive(Clone, Copy)]
struct Fault {
    /// 1-based mutation operation ordinal (writes and flushes share the count).
    ordinal: usize,
    /// Bytes applied before the failure is reported.
    applied: usize,
    error: BlockError,
}

fn fixture() -> Vec<u8> {
    let mut builder = FatImageBuilder::new(1);
    builder.add_file(builder.root(), "HELLO.TXT", b"fixture\n");
    let original = builder.build();
    let mut image = std::vec![0; original.len() + 8 * BLOCK_SIZE];
    image[..BLOCK_SIZE].copy_from_slice(&original[..BLOCK_SIZE]);
    image[FAT as usize * BLOCK_SIZE..9 * BLOCK_SIZE]
        .copy_from_slice(&original[BLOCK_SIZE..2 * BLOCK_SIZE]);
    image[9 * BLOCK_SIZE..ROOT as usize * BLOCK_SIZE]
        .copy_from_slice(&original[BLOCK_SIZE..2 * BLOCK_SIZE]);
    image[ROOT as usize * BLOCK_SIZE..].copy_from_slice(&original[2 * BLOCK_SIZE..]);
    let total = (image.len() / BLOCK_SIZE) as u32;
    image[32..36].copy_from_slice(&total.to_le_bytes());
    image[14..16].copy_from_slice(&8u16.to_le_bytes());
    image[16] = 2;
    image[48..50].copy_from_slice(&1u16.to_le_bytes());
    image[50..52].copy_from_slice(&6u16.to_le_bytes());
    image.copy_within(..BLOCK_SIZE, 6 * BLOCK_SIZE);
    for lba in INFO {
        let start = lba as usize * BLOCK_SIZE;
        let sector = &mut image[start..start + BLOCK_SIZE];
        sector[..4].copy_from_slice(b"RRaA");
        sector[484..488].copy_from_slice(b"rrAa");
        sector[488..492].copy_from_slice(&64u32.to_le_bytes());
        sector[492..496].copy_from_slice(&3u32.to_le_bytes());
        sector[510..].copy_from_slice(&[0x55, 0xaa]);
    }
    image
}

#[derive(Clone)]
struct Backend {
    bytes: Rc<RefCell<Vec<u8>>>,
    events: Rc<RefCell<Vec<Event>>>,
    ops: Rc<Cell<usize>>,
    fault: Rc<RefCell<Option<Fault>>>,
    rejected: Rc<Cell<bool>>,
    quarantined: Rc<Cell<bool>>,
    notifications: Rc<Cell<usize>>,
    quarantine_delivered: Rc<Cell<bool>>,
    quarantine_acknowledged: Rc<Cell<bool>>,
}

impl Backend {
    fn new() -> Self {
        Self {
            bytes: Rc::new(RefCell::new(fixture())),
            events: Rc::new(RefCell::new(Vec::new())),
            ops: Rc::new(Cell::new(0)),
            fault: Rc::new(RefCell::new(None)),
            rejected: Rc::new(Cell::new(false)),
            quarantined: Rc::new(Cell::new(false)),
            notifications: Rc::new(Cell::new(0)),
            quarantine_delivered: Rc::new(Cell::new(true)),
            quarantine_acknowledged: Rc::new(Cell::new(true)),
        }
    }

    fn reset(&self) {
        self.events.borrow_mut().clear();
        self.ops.set(0);
        self.fault.replace(None);
        self.rejected.set(false);
    }

    fn arm(&self, ordinal: usize, applied: usize, error: BlockError) {
        self.fault.replace(Some(Fault {
            ordinal,
            applied,
            error,
        }));
    }

    fn events(&self) -> Vec<Event> {
        self.events.borrow().clone()
    }

    fn image(&self) -> Vec<u8> {
        self.bytes.borrow().clone()
    }

    fn next_op(&self, event: Event) -> (Option<BlockError>, usize) {
        self.events.borrow_mut().push(event);
        let ordinal = self.ops.get() + 1;
        self.ops.set(ordinal);
        let fault = self.fault.borrow_mut().take_if(|fault| fault.ordinal == ordinal);
        match fault {
            Some(fault) => {
                self.rejected.set(fault.applied == 0);
                (Some(fault.error), fault.applied)
            }
            None => (None, BLOCK_SIZE),
        }
    }
}

impl BlockDevice for Backend {
    fn write_rejected(&self, error: BlockError) -> bool {
        self.rejected.get() && error == BlockError::Io
    }

    fn mutation_uncertain(&mut self) {
        self.notifications.set(self.notifications.get() + 1);
        if self.quarantine_delivered.get() {
            self.quarantined.set(true);
        }
        // Model the native caller's timeout handling. A missing reply does
        // not update the provider latch or change local FAT containment.
        if !self.quarantine_acknowledged.get() {
            std::println!("quarantine IPC timed out (delivered={})",
                self.quarantine_delivered.get());
        }
    }

    fn read_block(&mut self, lba: u64, buf: &mut [u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        let offset = usize::try_from(lba)
            .ok()
            .and_then(|n| n.checked_mul(BLOCK_SIZE))
            .ok_or(BlockError::OutOfRange)?;
        buf.copy_from_slice(
            self.bytes
                .borrow()
                .get(offset..offset + BLOCK_SIZE)
                .ok_or(BlockError::OutOfRange)?,
        );
        Ok(())
    }

    fn write_block(&mut self, lba: u64, buf: &[u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        let offset = usize::try_from(lba)
            .ok()
            .and_then(|n| n.checked_mul(BLOCK_SIZE))
            .ok_or(BlockError::OutOfRange)?;
        let (error, applied) = self.next_op(Event::Write(lba));
        self.bytes
            .borrow_mut()
            .get_mut(offset..offset + applied)
            .ok_or(BlockError::OutOfRange)?
            .copy_from_slice(&buf[..applied]);
        match error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        match self.next_op(Event::Flush).0 {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }

    fn block_count(&self) -> u64 {
        (self.bytes.borrow().len() / BLOCK_SIZE) as u64
    }
}

fn attach() -> (Vfs<Backend>, Backend, u64) {
    let backend = Backend::new();
    let mut vfs = Vfs::new();
    vfs.mount_ramfs("/", RamFs::new(&[])).unwrap();
    vfs.mkdir("/mnt", 0, 0, 0o755).unwrap();
    let id = vfs
        .publish_retained_device("/mnt", 42, false, || {
            FatFs::new_attachment(Fat32::mount(backend.clone()).unwrap())
        })
        .unwrap();
    backend.reset();
    (vfs, backend, id)
}

fn attachment(own: bool, exclusive: bool, filesystem: bool, outstanding: bool) -> Attachment {
    Attachment {
        own,
        exclusive,
        filesystem,
        outstanding,
    }
}

fn admit_one(op: u64, quarantined: bool, slot: Attachment) -> Result<(), u64> {
    admit(op, false, false, quarantined, core::iter::once(slot))
}

/// Reproduces the original unsafe directory-entry mutation: allocate a
/// cluster, submit the parent directory write, modify the medium, then return
/// an indeterminate outcome.
#[test]
fn uncertain_directory_entry_latches_quarantine_without_compensation() {
    let (mut vfs, backend, id) = attach();
    let handle = vfs.open("/mnt/HELLO.TXT").unwrap();
    // FSInfo, FAT mirrors, initialized child sector, then the parent entry.
    // HELLO.TXT occupies the first 32-byte slot; apply through the new entry.
    backend.arm(8, 60, BlockError::Uncertain);
    assert_eq!(vfs.mkdir("/mnt/NEW", 0, 0, 0o755), Err(FsError::Io));
    assert!(backend.quarantined.get());
    assert_eq!(backend.notifications.get(), 1);
    assert_eq!(vfs.quarantined_attachment(), Some(id));
    assert!(vfs.fat_quarantine_active());
    // No compensating cluster release or replay after the failure.
    let events = backend.events();
    assert_eq!(
        events,
        [
            Event::Write(1),
            Event::Write(7),
            Event::Flush,
            Event::Write(FAT),
            Event::Write(9),
            Event::Write(12),
            Event::Write(12),
            Event::Write(ROOT),
        ]
    );
    // Both FAT copies retain the uncertain allocation, and the parent entry
    // carries the cluster pointer that was applied before the failure.
    let image = backend.image();
    for fat in FAT..ROOT {
        let entry = u32::from_le_bytes(
            image[fat as usize * BLOCK_SIZE + 16..fat as usize * BLOCK_SIZE + 20]
                .try_into()
                .unwrap(),
        ) & 0x0FFF_FFFF;
        assert!(entry >= 0x0FFF_FFF8, "FAT copy at LBA {fat} lost the allocation: {entry:#x}");
    }
    // HELLO.TXT occupies the first root slot; the new entry follows it.
    assert_eq!(image[ROOT as usize * BLOCK_SIZE + 32 + 26], 4);
    // Reads, writes and flushes follow containment and never reach the backend.
    assert_eq!(vfs.read(handle, 0, &mut [0; 8]), Err(FsError::BadHandle));
    assert_eq!(vfs.create_file_exclusive("/mnt/NEW.TXT", 0, 0, 0o644), Err(FsError::Io));
    assert_eq!(backend.events(), events);
    // Safe description closure still succeeds.
    vfs.close(handle).unwrap();
    assert_eq!(backend.notifications.get(), 1);
}

#[test]
fn competing_raw_writer_and_flush_are_rejected_while_quarantined() {
    let (mut vfs, backend, id) = attach();
    let handle = vfs.open("/mnt/HELLO.TXT").unwrap();
    backend.arm(8, BLOCK_SIZE, BlockError::Failed);
    assert_eq!(vfs.mkdir("/mnt/NEW", 0, 0, 0o755), Err(FsError::Io));
    vfs.close(handle).unwrap();
    let quarantined = backend.quarantined.get();
    assert!(quarantined);
    let independent = attachment(false, false, false, false);
    assert_eq!(admit_one(WRITE, quarantined, independent), Err(sunlight_ipc::usb_storage::DENIED));
    assert_eq!(admit_one(FLUSH, quarantined, independent), Err(sunlight_ipc::usb_storage::DENIED));
    assert_eq!(
        admit_one(REQUEST_WRITE, quarantined, independent),
        Err(sunlight_ipc::usb_storage::DENIED)
    );
    assert_eq!(
        admit_one(REQUEST_FLUSH, quarantined, independent),
        Err(sunlight_ipc::usb_storage::DENIED)
    );
    assert_eq!(
        admit_one(REQUEST_VFS_READ, quarantined, independent),
        Err(sunlight_ipc::usb_storage::DENIED)
    );
    assert_eq!(
        admit_one(ACQUIRE_EXCLUSIVE, quarantined, independent),
        Err(sunlight_ipc::usb_storage::DENIED)
    );
    // Reads and legitimate withdrawal remain available.
    assert_eq!(admit_one(READ, quarantined, independent), Ok(()));
    assert_eq!(admit_one(RELEASE_EXCLUSIVE, quarantined, independent), Ok(()));
    assert_eq!(admit_one(REVOKE_GRANT, quarantined, independent), Ok(()));
    // Lease withdrawal cannot silently restore writable admission.
    assert_eq!(vfs.prepare_device_withdrawal(id).err(), Some(FsError::Io));
    assert_eq!(admit_one(REQUEST_WRITE, backend.quarantined.get(), independent),
        Err(sunlight_ipc::usb_storage::DENIED));
}

#[test]
fn quarantine_timeout_admission_after_provider_slot_retirement() {
    use sunlight_ipc::usb_storage::DENIED;

    for delivered in [true, false] {
        let mut fence = crate::lease::Fence::default();
        fence.reserve(1, 2).unwrap();
        let (mut vfs, backend, id) = attach();
        let handle = vfs.open("/mnt/HELLO.TXT").unwrap();
        backend.quarantine_delivered.set(delivered);
        backend.quarantine_acknowledged.set(false);
        backend.arm(8, 60, BlockError::Uncertain);

        assert_eq!(vfs.mkdir("/mnt/NEW", 0, 0, 0o755), Err(FsError::Io));
        assert_eq!(backend.notifications.get(), 1);
        assert_eq!(vfs.quarantined_attachment(), Some(id));
        let events = backend.events();
        assert_eq!(events.last(), Some(&Event::Write(ROOT)));
        assert_eq!(events.len(), 8);
        assert_eq!(vfs.read(handle, 0, &mut [0; 8]), Err(FsError::BadHandle));
        assert_eq!(vfs.create_file_exclusive("/mnt/NEW.TXT", 0, 0, 0o644), Err(FsError::Io));
        vfs.close(handle).unwrap();
        assert_eq!(vfs.prepare_device_withdrawal(id).err(), Some(FsError::Io));
        assert_eq!(backend.events(), events);

        let mounted = attachment(false, true, true, false);
        let quarantined = backend.quarantined.get();
        assert!(admit_one(REVOKE_GRANT, quarantined, mounted).is_ok());
        // Model storage_ipc's successful retirement of the VFS slot.
        let expected = if delivered { Err(DENIED) } else { Ok(()) };
        for operation in [REQUEST_WRITE, REQUEST_FLUSH, ACQUIRE_EXCLUSIVE] {
            let admission = admit(operation, false, false, quarantined, core::iter::empty());
            assert_eq!(admission, expected);
        }
        let competing_writer = attachment(true, true, false, false);
        for operation in [WRITE, FLUSH] {
            assert_eq!(admit_one(operation, quarantined, competing_writer), expected);
        }
        std::println!("post-retirement mutation admission (delivered={delivered}): {expected:?}");
        assert!(fence.retire(1, 2));
        let mut dispatches = 0;
        for caller in [None, Some((1, 2)), Some((3, 2)), Some((4, 5))] {
            for operation in [REQUEST_WRITE, REQUEST_FLUSH, ACQUIRE_EXCLUSIVE, WRITE, FLUSH] {
                let result = fence.admit(operation, caller, false, false, quarantined,
                    caller.map(|_| competing_writer).into_iter())
                    .inspect(|_| dispatches += 1);
                std::println!("delivered={delivered} caller={caller:?} op={operation} admission={result:?}");
                assert_eq!(result, Err(DENIED));
            }
        }
        assert_eq!(dispatches, 0);
        assert_eq!(fence.reserve(3, 4), Err(DENIED));
    }
}

#[test]
fn shutdown_unclean_retirement_keeps_fence_across_lost_messages() {
    use sunlight_ipc::usb_storage::DENIED;

    let (mut vfs, backend, id) = attach();
    let mut fence = crate::lease::Fence::default();
    let key = (11, 7);
    let owner = (3, 50, 25);
    fence.reserve(key.0, key.1).unwrap();
    let handle = vfs.open("/mnt/HELLO.TXT").unwrap();
    backend.arm(8, 60, BlockError::Uncertain);
    assert_eq!(vfs.mkdir("/mnt/NEW", 0, 0, 0o755), Err(FsError::Io));
    let events = backend.events();
    assert_eq!(vfs.prepare_shutdown_with_unclean_withdrawal(id).err(), Some(FsError::Busy));
    vfs.close(handle).unwrap();
    let work = vfs.prepare_shutdown_with_unclean_withdrawal(id).unwrap();
    assert!(work.is_unclean());
    assert_eq!(vfs.finish_device_withdrawal(&work), Err(FsError::Busy));

    // No provider commit happened. A status query cannot make one.
    assert!(!fence.unclean_receipt(key, owner, owner));
    assert_eq!(fence.check(REQUEST_WRITE, None), Err(DENIED));
    vfs.retry_device_withdrawal(work).unwrap();
    assert_eq!(vfs.next_shutdown_attachment(), Some(id));
    let work = vfs.prepare_shutdown_with_unclean_withdrawal(id).unwrap();

    // Commit, lose the reply, then query the exact original identity.
    assert_eq!(fence.retire_unclean((key.0, key.1 + 1)), Err(DENIED));
    fence.retire_unclean(key).unwrap();
    assert!(fence.unclean_receipt(key, owner, owner));
    assert_eq!(fence.retire_unclean(key), Err(DENIED));
    assert!(fence.unclean_receipt(key, owner, owner));
    assert!(!fence.unclean_receipt(key, owner, (3, 51, 25)));
    assert!(!fence.unclean_receipt((key.0 + 1, key.1), owner, owner));
    vfs.finish_unclean_device_withdrawal(&work).unwrap();
    assert_eq!(vfs.finish_unclean_device_withdrawal(&work), Err(FsError::NotFound));
    drop(work);
    assert_eq!(vfs.next_shutdown_attachment(), None);
    assert_eq!(backend.events(), events);

    // Check admission with no live slot and without the separate quarantine latch.
    for op in [WRITE, FLUSH, REQUEST_WRITE, REQUEST_FLUSH, REQUEST_VFS_READ, ACQUIRE_EXCLUSIVE] {
        assert_eq!(fence.admit(op, Some((12, 8)), false, false, false, core::iter::empty()), Err(DENIED));
    }
    assert_eq!(fence.withdraw(key, owner, Some(owner), true, false), Err(DENIED));
    assert_eq!(fence.withdraw_writable(key, owner, Some(owner), true, false), Err(DENIED));
    assert_eq!(fence.clear_writable(key, owner, Some(owner), true, false), Err(DENIED));
    assert_eq!(fence.reserve(12, 8), Err(DENIED));
}

#[test]
fn stale_authority_cannot_transfer_to_replacement_attachment() {
    let (mut vfs, backend, id) = attach();
    let handle = vfs.open("/mnt/HELLO.TXT").unwrap();
    backend.arm(8, 60, BlockError::Uncertain);
    assert_eq!(vfs.mkdir("/mnt/NEW", 0, 0, 0o755), Err(FsError::Io));
    vfs.close(handle).unwrap();
    // A replacement attachment, even from a different source, is refused by
    // the live namespace quarantine.
    for (target, source) in [("/mnt", 44), ("/other", 45)] {
        assert_eq!(
            vfs.publish_retained_device(target, source, false, || {
                FatFs::new_attachment(Fat32::mount(backend.clone()).unwrap())
            }),
            Err(FsError::Io)
        );
    }
    assert_eq!(vfs.quarantined_attachment(), Some(id));
    assert_eq!(vfs.next_shutdown_attachment(), Some(id));
}

#[test]
fn failure_before_media_modification_rolls_back_without_quarantine() {
    let (mut vfs, backend, _id) = attach();
    // The first FAT mirror write is rejected before any media change.
    backend.arm(1, 0, BlockError::Io);
    assert_eq!(vfs.mkdir("/mnt/NEW", 0, 0, 0o755), Err(FsError::Io));
    assert!(!backend.quarantined.get());
    assert_eq!(backend.notifications.get(), 0);
    assert_eq!(vfs.quarantined_attachment(), None);
    // The provider was not notified because no medium mutation was submitted,
    // but the retained VFS adapter stays poisoned and produces no backend
    // event for later mutations.
    let events = backend.events();
    assert_eq!(vfs.mkdir("/mnt/NEW", 0, 0, 0o755), Err(FsError::Io));
    assert_eq!(backend.events(), events);
    assert!(vfs.quarantined_attachment().is_none());
}

#[test]
fn duplicate_failure_notification_and_queued_writers_stay_fenced() {
    let (mut vfs, backend, _id) = attach();
    let handle = vfs.open("/mnt/HELLO.TXT").unwrap();
    backend.arm(4, 28, BlockError::Uncertain);
    assert_eq!(vfs.mkdir("/mnt/NEW", 0, 0, 0o755), Err(FsError::Io));
    let events = backend.events();
    assert_eq!(backend.notifications.get(), 1);
    // A queued writer observes the same contained mount and produces no
    // backend event.
    assert_eq!(vfs.mkdir("/mnt/SECOND", 0, 0, 0o755), Err(FsError::Io));
    assert_eq!(backend.notifications.get(), 1);
    assert_eq!(backend.events(), events);
    vfs.close(handle).unwrap();
}

#[test]
fn successful_ordinary_mutation_does_not_quarantine() {
    let (mut vfs, backend, _id) = attach();
    vfs.mkdir("/mnt/NEW", 0, 0, 0o755).unwrap();
    let handle = vfs.create_file_exclusive("/mnt/NEW/DATA.TXT", 0, 0, 0o644).unwrap();
    assert_eq!(vfs.write(handle, 0, b"ordinary").unwrap(), 8);
    vfs.close(handle).unwrap();
    assert!(!backend.quarantined.get());
    assert_eq!(backend.notifications.get(), 0);
    assert_eq!(vfs.quarantined_attachment(), None);
}
