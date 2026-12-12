#![no_std]

//! Block-device abstraction for SunlightOS storage.
//!
//! Sits below both `sunlight-fat` and `sunlight-fs` so filesystems and the
//! VFS share one device interface. The cache is the Rust equivalent of the
//! direct-mapped write-back scheme in Luxos `lxfs/src/blockio.c`
//! (slot = lba % N, tag = lba / N, dirty bit per slot, flush on evict),
//! with fixed-size slots instead of lazy heap buffers.

#[cfg(test)]
extern crate std;

pub mod busy_time;
pub mod contract;
pub mod partition;
pub mod quiesce;
pub mod registry;
pub mod usb_msc;
pub use partition::PartitionBlockDevice;

/// All SunlightOS block devices use 512-byte sectors.
pub const BLOCK_SIZE: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockError {
    Io,
    OutOfRange,
    Unsupported,
    Uncertain,
    Unavailable,
    Failed,
}

pub trait BlockDevice {
    fn is_read_only(&self) -> bool { false }
    fn available(&self) -> bool { true }
    fn read_block(&mut self, lba: u64, buf: &mut [u8; BLOCK_SIZE]) -> Result<(), BlockError>;
    fn write_block(&mut self, lba: u64, buf: &[u8; BLOCK_SIZE]) -> Result<(), BlockError>;
    /// True only when this provider established that the failed call issued no
    /// mutation (including cache writeback). Status alone is not that proof.
    fn write_rejected(&self, _error: BlockError) -> bool { false }
    /// A standalone sync may retry a barrier only if no sector write failed.
    fn barrier_only_failure(&self) -> bool { false }
    /// Called by the filesystem I/O gate after the first ambiguous mutation
    /// failure is latched and before the failing call returns. Providers use
    /// it to close device-level admission (for example, quarantine a USB
    /// attachment) so no other caller can submit a mutation through the
    /// uncertain medium. Definite pre-submission rejections do not call it.
    fn mutation_uncertain(&mut self) {}
    /// Query qualified geometry. Unmigrated wrappers refuse admission.
    fn geometry(&self) -> Result<contract::Geometry, BlockError> {
        Err(BlockError::Unsupported)
    }
    /// Issue the backend barrier; success is bounded by its documented scope.
    /// RAM devices provide visibility only, never persistent storage.
    ///
    /// Persistent implementations must return `Unsupported` rather than reporting
    /// success when they cannot provide a persistence barrier.
    fn flush(&mut self) -> Result<(), BlockError>;
    fn block_count(&self) -> u64;
}

impl<D: BlockDevice + ?Sized> BlockDevice for &mut D {
    fn barrier_only_failure(&self) -> bool { (**self).barrier_only_failure() }
    fn write_rejected(&self, error: BlockError) -> bool { (**self).write_rejected(error) }
    fn mutation_uncertain(&mut self) { (**self).mutation_uncertain() }
    fn is_read_only(&self) -> bool { (**self).is_read_only() }
    fn available(&self) -> bool { (**self).available() }
    fn read_block(&mut self, lba: u64, buf: &mut [u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        (**self).read_block(lba, buf)
    }

    fn write_block(&mut self, lba: u64, buf: &[u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        (**self).write_block(lba, buf)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        (**self).flush()
    }

    fn geometry(&self) -> Result<contract::Geometry, BlockError> {
        (**self).geometry()
    }

    fn block_count(&self) -> u64 {
        (**self).block_count()
    }
}

/// Placeholder device for VFS instances that only carry RAM-backed mounts.
pub struct NullDevice;

impl BlockDevice for NullDevice {
    fn read_block(&mut self, _lba: u64, _buf: &mut [u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        Err(BlockError::Unsupported)
    }

    fn write_block(&mut self, _lba: u64, _buf: &[u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        Err(BlockError::Unsupported)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        Err(BlockError::Unsupported)
    }

    fn block_count(&self) -> u64 {
        0
    }
}

struct CacheSlot {
    tag: u64,
    valid: bool,
    dirty: bool,
    data: [u8; BLOCK_SIZE],
}

impl CacheSlot {
    const EMPTY: Self = Self {
        tag: 0,
        valid: false,
        dirty: false,
        data: [0; BLOCK_SIZE],
    };
}

/// Direct-mapped write-back block cache. `N` slots of one block each;
/// `lba` maps to slot `lba % N` with tag `lba / N`.
pub struct CachedBlockDevice<D: BlockDevice, const N: usize> {
    inner: D,
    slots: [CacheSlot; N],
}

impl<D: BlockDevice, const N: usize> CachedBlockDevice<D, N> {
    pub const fn new(inner: D) -> Self {
        Self {
            inner,
            slots: [const { CacheSlot::EMPTY }; N],
        }
    }

    fn slot_lba(tag: u64, index: usize) -> u64 {
        tag * N as u64 + index as u64
    }

    /// Write one dirty slot back to the underlying device.
    fn flush_slot(&mut self, index: usize) -> Result<(), BlockError> {
        if !self.slots[index].valid || !self.slots[index].dirty {
            return Ok(());
        }
        let lba = Self::slot_lba(self.slots[index].tag, index);
        self.inner.write_block(lba, &self.slots[index].data)?;
        self.slots[index].dirty = false;
        Ok(())
    }

    /// Write all dirty slots back to the underlying device.
    pub fn flush(&mut self) -> Result<(), BlockError> {
        for index in 0..N {
            self.flush_slot(index)?;
        }
        self.inner.flush()
    }

    pub fn inner(&self) -> &D {
        &self.inner
    }

    /// Flush and return the underlying device.
    pub fn into_inner(mut self) -> Result<D, BlockError> {
        self.flush()?;
        Ok(self.inner)
    }
}

impl<D: BlockDevice, const N: usize> BlockDevice for CachedBlockDevice<D, N> {
    fn barrier_only_failure(&self) -> bool {
        self.slots.iter().all(|slot| !slot.dirty) && self.inner.barrier_only_failure()
    }
    fn mutation_uncertain(&mut self) { self.inner.mutation_uncertain() }
    fn read_block(&mut self, lba: u64, buf: &mut [u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        if lba >= self.inner.block_count() {
            return Err(BlockError::OutOfRange);
        }
        let tag = lba / N as u64;
        let index = (lba % N as u64) as usize;

        if self.slots[index].valid && self.slots[index].tag == tag {
            buf.copy_from_slice(&self.slots[index].data);
            return Ok(());
        }

        // Evicting a different block: write it back first.
        self.flush_slot(index)?;

        self.inner.read_block(lba, &mut self.slots[index].data)?;
        self.slots[index].tag = tag;
        self.slots[index].valid = true;
        self.slots[index].dirty = false;
        buf.copy_from_slice(&self.slots[index].data);
        Ok(())
    }

    fn write_block(&mut self, lba: u64, buf: &[u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        if lba >= self.inner.block_count() {
            return Err(BlockError::OutOfRange);
        }
        let tag = lba / N as u64;
        let index = (lba % N as u64) as usize;

        if !(self.slots[index].valid && self.slots[index].tag == tag) {
            self.flush_slot(index)?;
        }

        self.slots[index].data.copy_from_slice(buf);
        self.slots[index].tag = tag;
        self.slots[index].valid = true;
        self.slots[index].dirty = true;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        CachedBlockDevice::flush(self)
    }

    fn block_count(&self) -> u64 {
        self.inner.block_count()
    }
}

/// RAM-backed block device over a borrowed byte slice. Used by filesystem
/// unit tests; also usable for initrd-style images.
pub struct MemDisk<'a> {
    data: &'a mut [u8],
    incarnation: Option<u64>,
}

impl<'a> MemDisk<'a> {
    pub fn new(data: &'a mut [u8]) -> Self {
        Self {
            data,
            incarnation: contract::new_incarnation(),
        }
    }

    fn range(&self, lba: u64) -> Result<core::ops::Range<usize>, BlockError> {
        let start = usize::try_from(lba)
            .map_err(|_| BlockError::OutOfRange)?
            .checked_mul(BLOCK_SIZE)
            .ok_or(BlockError::OutOfRange)?;
        let end = start
            .checked_add(BLOCK_SIZE)
            .ok_or(BlockError::OutOfRange)?;
        if end > self.data.len() {
            return Err(BlockError::OutOfRange);
        }
        Ok(start..end)
    }
}

impl BlockDevice for MemDisk<'_> {
    fn write_rejected(&self, error: BlockError) -> bool { error == BlockError::OutOfRange }
    fn geometry(&self) -> Result<contract::Geometry, BlockError> {
        use contract::*;
        Ok(Geometry {
            identity: DeviceIdentity {
                backend: Backend::MemDisk,
                incarnation: self.incarnation.ok_or(BlockError::Unavailable)?,
            },
            persistent_identity: Knowledge::Unsupported,
            logical_block: 512,
            physical_block: Knowledge::Unknown,
            blocks: self.block_count(),
            max_blocks: 1,
            max_transfer: 512,
            io_alignment: 512,
            buffer_alignment: 1,
            read_only: Knowledge::Known(false),
            flush: Knowledge::Unsupported,
            fua: Knowledge::Unsupported,
            write_cache: Knowledge::Known(false),
            fencing: FenceCapability::NotApplicable,
        })
    }

    fn read_block(&mut self, lba: u64, buf: &mut [u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        let range = self.range(lba)?;
        buf.copy_from_slice(&self.data[range]);
        Ok(())
    }

    fn write_block(&mut self, lba: u64, buf: &[u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        let range = self.range(lba)?;
        self.data[range].copy_from_slice(buf);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        // Visibility in volatile RAM only. Persistence is not applicable.
        Ok(())
    }

    fn block_count(&self) -> u64 {
        (self.data.len() / BLOCK_SIZE) as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;

    fn pattern_block(seed: u8) -> [u8; BLOCK_SIZE] {
        let mut block = [0u8; BLOCK_SIZE];
        for (i, b) in block.iter_mut().enumerate() {
            *b = seed.wrapping_add(i as u8);
        }
        block
    }

    #[test]
    fn memdisk_round_trips_and_bounds_checks() {
        let mut backing = vec![0u8; BLOCK_SIZE * 4];
        let mut disk = MemDisk::new(&mut backing);

        let block = pattern_block(7);
        disk.write_block(2, &block).unwrap();

        let mut readback = [0u8; BLOCK_SIZE];
        disk.read_block(2, &mut readback).unwrap();
        assert_eq!(readback, block);
        assert_eq!(disk.block_count(), 4);
        assert_eq!(
            disk.read_block(4, &mut readback),
            Err(BlockError::OutOfRange)
        );
    }

    #[test]
    fn cache_serves_repeat_reads_and_writes_back_on_flush() {
        let mut backing = vec![0u8; BLOCK_SIZE * 8];
        let block = pattern_block(3);

        {
            let mut cached: CachedBlockDevice<_, 4> =
                CachedBlockDevice::new(MemDisk::new(&mut backing));
            cached.write_block(1, &block).unwrap();

            // Still dirty: readable through the cache...
            let mut readback = [0u8; BLOCK_SIZE];
            cached.read_block(1, &mut readback).unwrap();
            assert_eq!(readback, block);

            cached.flush().unwrap();
        }

        // ...and after flush the backing store has it.
        assert_eq!(&backing[BLOCK_SIZE..2 * BLOCK_SIZE], &block[..]);
    }

    #[test]
    fn cache_flushes_dirty_slot_on_collision_evict() {
        let mut backing = vec![0u8; BLOCK_SIZE * 8];
        let block = pattern_block(9);

        let mut cached: CachedBlockDevice<_, 4> =
            CachedBlockDevice::new(MemDisk::new(&mut backing));

        // LBA 1 and LBA 5 collide in a 4-slot cache (both map to slot 1).
        cached.write_block(1, &block).unwrap();
        let mut readback = [0u8; BLOCK_SIZE];
        cached.read_block(5, &mut readback).unwrap();

        // The dirty write to LBA 1 must have been evicted to the backing store.
        let mut direct = CachedBlockDevice::<_, 4>::new(MemDisk::new(&mut backing));
        direct.read_block(1, &mut readback).unwrap();
        assert_eq!(readback, block);
    }

    #[test]
    fn memdisk_geometry_is_volatile_and_incarnations_differ() {
        use contract::*;
        let mut a = [0; 512];
        let mut b = [0; 512];
        let a = MemDisk::new(&mut a);
        let b = MemDisk::new(&mut b);
        let g = a.geometry().unwrap();
        g.validate().unwrap();
        assert_ne!(g.identity, b.geometry().unwrap().identity);
        assert_eq!(g.flush, Knowledge::Unsupported);
        assert_eq!(g.fencing, FenceCapability::NotApplicable);
        assert_eq!(g.physical_block, Knowledge::Unknown);
    }

    #[test]
    fn null_device_rejects_everything() {
        let mut dev = NullDevice;
        let mut buf = [0u8; BLOCK_SIZE];
        assert_eq!(dev.read_block(0, &mut buf), Err(BlockError::Unsupported));
        assert_eq!(dev.block_count(), 0);
    }
}
