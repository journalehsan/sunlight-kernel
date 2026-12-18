//! Bounded sequential and random access for media consumers.

use crate::generation::Generation;
use alloc::vec::Vec;
use sunlight_libc::Errno;

/// A single VFS copied-file transfer. One full page is also the default
/// read-ahead allocation: a larger buffer would require multiple syscalls.
pub const MAX_INPUT_BUFFER_BYTES: usize = sunlight_ipc::vfs_rpc::file_transport::IO_BYTES;
pub const DEFAULT_INPUT_BUFFER_BYTES: usize = MAX_INPUT_BUFFER_BYTES;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceError {
    Io(Errno),
    NotRegularFile,
    NotSeekable,
    InvalidOffset,
    Overflow,
    InvalidCapacity,
    InvalidRead,
    Allocation,
    Cancelled,
}

/// An owned cursor. Implementations may provide a logical position even on
/// streams that cannot seek, and may report an unknown length.
///
/// Nonempty reads return a short positive count or zero at EOF. Temporary
/// lack of input is an error, not EOF. On errors the cursor must stay at the
/// same position. A successful seek must set the cursor to the exact offset.
pub trait MediaSource {
    fn length(&self) -> Option<u64>;
    fn position(&self) -> u64;
    fn read(&mut self, output: &mut [u8]) -> Result<usize, SourceError>;

    fn is_seekable(&self) -> bool {
        false
    }

    fn seek_absolute(&mut self, _position: u64) -> Result<(), SourceError> {
        Err(SourceError::NotSeekable)
    }
}

/// Borrows the caller's bytes without allocating or copying them.
pub struct MemorySource<'a> {
    data: &'a [u8],
    position: u64,
}

impl<'a> MemorySource<'a> {
    pub const fn new(data: &'a [u8]) -> Self {
        Self { data, position: 0 }
    }
}

impl MediaSource for MemorySource<'_> {
    fn length(&self) -> Option<u64> {
        Some(self.data.len() as u64)
    }

    fn position(&self) -> u64 {
        self.position
    }

    fn read(&mut self, output: &mut [u8]) -> Result<usize, SourceError> {
        if self.position >= self.data.len() as u64 {
            return Ok(0);
        }
        let rest = &self.data[self.position as usize..];
        let count = rest.len().min(output.len());
        output[..count].copy_from_slice(&rest[..count]);
        self.position += count as u64;
        Ok(count)
    }

    fn is_seekable(&self) -> bool {
        true
    }

    fn seek_absolute(&mut self, position: u64) -> Result<(), SourceError> {
        self.position = position;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct InputStats {
    pub owned_buffer_bytes: usize,
    pub peak_buffered_bytes: usize,
    pub source_reads: u64,
    pub source_seeks: u64,
    pub refills: u64,
    pub max_source_request: usize,
}

/// Owns its source and one fixed read-ahead allocation. Each operation issues
/// at most one underlying read or seek. Callers must handle short reads.
pub struct BufferedSource<S> {
    source: S,
    buffer: Vec<u8>,
    start: usize,
    end: usize,
    position: u64,
    stats: InputStats,
}

impl<S: MediaSource> BufferedSource<S> {
    pub fn new(source: S) -> Result<Self, SourceError> {
        Self::with_capacity(source, DEFAULT_INPUT_BUFFER_BYTES)
    }

    pub fn with_capacity(source: S, capacity: usize) -> Result<Self, SourceError> {
        if !(1..=MAX_INPUT_BUFFER_BYTES).contains(&capacity) {
            return Err(SourceError::InvalidCapacity);
        }
        let mut buffer = Vec::new();
        buffer
            .try_reserve_exact(capacity)
            .map_err(|_| SourceError::Allocation)?;
        buffer.resize(capacity, 0);
        Ok(Self {
            position: source.position(),
            source,
            start: 0,
            end: 0,
            stats: InputStats {
                owned_buffer_bytes: buffer.capacity(),
                ..InputStats::default()
            },
            buffer,
        })
    }

    pub fn length(&self) -> Option<u64> {
        self.source.length()
    }

    pub fn position(&self) -> u64 {
        self.position
    }

    pub fn is_seekable(&self) -> bool {
        self.source.is_seekable()
    }

    pub fn stats(&self) -> InputStats {
        self.stats
    }

    /// Output is usable only on success and must still pass the session
    /// owner's generation check before publication. A cancelled direct read
    /// may have written into output and advanced the cursor.
    pub fn read(
        &mut self,
        generation: &Generation,
        output: &mut [u8],
    ) -> Result<usize, SourceError> {
        check_cancel(generation)?;
        if output.is_empty() {
            return Ok(0);
        }
        if self.start == self.end {
            let space = usize::try_from(u64::MAX - self.position).unwrap_or(usize::MAX);
            if space == 0 {
                return if self.length().is_some() {
                    Ok(0)
                } else {
                    Err(SourceError::Overflow)
                };
            }
            let limit = space.min(self.buffer.len());
            self.stats.source_reads = self.stats.source_reads.saturating_add(1);
            self.stats.max_source_request = self.stats.max_source_request.max(limit);
            if output.len() >= self.buffer.len() {
                let result = self.source.read(&mut output[..limit]);
                if let Ok(count) = result {
                    if count > limit {
                        return Err(SourceError::InvalidRead);
                    }
                    self.position += count as u64;
                }
                check_cancel(generation)?;
                return result;
            }
            self.stats.refills = self.stats.refills.saturating_add(1);
            let result = self.source.read(&mut self.buffer[..limit]);
            if let Ok(count) = result {
                if count > limit {
                    return Err(SourceError::InvalidRead);
                }
                self.start = 0;
                self.end = count;
                self.stats.peak_buffered_bytes = self.stats.peak_buffered_bytes.max(count);
            }
            check_cancel(generation)?;
            result?;
        }
        let count = (self.end - self.start).min(output.len());
        output[..count].copy_from_slice(&self.buffer[self.start..self.start + count]);
        self.start += count;
        self.position += count as u64;
        check_cancel(generation)?;
        Ok(count)
    }

    pub fn seek_absolute(
        &mut self,
        generation: &Generation,
        position: u64,
    ) -> Result<(), SourceError> {
        check_cancel(generation)?;
        if !self.is_seekable() {
            return Err(SourceError::NotSeekable);
        }
        self.stats.source_seeks = self.stats.source_seeks.saturating_add(1);
        let result = self.source.seek_absolute(position);
        if result.is_ok() {
            self.start = 0;
            self.end = 0;
            self.position = position;
        }
        check_cancel(generation)?;
        result
    }

    pub fn seek_relative(
        &mut self,
        generation: &Generation,
        offset: i64,
    ) -> Result<(), SourceError> {
        check_cancel(generation)?;
        if !self.is_seekable() {
            return Err(SourceError::NotSeekable);
        }
        let position = self
            .position
            .checked_add_signed(offset)
            .ok_or(if offset < 0 {
                SourceError::InvalidOffset
            } else {
                SourceError::Overflow
            })?;
        self.seek_absolute(generation, position)
    }
}

fn check_cancel(generation: &Generation) -> Result<(), SourceError> {
    if generation.is_cancelled() {
        Err(SourceError::Cancelled)
    } else {
        Ok(())
    }
}

#[cfg(target_os = "none")]
pub use native::NativeFile;

#[cfg(target_os = "none")]
mod native {
    use super::*;
    use sunlight_libc::{self as fs, Fd};

    impl BufferedSource<NativeFile> {
        /// Release the native descriptor and read-ahead allocation, reporting
        /// an underlying close error if present.
        pub fn close(self) -> Result<(), SourceError> {
            self.source.close()
        }
    }

    /// Exclusive read-only native descriptor. No path reopening, and no
    /// exposed descriptor that can change the cursor behind the adapter.
    pub struct NativeFile {
        fd: Option<Fd>,
        length: u64,
        position: u64,
    }

    impl NativeFile {
        /// Use native open/fstat on the same descriptor. Length is a snapshot,
        /// not a promise that concurrent file mutation will be consistent.
        pub fn open(path: &[u8], generation: &Generation) -> Result<Self, SourceError> {
            check_cancel(generation)?;
            let fd =
                fs::open_with_flags(path, fs::O_RDONLY | fs::O_CLOEXEC).map_err(SourceError::Io)?;
            let mut file = Self {
                fd: Some(fd),
                length: 0,
                position: 0,
            };
            check_cancel(generation)?;
            let stat = fs::fstat(fd);
            check_cancel(generation)?;
            let stat = stat.map_err(SourceError::Io)?;
            if stat.file_type != 1 {
                return Err(SourceError::NotRegularFile);
            }
            file.length = stat.size;
            let result = file.seek_absolute(0);
            check_cancel(generation)?;
            result?;
            Ok(file)
        }

        /// Consume the descriptor and report a native close error, if any.
        pub fn close(mut self) -> Result<(), SourceError> {
            self.release()
        }

        fn release(&mut self) -> Result<(), SourceError> {
            self.fd
                .take()
                .map_or(Ok(()), |fd| fs::close(fd).map_err(SourceError::Io))
        }
    }

    impl Drop for NativeFile {
        fn drop(&mut self) {
            let _ = self.release();
        }
    }

    impl MediaSource for NativeFile {
        fn length(&self) -> Option<u64> {
            Some(self.length)
        }

        fn position(&self) -> u64 {
            self.position
        }

        fn read(&mut self, output: &mut [u8]) -> Result<usize, SourceError> {
            let limit = output.len().min(MAX_INPUT_BUFFER_BYTES);
            let count =
                fs::read(self.fd.unwrap(), &mut output[..limit]).map_err(SourceError::Io)?;
            self.position += count as u64;
            Ok(count)
        }

        fn is_seekable(&self) -> bool {
            true
        }

        fn seek_absolute(&mut self, position: u64) -> Result<(), SourceError> {
            let offset = i64::try_from(position).map_err(|_| SourceError::Overflow)?;
            let actual =
                fs::lseek(self.fd.unwrap(), offset, fs::SEEK_SET).map_err(SourceError::Io)?;
            self.position = actual;
            if actual != position {
                return Err(SourceError::InvalidOffset);
            }
            Ok(())
        }
    }
}
