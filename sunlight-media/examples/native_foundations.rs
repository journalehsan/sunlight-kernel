//! Guest-only MEDIA-02 probe. Run it as a normal foreground executable.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

#[cfg(not(target_os = "none"))]
fn main() {
    eprintln!("Build for x86_64-unknown-none and run in SunlightOS.");
}

#[cfg(target_os = "none")]
mod guest {
    use core::fmt::{self, Write};
    use sunlight_ipc::{debug_log, ProcessExit};
    use sunlight_libc::{
        alloc::{heap_stats, SunlightAlloc},
        close, dup, Errno, Fd,
    };
    use sunlight_media::{
        buffer::BufferPool,
        generation::{Generation, PlaybackGenerations},
        source::{BufferedSource, NativeFile, SourceError, DEFAULT_INPUT_BUFFER_BYTES},
    };

    #[global_allocator]
    static ALLOCATOR: SunlightAlloc = SunlightAlloc;

    struct Serial {
        bytes: [u8; 512],
        used: usize,
    }

    impl Write for Serial {
        fn write_str(&mut self, value: &str) -> fmt::Result {
            let end = self.used + value.len();
            let target = self.bytes.get_mut(self.used..end).ok_or(fmt::Error)?;
            target.copy_from_slice(value.as_bytes());
            self.used = end;
            Ok(())
        }
    }

    fn serial(args: fmt::Arguments<'_>) {
        let mut line = Serial {
            bytes: [0; 512],
            used: 0,
        };
        let _ = line.write_fmt(args);
        debug_log(core::str::from_utf8(&line.bytes[..line.used]).unwrap());
    }

    #[panic_handler]
    fn panic(info: &core::panic::PanicInfo) -> ! {
        serial(format_args!("[MEDIA-02] FAIL {info}"));
        ProcessExit::exit(101)
    }

    fn fd_count() -> usize {
        (0..256)
            .filter(|&slot| match dup(Fd(slot)) {
                Ok(alias) => {
                    close(alias).unwrap();
                    true
                }
                Err(Errno::BadFd) => false,
                Err(error) => panic!("FD census: {error:?}"),
            })
            .count()
    }

    fn checksum(
        source: &mut BufferedSource<NativeFile>,
        generation: &Generation,
        length: u64,
    ) -> u64 {
        let mut hash = 0xcbf29ce484222325u64;
        let mut data = [0u8; 251];
        let mut remaining = length;
        while remaining != 0 {
            let request = (remaining as usize).min(data.len());
            let count = source.read(generation, &mut data[..request]).unwrap();
            assert!(count != 0);
            remaining -= count as u64;
            for &byte in &data[..count] {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
            }
        }
        hash
    }

    fn scan(path: &[u8], length: u64) {
        let mut session = PlaybackGenerations::new();
        let generation = session.begin();
        let baseline_fds = fd_count();
        let before = heap_stats();
        let native = NativeFile::open(path, &generation).unwrap();
        assert_eq!(fd_count(), baseline_fds + 1);
        let mut source = BufferedSource::new(native).unwrap();
        assert!(source.is_seekable());
        assert_eq!(source.length(), Some(length));
        const SAMPLE: u64 = 256 * 1024;
        let sequential = checksum(&mut source, &generation, SAMPLE);
        source.seek_absolute(&generation, length - SAMPLE).unwrap();
        let tail = checksum(&mut source, &generation, SAMPLE);
        assert_eq!(source.read(&generation, &mut [0]).unwrap(), 0);
        source.seek_relative(&generation, -12_345).unwrap();
        let backward = checksum(&mut source, &generation, 8192);
        assert_eq!(source.position(), length - 12_345 + 8192);
        let stats = source.stats();
        assert_eq!(stats.owned_buffer_bytes, DEFAULT_INPUT_BUFFER_BYTES);
        assert_eq!(stats.peak_buffered_bytes, DEFAULT_INPUT_BUFFER_BYTES);
        assert_eq!(stats.max_source_request, DEFAULT_INPUT_BUFFER_BYTES);
        assert_eq!(stats.source_seeks, 2);
        assert_eq!(stats.source_reads, 2 * SAMPLE.div_ceil(4096) + 3);
        assert_eq!(stats.refills, stats.source_reads);
        source.close().unwrap();
        let after = heap_stats();
        assert_eq!(after.live_allocation_count, before.live_allocation_count);
        assert_eq!(
            after.allocated_backing_bytes,
            before.allocated_backing_bytes
        );
        assert_eq!(after.allocation_count - before.allocation_count, 1);
        assert_eq!(fd_count(), baseline_fds);
        serial(format_args!(
            "[MEDIA-02] file size={length} seq={sequential:016x} tail={tail:016x} back={backward:016x} cap={} peak={} reads={} seeks={} refills={} request={} allocations={} fd={baseline_fds}",
            stats.owned_buffer_bytes, stats.peak_buffered_bytes, stats.source_reads,
            stats.source_seeks, stats.refills, stats.max_source_request,
            after.allocation_count - before.allocation_count,
        ));
    }

    fn lifecycles(path: &[u8]) {
        let pool = BufferPool::new(4096).unwrap();
        let before = heap_stats();
        let baseline_fds = fd_count();
        {
            let mut session = PlaybackGenerations::new();
            let generation = session.begin();
            assert!(matches!(
                NativeFile::open(b"/mnt/MISSING", &generation),
                Err(SourceError::Io(_))
            ));
            let directory = NativeFile::open(b"/mnt/DIR", &generation);
            match directory {
                Err(SourceError::NotRegularFile | SourceError::Io(Errno::IsDir)) => {}
                Err(error) => panic!("unexpected directory rejection: {error:?}"),
                Ok(_) => panic!("directory opened as a regular file"),
            }
        }
        for cycle in 0..120 {
            let mut session = PlaybackGenerations::new();
            let generation = session.begin();
            let mut source =
                BufferedSource::new(NativeFile::open(path, &generation).unwrap()).unwrap();
            let mut lease = pool.acquire(&generation, 512).unwrap();
            source.seek_absolute(&generation, 8192 + cycle).unwrap();
            assert_eq!(source.read(&generation, lease.bytes_mut()).unwrap(), 512);
            session.cancel();
            assert_eq!(
                source.read(&generation, lease.bytes_mut()),
                Err(SourceError::Cancelled)
            );
            assert!(matches!(
                NativeFile::open(path, &generation),
                Err(SourceError::Cancelled)
            ));
            assert!(lease
                .publish(&mut session, |_| panic!("stale publication"))
                .is_err());
            if cycle % 2 == 0 {
                source.close().unwrap();
            } else {
                drop(source);
            }
            assert_eq!(pool.occupied(), 0);
            assert_eq!(fd_count(), baseline_fds);
            drop(generation);
            let current = heap_stats();
            assert_eq!(current.live_allocation_count, before.live_allocation_count);
            assert_eq!(
                current.allocated_backing_bytes,
                before.allocated_backing_bytes
            );
        }
        let after = heap_stats();
        assert_eq!(after.live_allocation_count, before.live_allocation_count);
        assert_eq!(
            after.allocated_backing_bytes,
            before.allocated_backing_bytes
        );
        serial(format_args!(
            "[MEDIA-02] cleanup cycles=120 fd={baseline_fds}->{} live={}->{} backing={}->{} high_water={} slots={}",
            fd_count(), before.live_allocation_count, after.live_allocation_count,
            before.allocated_backing_bytes, after.allocated_backing_bytes,
            after.high_water_allocated_bytes, pool.occupied(),
        ));
    }

    #[no_mangle]
    extern "C" fn _start() -> ! {
        const FIRST: &[u8] = b"/mnt/FIRST.DAT";
        debug_log("[MEDIA-02] start\n");
        scan(FIRST, 9 * 1024 * 1024);
        scan(b"/mnt/SECOND.DAT", 17 * 1024 * 1024);
        lifecycles(FIRST);
        debug_log("[MEDIA-02] PASS\n");
        ProcessExit::exit(0)
    }
}
