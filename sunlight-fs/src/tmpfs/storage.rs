use crate::{mode, FsError};
use alloc::sync::Arc;
use core::mem::{size_of, MaybeUninit};
use core::sync::atomic::{AtomicUsize, Ordering};
use sunlight_mm::{allocate_frame, free_frame, phys_to_virt, PhysFrame, PAGE_SIZE};

pub const TMPFS_DEFAULT_MAX_BYTES: usize = 64 * 1024 * 1024;
pub const TMPFS_DEFAULT_MAX_INODES: usize = 4096;
pub const TMPFS_PATH_MAX: usize = 4096;

const SEGMENT_ENTRIES: usize =
    (PAGE_SIZE - size_of::<Option<PhysFrame>>()) / size_of::<PhysFrame>();

#[repr(C)]
struct PageSegment {
    previous: Option<PhysFrame>,
    entries: [MaybeUninit<PhysFrame>; SEGMENT_ENTRIES],
}

const _: () = assert!(size_of::<PageSegment>() <= PAGE_SIZE);

/// A stack of mapped segments. Only the prefix described by `len` is
/// initialized; every segment except the tail is full. The links live in the
/// pages themselves, so the directory needs no heap allocation.
#[derive(Default)]
pub(super) struct PageIndex {
    tail: Option<PhysFrame>,
    len: usize,
}

impl PageIndex {
    fn segment(frame: &PhysFrame) -> *mut PageSegment {
        phys_to_virt(frame).cast()
    }

    fn data_ptr(&self, index: usize) -> *mut u8 {
        assert!(index < self.len);
        let mut frame = self.tail.as_ref().unwrap();
        for _ in index / SEGMENT_ENTRIES..(self.len - 1) / SEGMENT_ENTRIES {
            frame = unsafe { (*Self::segment(frame)).previous.as_ref().unwrap() };
        }
        unsafe {
            phys_to_virt((*Self::segment(frame)).entries[index % SEGMENT_ENTRIES].assume_init_ref())
        }
    }

    fn append_zeroed(&mut self, limits: &TmpfsLimits) -> Result<(), FsError> {
        let slot = self.len % SEGMENT_ENTRIES;
        let segment_frame = if slot == 0 {
            Some(allocate_frame().ok_or(FsError::NoMemory)?)
        } else {
            None
        };
        let data = allocate_frame().ok_or(FsError::NoMemory)?;
        unsafe { core::ptr::write_bytes(phys_to_virt(&data), 0, PAGE_SIZE) };
        if let Some(frame) = segment_frame {
            unsafe {
                core::ptr::addr_of_mut!((*Self::segment(&frame)).previous).write(self.tail.take());
            }
            self.tail = Some(frame);
            limits.metadata_pages.fetch_add(1, Ordering::AcqRel);
        }
        unsafe {
            (*Self::segment(self.tail.as_ref().unwrap())).entries[slot].write(data);
        }
        self.len += 1;
        Ok(())
    }

    fn trim(&mut self, count: usize, limits: &TmpfsLimits) {
        while self.len > count {
            self.len -= 1;
            let slot = self.len % SEGMENT_ENTRIES;
            let segment = Self::segment(self.tail.as_ref().unwrap());
            free_frame(unsafe { (*segment).entries[slot].assume_init_read() });
            if slot == 0 {
                self.tail = unsafe { core::ptr::addr_of!((*segment).previous).read() };
                limits.metadata_pages.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }
}

/// Per-mount quotas. Bytes count allocated pages, including reserved capacity.
/// Embedded read-only initramfs payloads are part of the kernel image and are
/// excluded; their inodes are counted at mount time.
pub struct TmpfsLimits {
    pub max_bytes: usize,
    pub max_inodes: usize,
    used_bytes: AtomicUsize,
    metadata_pages: AtomicUsize,
    pub(super) used_inodes: AtomicUsize,
}
impl TmpfsLimits {
    pub const fn new(max_bytes: usize, max_inodes: usize) -> Self {
        Self {
            max_bytes,
            max_inodes,
            used_bytes: AtomicUsize::new(0),
            metadata_pages: AtomicUsize::new(0),
            used_inodes: AtomicUsize::new(0),
        }
    }
    fn charge(counter: &AtomicUsize, amount: usize, max: usize) -> Result<(), FsError> {
        counter
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                old.checked_add(amount).filter(|new| *new <= max)
            })
            .map(|_| ())
            .map_err(|_| FsError::NoSpace)
    }
    pub fn try_alloc_bytes(&self, bytes: usize) -> Result<(), FsError> {
        Self::charge(&self.used_bytes, bytes, self.max_bytes)
    }
    pub fn free_bytes(&self, bytes: usize) {
        let _ = self
            .used_bytes
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                old.checked_sub(bytes)
            });
    }
    pub fn try_alloc_inode(&self) -> Result<(), FsError> {
        Self::charge(&self.used_inodes, 1, self.max_inodes)
    }
    pub fn free_inode(&self) {
        let _ = self
            .used_inodes
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                old.checked_sub(1)
            });
    }
    pub fn used_bytes(&self) -> usize {
        self.used_bytes.load(Ordering::Acquire)
    }
    pub fn used_inodes(&self) -> usize {
        self.used_inodes.load(Ordering::Acquire)
    }
    pub fn metadata_pages(&self) -> usize {
        self.metadata_pages.load(Ordering::Acquire)
    }
}

pub struct TmpfsInode {
    pub id: u64,
    pub mode: u16,
    pub(super) size: usize,
    pub(super) pages: PageIndex,
    pub(super) limits: Arc<TmpfsLimits>,
    pub(super) charged_inode: bool,
}
impl TmpfsInode {
    pub fn new(id: u64, mode: u16, limits: Arc<TmpfsLimits>) -> Result<Self, FsError> {
        limits.try_alloc_inode()?;
        Ok(Self {
            id,
            mode,
            size: 0,
            pages: PageIndex::default(),
            limits,
            charged_inode: true,
        })
    }
    pub fn size(&self) -> usize {
        self.size
    }
    pub fn allocated_pages(&self) -> usize {
        self.pages.len
    }

    pub(super) fn file_page(&self, offset: usize) -> Result<&[u8; PAGE_SIZE], FsError> {
        if offset % PAGE_SIZE != 0 || offset >= self.size {
            return Err(FsError::InvalidPath);
        }
        Ok(unsafe { &*self.pages.data_ptr(offset / PAGE_SIZE).cast() })
    }
    pub fn read_at(&self, offset: usize, buffer: &mut [u8]) -> Result<usize, FsError> {
        if self.mode & mode::S_IFDIR != 0 {
            return Err(FsError::IsDir);
        }
        let count = buffer.len().min(self.size.saturating_sub(offset));
        let mut done = 0;
        while done < count {
            let pos = offset + done;
            let n = (PAGE_SIZE - pos % PAGE_SIZE).min(count - done);
            // SAFETY: the frame is exclusively owned, mapped, and pos is in size.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    self.pages.data_ptr(pos / PAGE_SIZE).add(pos % PAGE_SIZE),
                    buffer.as_mut_ptr().add(done),
                    n,
                );
            }
            done += n;
        }
        Ok(count)
    }
    pub(super) fn reserve_pages(&mut self, size: usize) -> Result<(), FsError> {
        let count = size / PAGE_SIZE + usize::from(size % PAGE_SIZE != 0);
        let original = self.pages.len;
        if count <= original {
            return Ok(());
        }
        let extra = count - original;
        let bytes = extra.checked_mul(PAGE_SIZE).ok_or(FsError::NoSpace)?;
        self.limits.try_alloc_bytes(bytes)?;
        for _ in 0..extra {
            if let Err(error) = self.pages.append_zeroed(&self.limits) {
                self.pages.trim(original, &self.limits);
                self.limits.free_bytes(bytes);
                return Err(error);
            }
        }
        Ok(())
    }
    pub fn write_at(
        &mut self,
        offset: usize,
        buffer: &[u8],
        limits: &TmpfsLimits,
    ) -> Result<usize, FsError> {
        if self.mode & mode::S_IFDIR != 0 {
            return Err(FsError::IsDir);
        }
        if !core::ptr::eq(limits, self.limits.as_ref()) {
            return Err(FsError::InvalidPath);
        }
        if buffer.is_empty() {
            return Ok(0);
        }
        let end = offset.checked_add(buffer.len()).ok_or(FsError::NoSpace)?;
        self.reserve_pages(end)?;
        let mut done = 0;
        while done < buffer.len() {
            let pos = offset + done;
            let n = (PAGE_SIZE - pos % PAGE_SIZE).min(buffer.len() - done);
            // SAFETY: reserve_pages established exclusive backing for the range.
            unsafe {
                core::ptr::copy_nonoverlapping(
                    buffer.as_ptr().add(done),
                    self.pages.data_ptr(pos / PAGE_SIZE).add(pos % PAGE_SIZE),
                    n,
                );
            }
            done += n;
        }
        self.size = self.size.max(end);
        Ok(done)
    }
    /// Shrink or extend with zeros. Allocation failure leaves size/data intact.
    pub fn truncate_to(&mut self, size: usize) -> Result<(), FsError> {
        if self.mode & mode::S_IFDIR != 0 {
            return Err(FsError::IsDir);
        }
        if size > self.size {
            self.reserve_pages(size)?;
        }
        let count = size / PAGE_SIZE + usize::from(size % PAGE_SIZE != 0);
        if self.pages.len > count {
            let released = self.pages.len - count;
            self.pages.trim(count, &self.limits);
            self.limits.free_bytes(released * PAGE_SIZE);
        }
        if size % PAGE_SIZE != 0 {
            // Clear the retained tail so later extensions cannot reveal old data.
            unsafe {
                core::ptr::write_bytes(
                    self.pages.data_ptr(count - 1).add(size % PAGE_SIZE),
                    0,
                    PAGE_SIZE - size % PAGE_SIZE,
                );
            }
        }
        self.size = size;
        Ok(())
    }
}
impl Drop for TmpfsInode {
    fn drop(&mut self) {
        let bytes = self.pages.len * PAGE_SIZE;
        self.pages.trim(0, &self.limits);
        self.limits.free_bytes(bytes);
        if self.charged_inode {
            self.limits.free_inode();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sunlight_mm::testutil::{fail_after, live_frames};

    #[test]
    fn segment_growth_rolls_back_and_reclaims_slots() {
        let baseline = live_frames();
        let boundary = SEGMENT_ENTRIES * PAGE_SIZE;
        let limits = Arc::new(TmpfsLimits::new(boundary + 3 * PAGE_SIZE, 1));
        for generation in 1..=3 {
            let mut inode = TmpfsInode::new(generation, mode::FILE_644, limits.clone()).unwrap();
            inode.write_at(boundary - 1, b"x", &limits).unwrap();
            for budget in [0, 1, 2] {
                fail_after(Some(budget));
                let result = inode.write_at(boundary + PAGE_SIZE, b"y", &limits);
                fail_after(None);
                assert_eq!(result, Err(FsError::NoMemory));
                assert_eq!(inode.size(), boundary);
                assert_eq!(limits.used_bytes(), boundary);
                assert_eq!(limits.metadata_pages(), 1);
                assert_eq!(live_frames(), baseline + SEGMENT_ENTRIES + 1);
                let mut page = [0xff; PAGE_SIZE];
                for offset in (0..boundary).step_by(PAGE_SIZE) {
                    assert_eq!(inode.read_at(offset, &mut page), Ok(PAGE_SIZE));
                    assert!(page[..PAGE_SIZE - 1].iter().all(|&byte| byte == 0));
                    assert_eq!(
                        page[PAGE_SIZE - 1],
                        if offset + PAGE_SIZE == boundary { b'x' } else { 0 }
                    );
                }
                assert_eq!(inode.write_at(boundary + PAGE_SIZE, b"y", &limits), Ok(1));
                assert_eq!(inode.size(), boundary + PAGE_SIZE + 1);
                assert_eq!(limits.used_bytes(), boundary + 2 * PAGE_SIZE);
                assert_eq!(limits.metadata_pages(), 2);
                assert_eq!(live_frames(), baseline + SEGMENT_ENTRIES + 4);
                let mut appended = [0; 1];
                assert_eq!(inode.read_at(boundary + PAGE_SIZE, &mut appended), Ok(1));
                assert_eq!(&appended, b"y");
                inode.truncate_to(boundary).unwrap();
                assert_eq!(limits.used_bytes(), boundary);
                assert_eq!(limits.metadata_pages(), 1);
                assert_eq!(live_frames(), baseline + SEGMENT_ENTRIES + 1);
            }
            assert_eq!(inode.write_at(boundary + 1, b"y", &limits), Ok(1));
            let mut output = [0xff; 3];
            assert_eq!(inode.read_at(boundary - 1, &mut output), Ok(3));
            assert_eq!(output, [b'x', 0, b'y']);
            assert_eq!(limits.metadata_pages(), 2);
            inode.truncate_to(boundary - 1).unwrap();
            assert_eq!(limits.metadata_pages(), 1);
            inode.truncate_to(boundary + 2).unwrap();
            assert_eq!(inode.read_at(boundary - 1, &mut output), Ok(3));
            assert_eq!(output, [0; 3]);
            inode.truncate_to(0).unwrap();
            assert_eq!(limits.metadata_pages(), 0);
            assert_eq!(limits.used_bytes(), 0);
            assert_eq!(live_frames(), baseline);
        }
    }

    #[test]
    fn parallel_inodes_share_quota_and_release_all_segments() {
        let pages = SEGMENT_ENTRIES + 1;
        let limits = Arc::new(TmpfsLimits::new(4 * pages * PAGE_SIZE, 4));
        let populated = std::sync::Barrier::new(4);
        let sampled = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for id in 1..=4 {
                let limits = &limits;
                let populated = &populated;
                let sampled = &sampled;
                scope.spawn(move || {
                    let baseline = live_frames();
                    let mut inode = TmpfsInode::new(id, mode::FILE_644, limits.clone()).unwrap();
                    let offset = (pages - 1) * PAGE_SIZE;
                    inode.write_at(offset, &[id as u8], limits).unwrap();
                    populated.wait();
                    assert_eq!(limits.metadata_pages(), 8);
                    assert_eq!(limits.used_bytes(), 4 * pages * PAGE_SIZE);
                    let mut output = [0xff; 2];
                    assert_eq!(inode.read_at(offset - 1, &mut output), Ok(2));
                    assert_eq!(output, [0, id as u8]);
                    sampled.wait();
                    drop(inode);
                    assert_eq!(live_frames(), baseline);
                });
            }
        });
        assert_eq!(limits.metadata_pages(), 0);
        assert_eq!(limits.used_bytes(), 0);
        assert_eq!(limits.used_inodes(), 0);
    }
}
