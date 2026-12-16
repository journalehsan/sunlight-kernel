use super::*;
use crate::FatError;
use sunlight_block::{BlockDevice, BlockError, BLOCK_SIZE};

const ROOT: u64 = 10;
const FAT: u64 = 8;
const INFO: [u64; 2] = [1, 7];

fn fixture(unknown: bool) -> Vec<u8> {
    let original = FatImageBuilder::new(1).build();
    let mut image = vec![0; original.len() + 8 * BLOCK_SIZE];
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
        sector[488..492].copy_from_slice(&(if unknown { u32::MAX } else { 64 }).to_le_bytes());
        sector[492..496].copy_from_slice(&(if unknown { u32::MAX } else { 3 }).to_le_bytes());
        sector[510..].copy_from_slice(&[0x55, 0xaa]);
    }
    image
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Event {
    PublicationRead,
    Write(u64),
    Flush,
}

struct Disk {
    bytes: Vec<u8>,
    durable: Vec<u8>,
    fault: Option<Event>,
    applied: usize,
    error: BlockError,
    rollback_fault: bool,
    events: Vec<Event>,
    notifications: usize,
}

impl Disk {
    fn new(unknown: bool) -> Self {
        let bytes = fixture(unknown);
        Self {
            durable: bytes.clone(),
            bytes,
            fault: None,
            applied: 0,
            error: BlockError::Io,
            rollback_fault: false,
            events: Vec::new(),
            notifications: 0,
        }
    }

    fn event(&mut self, event: Event) -> Result<(), BlockError> {
        std::println!("{event:?} fault={:?} applied_on_fault={} error={:?}", self.fault, self.applied, self.error);
        self.events.push(event);
        if self.fault == Some(event) {
            self.fault = None;
            return Err(self.error);
        }
        Ok(())
    }
}

impl BlockDevice for Disk {
    fn write_rejected(&self, error: BlockError) -> bool { self.applied == 0 && error == BlockError::Io }
    fn mutation_uncertain(&mut self) { self.notifications += 1; }
    fn read_block(&mut self, lba: u64, buf: &mut [u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        MemDisk::new(&mut self.bytes).read_block(lba, buf)?;
        // The medium completed the read, but the client failed to receive it.
        if self.fault == Some(Event::PublicationRead)
            && lba == ROOT
            && self.events.last() == Some(&Event::Write(ROOT + 1))
        {
            return self.event(Event::PublicationRead);
        }
        Ok(())
    }

    fn write_block(&mut self, lba: u64, buf: &[u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        if self.rollback_fault && lba == FAT && buf[12..16] == [0; 4] {
            self.fault = Some(Event::Write(lba));
            self.error = BlockError::Uncertain;
        }
        if self.fault == Some(Event::Write(lba)) && self.applied != 0 {
            let start = lba as usize * BLOCK_SIZE;
            self.bytes[start..start + self.applied].copy_from_slice(&buf[..self.applied]);
        }
        self.event(Event::Write(lba))?;
        if (FAT..ROOT).contains(&lba) {
            assert_unknown(&self.durable);
        }
        MemDisk::new(&mut self.bytes).write_block(lba, buf)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.event(Event::Flush)?;
        self.durable.copy_from_slice(&self.bytes);
        Ok(())
    }

    fn block_count(&self) -> u64 {
        (self.bytes.len() / BLOCK_SIZE) as u64
    }
}

fn assert_unknown(image: &[u8]) {
    for lba in INFO {
        let start = lba as usize * BLOCK_SIZE + 488;
        assert_eq!(image[start..start + 8], [0xff; 8]);
    }
}

#[test]
fn uncertain_directory_publication_retains_child() {
    for (applied, error) in [(BLOCK_SIZE, BlockError::Failed), (12, BlockError::Failed), (28, BlockError::Uncertain)] {
        let mut disk = Disk::new(false);
        let mut reference = Disk::new(false);
        Fat32::mount(&mut reference).unwrap().mkdir_path(b"/DIR").unwrap();
        let suffix = ROOT as usize * BLOCK_SIZE + applied..(ROOT as usize + 1) * BLOCK_SIZE;
        reference.bytes[suffix.clone()].copy_from_slice(&disk.bytes[suffix]);
        disk.applied = applied;
        disk.error = error;
        disk.fault = Some(Event::Write(ROOT));
        let mut fs = Fat32::mount(&mut disk).unwrap();
        assert_eq!(fs.mkdir_path(b"/DIR"), Err(FatError::Io));
        assert_eq!(fs.sync(), Err(error));
        assert!(fs.mkdir_path(b"/REUSE").is_err());
        assert!(fs.stat_path(b"/DIR").is_none());
        assert_eq!(disk.bytes, reference.bytes);
        assert_eq!(disk.bytes[ROOT as usize * BLOCK_SIZE + 26], if applied >= 27 { 3 } else { 0 });
        assert_eq!(disk.events.last(), Some(&Event::Write(ROOT)), "{:?}", disk.events);
        for fat in FAT..ROOT {
            assert_ne!(disk.bytes[fat as usize * BLOCK_SIZE + 12], 0);
        }
    }
}

#[test]
fn allocation_and_rollback_failures_stop_at_first_uncertain_copy() {
    for rollback in [false, true] {
        let mut disk = Disk::new(false);
        disk.rollback_fault = rollback;
        disk.fault = Some(Event::Write(if rollback { ROOT } else { FAT }));
        if !rollback { disk.error = BlockError::Uncertain; }
        let mut fs = Fat32::mount(&mut disk).unwrap();
        assert!(fs.mkdir_path(b"/DIR").is_err());
        assert_eq!(fs.sync(), Err(BlockError::Uncertain));
        assert!(fs.mkdir_path(b"/SECOND").is_err());
        assert_eq!(disk.events.last(), Some(&Event::Write(FAT)));
        assert_eq!(disk.events.len(), if rollback { 9 } else { 4 });
    }
}

#[test]
fn failed_publication_read_keeps_private_extension_and_fences_mount() {
    let mut disk = Disk::new(false);
    disk.fault = Some(Event::PublicationRead);
    let mut fs = Fat32::mount(&mut disk).unwrap();
    fs.create_file_path(b"/TEMP.BIN").unwrap();
    let root = ROOT as usize * BLOCK_SIZE;
    let original = fs.device().bytes[root..root + BLOCK_SIZE].to_vec();
    assert_eq!(fs.write_path(b"/TEMP.BIN", 0, &[2; BLOCK_SIZE]), Err(FatError::Io));
    assert!(fs.media_uncertain());
    assert!(fs.write_path(b"/TEMP.BIN", 0, b"x").is_err());
    assert_eq!(fs.sync(), Err(BlockError::Io));
    assert_eq!(disk.events.last(), Some(&Event::PublicationRead));
    assert_eq!(&disk.bytes[root..root + BLOCK_SIZE], original.as_slice());
    assert_eq!(&disk.bytes[root + BLOCK_SIZE..root + 2 * BLOCK_SIZE], &[2; BLOCK_SIZE]);
    for lba in FAT..ROOT {
        let start = lba as usize * BLOCK_SIZE + 12;
        assert_eq!(&disk.bytes[start..start + 4], &0x0fff_fff8u32.to_le_bytes());
    }
}

#[test]
fn uncertain_extension_truncation_and_deletion_preserve_chains() {
    for operation in 0..3 {
        let mut disk = Disk::new(false);
        {
            let mut fs = Fat32::mount(&mut disk).unwrap();
            fs.create_file_path(b"/DATA").unwrap();
            fs.write_path(b"/DATA", 0, &[1; BLOCK_SIZE]).unwrap();
            fs.sync().unwrap();
        }
        disk.events.clear();
        disk.fault = Some(Event::Write(ROOT));
        disk.applied = BLOCK_SIZE;
        disk.error = BlockError::Uncertain;
        let mut fs = Fat32::mount(&mut disk).unwrap();
        let result = match operation {
            0 => fs.write_path(b"/DATA", BLOCK_SIZE, b"x").map(|_| ()),
            1 => fs.truncate_path(b"/DATA"),
            _ => fs.unlink_path(b"/DATA"),
        };
        assert!(result.is_err());
        assert_eq!(fs.sync(), Err(BlockError::Uncertain));
        assert_eq!(disk.events.last(), Some(&Event::Write(ROOT)));
        for fat in FAT..ROOT { assert_ne!(disk.bytes[fat as usize * BLOCK_SIZE + 12], 0); }
    }
}

#[test]
fn queued_writer_observes_original_mount_failure() {
    use std::sync::{Arc, Mutex, Barrier};
    let mut disk = Disk::new(false);
    disk.applied = BLOCK_SIZE;
    disk.fault = Some(Event::Write(ROOT));
    let fs = Arc::new(Mutex::new(Fat32::mount(disk).unwrap()));
    let mut first = fs.lock().unwrap();
    let queued = fs.clone();
    let ready = Arc::new(Barrier::new(2));
    let handoff = ready.clone();
    let writer = std::thread::spawn(move || {
        handoff.wait();
        queued.lock().unwrap().mkdir_path(b"/SECOND")
    });
    ready.wait();
    assert!(first.mkdir_path(b"/DIR").is_err());
    let before = first.device().events.clone();
    drop(first);
    assert!(writer.join().unwrap().is_err());
    assert_eq!(fs.lock().unwrap().device().events, before);
}

#[test]
fn dirty_cache_failure_blocks_eviction_and_sync() {
    let mut disk = Disk::new(false);
    disk.applied = BLOCK_SIZE;
    disk.fault = Some(Event::Write(ROOT));
    let mut fs = Fat32::mount(sunlight_block::CachedBlockDevice::<_, 1>::new(disk)).unwrap();
    fs.create_file_path(b"/DATA").unwrap();
    assert!(fs.sync().is_err());
    let before = fs.device().inner().events.clone();
    assert!(fs.mkdir_path(b"/SECOND").is_err());
    assert!(fs.stat_path(b"/DATA").is_none());
    assert!(fs.sync().is_err());
    assert_eq!(fs.device().inner().events, before);
    assert_eq!(before, [Event::Write(ROOT)]);
}

#[test]
fn allocation_extension_truncate_and_delete_survive_remount() {
    for unknown in [false, true] {
        let mut disk = Disk::new(unknown);
        let path = b"/DATA.BIN";
        let mut fs = Fat32::mount(&mut disk).unwrap();
        fs.sample_capacity(u32::MAX).unwrap();
        assert_eq!(fs.capacity().unwrap().2, 64);
        fs.create_file_path(path).unwrap();
        fs.write_path(path, 0, &[0x5a; 512]).unwrap();
        fs.sync().unwrap();
        fs.write_path(path, 512, b"tail").unwrap();
        fs.sync().unwrap();
        assert_eq!(fs.capacity().unwrap().2, 62);
        assert_unknown(&disk.durable);
        assert_eq!(
            disk.events
                .iter()
                .filter(|event| matches!(event, Event::Write(lba) if INFO.contains(lba)))
                .count(),
            if unknown { 0 } else { 2 }
        );

        let mut fs = Fat32::mount(&mut disk).unwrap();
        fs.sample_capacity(u32::MAX).unwrap();
        assert_eq!(fs.capacity().unwrap().2, 62);
        let mut data = [0; 516];
        assert_eq!(fs.read_file(path, &mut data), Some(516));
        assert_eq!(data[..512], [0x5a; 512]);
        assert_eq!(&data[512..], b"tail");
        fs.truncate_path(path).unwrap();
        assert_eq!(fs.stat_path(path).unwrap().size, 0);
        assert_eq!(fs.capacity().unwrap().2, 64);
        fs.write_path(path, 0, b"again").unwrap();
        fs.unlink_path(path).unwrap();
        fs.sync().unwrap();

        let mut fs = Fat32::mount(MemDisk::new(&mut disk.durable)).unwrap();
        assert!(fs.stat_path(path).is_none());
        fs.sample_capacity(u32::MAX).unwrap();
        assert_eq!(fs.capacity().unwrap().2, 64);
    }
}

#[test]
fn fsinfo_write_and_barrier_failures_block_fat_mutation_until_retry() {
    for fault in [Event::Write(1), Event::Write(7), Event::Flush] {
        let mut disk = Disk::new(false);
        disk.fault = Some(fault);
        let before = disk.bytes.clone();
        let mut fs = Fat32::mount(&mut disk).unwrap();
        assert_eq!(fs.mkdir_path(b"/DIR"), Err(FatError::Io));
        assert_eq!(
            disk.bytes[FAT as usize * BLOCK_SIZE..],
            before[FAT as usize * BLOCK_SIZE..]
        );
        assert_eq!(disk.durable, before);
        assert!(!disk
            .events
            .iter()
            .any(|event| matches!(event, Event::Write(lba) if *lba >= FAT)));

        let mut fs = Fat32::mount(&mut disk).unwrap();
        fs.mkdir_path(b"/DIR").unwrap();
        fs.sync().unwrap();
        assert_unknown(&disk.durable);
    }
}

#[test]
fn failed_directory_publication_rolls_back_allocation_without_restoring_hints() {
    let mut disk = Disk::new(false);
    disk.fault = Some(Event::Write(ROOT));
    let before = disk.bytes.clone();
    let mut fs = Fat32::mount(&mut disk).unwrap();
    fs.sample_capacity(u32::MAX).unwrap();
    assert_eq!(fs.mkdir_path(b"/DIR"), Err(FatError::Io));
    assert_eq!(fs.capacity().unwrap().2, 64);
    assert!(fs.stat_path(b"/DIR").is_none());
    fs.sync().unwrap();
    assert_unknown(&disk.durable);
    // The unpublished child sector can retain its initialized dot entries.
    // The FAT and parent directory must still describe the original tree.
    let child = (ROOT as usize + 1) * BLOCK_SIZE;
    assert!(disk.durable[FAT as usize * BLOCK_SIZE..child] == before[FAT as usize * BLOCK_SIZE..child]);
    assert_eq!(&disk.durable[child..child + 11], b".          ");
    assert_eq!(&disk.durable[child + 32..child + 43], b"..         ");
    assert!(disk.durable[child + BLOCK_SIZE..] == before[child + BLOCK_SIZE..]);
}

#[test]
fn deallocation_as_first_mutation_invalidates_a_populated_summary() {
    for truncate in [false, true] {
        let mut disk = Disk::new(false);
        let path = b"/EXISTING.BIN";
        let mut fs = Fat32::mount(&mut disk).unwrap();
        fs.create_file_path(path).unwrap();
        fs.write_path(path, 0, b"existing").unwrap();
        fs.sync().unwrap();

        for lba in INFO {
            let start = lba as usize * BLOCK_SIZE + 488;
            disk.bytes[start..start + 4].copy_from_slice(&63u32.to_le_bytes());
        }
        disk.durable.copy_from_slice(&disk.bytes);
        let mut fs = Fat32::mount(&mut disk).unwrap();
        fs.sample_capacity(u32::MAX).unwrap();
        assert_eq!(fs.capacity().unwrap().2, 63);
        if truncate {
            fs.truncate_path(path).unwrap();
            assert_eq!(fs.stat_path(path).unwrap().size, 0);
        } else {
            fs.unlink_path(path).unwrap();
            assert!(fs.stat_path(path).is_none());
        }
        assert_eq!(fs.capacity().unwrap().2, 64);
        fs.sync().unwrap();
        assert_unknown(&disk.durable);
    }
}

#[test]
fn uncertain_mutation_notifies_provider_exactly_once_before_return() {
    let mut disk = Disk::new(false);
    disk.applied = 28;
    disk.fault = Some(Event::Write(ROOT));
    disk.error = BlockError::Uncertain;
    let mut fs = Fat32::mount(&mut disk).unwrap();
    assert_eq!(fs.mkdir_path(b"/DIR"), Err(FatError::Io));
    assert_eq!(fs.device().notifications, 1);
    let events = fs.device().events.clone();
    // The local gate already fences every later operation; no duplicate
    // provider notification and no backend event may follow.
    assert!(fs.mkdir_path(b"/SECOND").is_err());
    assert!(fs.stat_path(b"/DIR").is_none());
    assert!(fs.sync().is_err());
    assert_eq!(fs.device().notifications, 1);
    assert_eq!(fs.device().events, events);
    assert_eq!(events.last(), Some(&Event::Write(ROOT)));
}

#[test]
fn definite_pre_submission_rejection_does_not_notify_provider() {
    let mut disk = Disk::new(false);
    disk.applied = 0;
    // The first FSInfo write is rejected before any medium change.
    disk.fault = Some(Event::Write(1));
    disk.error = BlockError::Io;
    let mut fs = Fat32::mount(&mut disk).unwrap();
    assert_eq!(fs.mkdir_path(b"/DIR"), Err(FatError::Io));
    assert_eq!(fs.device().notifications, 0);
    assert_eq!(fs.device().events.last(), Some(&Event::Write(1)));
}

#[test]
fn barrier_failure_notifies_provider_once_and_blocks_replay() {
    let mut disk = Disk::new(false);
    {
        let mut fs = Fat32::mount(&mut disk).unwrap();
        fs.create_file_path(b"/DATA").unwrap();
        fs.sync().unwrap();
    }
    disk.events.clear();
    disk.fault = Some(Event::Flush);
    let mut fs = Fat32::mount(&mut disk).unwrap();
    assert!(fs.sync().is_err());
    assert_eq!(fs.device().notifications, 1);
    let events = fs.device().events.clone();
    assert!(fs.sync().is_err());
    assert_eq!(fs.device().notifications, 1);
    assert_eq!(fs.device().events, events);
    assert_eq!(events, [Event::Flush]);
}

#[test]
fn ordinary_mutation_never_notifies_provider() {
    let mut disk = Disk::new(false);
    let mut fs = Fat32::mount(&mut disk).unwrap();
    fs.mkdir_path(b"/DIR").unwrap();
    fs.create_file_path(b"/DIR/DATA").unwrap();
    fs.sync().unwrap();
    assert_eq!(fs.device().notifications, 0);
}
