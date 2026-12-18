//! Foreground diagnostic, launched from a disposable FAT image on SunlightOS.

#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

#[cfg(not(target_os = "none"))]
fn main() {
    eprintln!("Build for x86_64-unknown-none and run in SunlightOS.");
}

#[cfg(target_os = "none")]
mod guest {
    extern crate alloc;

    use alloc::{format, vec::Vec};
    use core::arch::x86_64::{_mm_lfence, _rdtsc};
    use core::fmt::{self, Write};
    use sun_img::jpeg_frame::JpegFrame;
    use sunlight_ipc::{debug_log, monotonic_millis, ProcessExit};
    use sunlight_libc::{
        alloc::{heap_stats, SunlightAlloc},
        close, dup, Errno, Fd,
    };
    use sunlight_media::{
        buffer::{BufferError, BufferPool},
        generation::{Generation, PlaybackGenerations},
        source::{BufferedSource, NativeFile},
        video::{
            DecodedFrame, JpegFrameError, VideoError, VideoFramePool, MAX_INPUT_BYTES,
            MAX_OUTPUT_BYTES,
        },
    };
    use sunlight_ui::{
        app::{take_close_requested, Window, WindowConfig, WindowDecoration},
        Color, Event,
    };

    #[global_allocator]
    static ALLOCATOR: SunlightAlloc = SunlightAlloc;

    #[panic_handler]
    fn panic(info: &core::panic::PanicInfo) -> ! {
        struct Line([u8; 512], usize);
        impl Write for Line {
            fn write_str(&mut self, value: &str) -> fmt::Result {
                let end = self.1 + value.len();
                self.0
                    .get_mut(self.1..end)
                    .ok_or(fmt::Error)?
                    .copy_from_slice(value.as_bytes());
                self.1 = end;
                Ok(())
            }
        }
        let mut line = Line([0; 512], 0);
        let _ = write!(line, "[MEDIA-03A] FAIL {info}");
        debug_log(core::str::from_utf8(&line.0[..line.1]).unwrap_or("[MEDIA-03A] FAIL"));
        ProcessExit::exit(101)
    }

    fn checksum(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf29ce484222325, |hash, &value| {
            (hash ^ u64::from(value)).wrapping_mul(0x100000001b3)
        })
    }

    fn cycles() -> u64 {
        unsafe {
            _mm_lfence();
            let ticks = _rdtsc();
            _mm_lfence();
            ticks
        }
    }

    fn clock() {
        fn edge() -> (u64, u64) {
            let begin = monotonic_millis();
            loop {
                let now = monotonic_millis();
                if now != begin {
                    return (now, cycles());
                }
            }
        }
        for _ in 0..3 {
            let (millis, start) = edge();
            while monotonic_millis() < millis + 200 {}
            let (end_millis, end) = edge();
            debug_log(&format!(
                "[MEDIA-03A] clock {} {}",
                end_millis - millis,
                end - start
            ));
        }
    }

    fn read_packet(path: &[u8], generation: &Generation) -> Vec<u8> {
        let file = NativeFile::open(path, generation).unwrap();
        let mut source = BufferedSource::new(file).unwrap();
        let size = usize::try_from(source.length().unwrap()).unwrap();
        assert!((1..=MAX_INPUT_BYTES).contains(&size));
        let mut packet = Vec::new();
        packet.try_reserve_exact(size).unwrap();
        packet.resize(size, 0);
        let mut cursor = 0;
        while cursor < size {
            let read = source.read(generation, &mut packet[cursor..]).unwrap();
            assert_ne!(read, 0);
            cursor += read;
        }
        assert_eq!(source.read(generation, &mut [0]).unwrap(), 0);
        source.close().unwrap();
        packet
    }

    fn fd_count() -> usize {
        (0..256)
            .filter(|&slot| match dup(Fd(slot)) {
                Ok(alias) => {
                    close(alias).unwrap();
                    true
                }
                Err(Errno::BadFd) => false,
                Err(error) => panic!("fd census: {error:?}"),
            })
            .count()
    }

    const BARS: &[u8] = b"/mnt/BARS.JPG";
    const PHOTO: &[u8] = b"/mnt/PHOTO.JPG";

    fn checks(pool: &VideoFramePool, session: &mut PlaybackGenerations) {
        let generation = session.begin();
        for (name, path, width, height) in [
            ("SOLID", &b"/mnt/SOLID.JPG"[..], 16, 16),
            ("CHECK", &b"/mnt/CHECK.JPG"[..], 64, 64),
            ("GRAY", &b"/mnt/GRAY.JPG"[..], 31, 17),
            ("ODD", &b"/mnt/ODD.JPG"[..], 37, 19),
            ("BARS", BARS, 320, 240),
            ("PHOTO", PHOTO, 640, 360),
            ("AVI", &b"/mnt/AVI.JPG"[..], 320, 240),
        ] {
            let packet = read_packet(path, &generation);
            let frame = pool
                .decode_jpeg(&packet, None, &generation)
                .unwrap()
                .publish(session, |frame| frame)
                .unwrap();
            assert_eq!(frame.layout().width(), width);
            assert_eq!(frame.layout().height(), height);
            assert_eq!(frame.layout().stride(), width * 4);
            assert_eq!(frame.pixels().len(), width * height * 4);
            assert!(frame.pixels().chunks_exact(4).all(|pixel| pixel[3] == 255));
            debug_log(&format!(
                "[MEDIA-03A] pixels {name} {width} {height} {} {} {:016x}",
                packet.len(),
                frame.pixels().len(),
                checksum(frame.pixels())
            ));
        }
        let photo = read_packet(PHOTO, &generation);
        let first = pool
            .decode_jpeg(&photo, None, &generation)
            .unwrap()
            .publish(session, |frame| frame)
            .unwrap();
        let before = checksum(first.pixels());
        let live = heap_stats();
        let second = pool.decode_jpeg(&photo, None, &generation).unwrap();
        let second_live = heap_stats();
        assert_eq!(
            second_live.requested_user_bytes - live.requested_user_bytes,
            MAX_OUTPUT_BYTES
        );
        assert_eq!(pool.occupied(), 2);
        assert_eq!(
            pool.decode_jpeg(&photo, None, &generation).unwrap_err(),
            VideoError::Buffer(BufferError::Backpressure)
        );
        let fresh = session.begin();
        assert_eq!(
            pool.decode_jpeg(&photo, None, &generation).unwrap_err(),
            VideoError::Cancelled
        );
        assert_eq!(
            second.publish(session, |_| ()).unwrap_err(),
            VideoError::StaleGeneration
        );
        drop(pool.decode_jpeg(&photo, None, &fresh).unwrap());
        assert_eq!(checksum(first.pixels()), before);
        drop(first);
        assert_eq!(pool.occupied(), 0);
        let mut damaged = photo;
        let dht = damaged
            .windows(2)
            .position(|pair| pair == [255, 196])
            .unwrap();
        damaged[dht + 5] = 2;
        damaged[dht + 7] -= 2;
        assert_eq!(
            pool.decode_jpeg(&damaged, None, &fresh).unwrap_err(),
            VideoError::Jpeg(JpegFrameError::Decode)
        );
        assert_eq!(pool.occupied(), 0);
    }

    fn run_samples(pool: &VideoFramePool, session: &mut PlaybackGenerations) {
        let scratch_probe = BufferPool::new(MAX_OUTPUT_BYTES).unwrap();
        for index in 0..120 {
            let generation = session.begin();
            let (name, path) = if index % 2 == 0 {
                ("BARS", BARS)
            } else {
                ("PHOTO", PHOTO)
            };
            let begin = cycles();
            let packet = read_packet(path, &generation);
            let read = cycles() - begin;
            let before = heap_stats();
            let begin = cycles();
            let frame = pool.decode_jpeg(&packet, None, &generation).unwrap();
            let decode = cycles() - begin;
            let after = heap_stats();
            let frame = frame.publish(session, |frame| frame).unwrap();
            let begin = cycles();
            drop(frame);
            let release = cycles() - begin;
            assert_eq!(
                pool.decode_jpeg(&packet[..packet.len() - 2], None, &generation)
                    .unwrap_err(),
                VideoError::Jpeg(JpegFrameError::Truncated)
            );
            assert_eq!(pool.occupied(), 0);
            assert_eq!(
                heap_stats().requested_user_bytes,
                before.requested_user_bytes
            );
            let begin = cycles();
            let prepared = JpegFrame::inspect(&packet).unwrap();
            let preflight = cycles() - begin;
            let begin = cycles();
            let mut scratch = scratch_probe
                .acquire(&generation, prepared.layout().bytes())
                .unwrap();
            let allocation = cycles() - begin;
            let begin = cycles();
            prepared.decode_into(scratch.bytes_mut()).unwrap();
            let codec = cycles() - begin;
            drop(scratch);
            debug_log(&format!(
                "[MEDIA-03A] sample {name} {read} {preflight} {allocation} {codec} {decode} {release} {}",
                after.allocation_count - before.allocation_count
            ));
        }
    }

    fn show(frame: DecodedFrame) {
        let mut window = Window::connect(WindowConfig {
            width: frame.layout().width() as u32,
            height: frame.layout().height() as u32,
            title: "JPEG Frame Diagnostic",
            decoration: WindowDecoration::Normal,
        })
        .unwrap();
        // Keep ExitOnLastWindowClosed from sending SIGTERM before this
        // diagnostic releases its frame and window resources and exits 0.
        let _ = window.set_close_grace(2_000);
        {
            let mut canvas = window.canvas();
            for (row, line) in frame
                .pixels()
                .chunks_exact(frame.layout().stride())
                .enumerate()
            {
                for (column, pixel) in line.chunks_exact(4).enumerate() {
                    canvas.put_pixel(
                        column as i32,
                        row as i32,
                        Color(u32::from_le_bytes(pixel.try_into().unwrap())),
                    );
                }
            }
        }
        window.commit();
        let _ = window.activate();
        debug_log("[MEDIA-03A] visual committed");
        let deadline = monotonic_millis() + 30_000;
        let mut closed = false;
        while monotonic_millis() < deadline {
            if matches!(window.poll_event_timeout(100), Event::Key('q'))
                || take_close_requested()
                || !window.is_valid()
            {
                closed = true;
                break;
            }
        }
        drop(frame);
        drop(window);
        debug_log(if closed {
            "[MEDIA-03A] visual closed"
        } else {
            "[MEDIA-03A] visual timed out"
        });
    }

    #[no_mangle]
    extern "C" fn _start() -> ! {
        let pool = VideoFramePool::default();
        let before = heap_stats();
        let fds = fd_count();
        let mut session = PlaybackGenerations::new();
        clock();
        checks(&pool, &mut session);
        run_samples(&pool, &mut session);
        session.cancel();
        let after = heap_stats();
        assert_eq!(pool.occupied(), 0);
        assert_eq!(before.live_allocation_count, after.live_allocation_count);
        assert_eq!(before.requested_user_bytes, after.requested_user_bytes);
        assert_eq!(
            before.allocated_backing_bytes,
            after.allocated_backing_bytes
        );
        assert_eq!(fds, fd_count());
        debug_log(&format!(
            "[MEDIA-03A] cleanup fds={fds} leases=0 live={} user={} backing={} high={} capacity={} allocs={} frees={} failed={}",
            after.live_allocation_count, after.requested_user_bytes, after.allocated_backing_bytes,
            after.high_water_allocated_bytes, after.heap_capacity,
            after.allocation_count - before.allocation_count, after.free_count - before.free_count,
            after.failed_allocation_count - before.failed_allocation_count
        ));
        debug_log("[MEDIA-03A] decode PASS");
        let generation = session.begin();
        let packet = read_packet(BARS, &generation);
        let frame = pool
            .decode_jpeg(&packet, None, &generation)
            .unwrap()
            .publish(&mut session, |frame| frame)
            .unwrap();
        drop(packet);
        show(frame);
        assert_eq!(pool.occupied(), 0);
        assert_eq!(fds, fd_count());
        debug_log("[MEDIA-03A] visual cleanup");
        ProcessExit::exit(0)
    }
}
