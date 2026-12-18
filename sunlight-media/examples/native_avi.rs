//! Host reference export and native step-only AVI diagnostic.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]

use sunlight_media::{
    avi::AviDemuxer,
    generation::PlaybackGenerations,
    source::{BufferedSource, MemorySource},
    video::VideoFramePool,
};

fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325, |hash, &value| {
        (hash ^ u64::from(value)).wrapping_mul(0x100000001b3)
    })
}

#[cfg(not(target_os = "none"))]
fn main() {
    use std::{fs, path::Path};
    let root = Path::new("target/media03b");
    let pool = VideoFramePool::default();
    let mut session = PlaybackGenerations::new();
    for name in ["MAIN", "WIDE", "FRAC", "ONE", "PCM", "ODD"] {
        let data = fs::read(root.join(format!("{name}.AVI"))).unwrap();
        for cycle in 0..if name == "MAIN" { 101 } else { 1 } {
            let source = BufferedSource::new(MemorySource::new(&data)).unwrap();
            let mut avi = AviDemuxer::buffered(source, &session.begin()).unwrap();
            let meta = avi.metadata();
            if cycle == 0 {
                println!(
                    "meta {name} {} {} {} {} {} {} {}",
                    meta.selected,
                    meta.width,
                    meta.height,
                    meta.base.numerator(),
                    meta.base.denominator(),
                    meta.declared_frames,
                    meta.audio
                );
            }
            while let Some(packet) = avi.next_packet().unwrap() {
                let frame = pool
                    .decode_mjpeg(&packet)
                    .unwrap()
                    .publish(&mut session, |frame| frame)
                    .unwrap();
                assert_eq!(frame.pts(), Some(packet.pts));
                assert_eq!(frame.layout().stride(), meta.width * 4);
                if cycle == 0 {
                    let index = packet.index;
                    let path = root.join(format!("{name}-{index}"));
                    fs::write(path.with_extension("bgra"), frame.pixels()).unwrap();
                    fs::write(path.with_extension("jpg"), packet.bytes).unwrap();
                    println!(
                        "frame {name} {index} {} {} {} {:016x} {:016x}",
                        packet.offset,
                        packet.bytes.len(),
                        packet.pts.ticks,
                        checksum(packet.bytes),
                        checksum(frame.pixels())
                    );
                } else if packet.index == 9 {
                    break;
                }
            }
            if cycle == 0 {
                assert!(avi.next_packet().unwrap().is_none())
            } else {
                assert_eq!(avi.observed(), 10)
            }
            assert_eq!(pool.occupied(), 0);
        }
    }
    println!("cycles PASS");
}

#[cfg(target_os = "none")]
mod guest {
    use super::*;
    use sunlight_media::source::{MediaSource, NativeFile, SourceError};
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
        let _ = write!(line, "[MEDIA-03B] FAIL {info}");
        debug_log(core::str::from_utf8(&line.0[..line.1]).unwrap_or("[MEDIA-03B] FAIL"));
        ProcessExit::exit(101)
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
                "[MEDIA-03B] clock {} {}",
                end_millis - millis,
                end - start
            ));
        }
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

    use core::cell::Cell;
    #[derive(Default)]
    struct Stats {
        bytes: Cell<usize>,
        reads: Cell<usize>,
        ticks: Cell<u64>,
        seeks: Cell<usize>,
    }
    struct Meter<'a>(NativeFile, &'a Stats);
    impl MediaSource for Meter<'_> {
        fn length(&self) -> Option<u64> {
            self.0.length()
        }
        fn position(&self) -> u64 {
            self.0.position()
        }
        fn is_seekable(&self) -> bool {
            true
        }
        fn read(&mut self, out: &mut [u8]) -> Result<usize, SourceError> {
            let start = cycles();
            let count = self.0.read(out)?;
            self.1
                .ticks
                .set(self.1.ticks.get() + cycles().wrapping_sub(start));
            self.1.bytes.set(self.1.bytes.get() + count);
            self.1.reads.set(self.1.reads.get() + 1);
            Ok(count)
        }
        fn seek_absolute(&mut self, pos: u64) -> Result<(), SourceError> {
            self.1.seeks.set(self.1.seeks.get() + 1);
            self.0.seek_absolute(pos)
        }
    }
    fn run<S: MediaSource>(
        mut avi: AviDemuxer<S>,
        mode: &str,
        name: &str,
        stats: &Stats,
        pool: &VideoFramePool,
        session: &mut PlaybackGenerations,
    ) {
        let meta = avi.metadata();
        debug_log(&format!(
            "[MEDIA-03B] {mode} meta {name} {} {} {} {} {} {} {}",
            meta.selected,
            meta.width,
            meta.height,
            meta.base.numerator(),
            meta.base.denominator(),
            meta.declared_frames,
            meta.audio
        ));
        loop {
            let before = stats.ticks.get();
            let start = cycles();
            if avi.peek_size().unwrap().is_none() {
                break;
            }
            let located = cycles();
            let packet = avi.next_packet().unwrap().unwrap();
            let extracted = cycles();
            let io = stats.ticks.get() - before;
            let prior = heap_stats();
            let begin = cycles();
            let pending = pool.decode_mjpeg(&packet).unwrap();
            let decoded = cycles();
            let frame = pending.publish(session, |frame| frame).unwrap();
            let published = cycles();
            let allocs = heap_stats().allocation_count - prior.allocation_count;
            assert_eq!(frame.pts(), Some(packet.pts));
            assert_eq!(frame.layout().stride(), meta.width * 4);
            let check = cycles();
            JpegFrame::inspect(packet.bytes).unwrap();
            let inspected = cycles() - check;
            debug_log(&format!(
                "[MEDIA-03B] {mode} frame {name} {} {} {} {} {:016x} {:016x}",
                packet.index,
                packet.offset,
                packet.bytes.len(),
                packet.pts.ticks,
                checksum(packet.bytes),
                checksum(frame.pixels())
            ));
            debug_log(&format!(
                "[MEDIA-03B] sample {mode} {name} {io} {} {} {inspected} {} {} {} {allocs}",
                located - start,
                extracted - located,
                decoded - begin,
                published - decoded,
                published - start
            ));
        }
        assert!(avi.next_packet().unwrap().is_none());
        assert_eq!(pool.occupied(), 0);
        debug_log(&format!(
            "[MEDIA-03B] stats {mode} {name} {} {} {} {} {}",
            stats.bytes.get(),
            stats.reads.get(),
            stats.seeks.get(),
            avi.input_stats().map_or(0, |stat| stat.refills),
            avi.observed()
        ));
        for _ in 0..2 {
            avi.rewind(&session.begin()).unwrap();
            let packet = avi.next_packet().unwrap().unwrap();
            assert_eq!(packet.index, 0);
            let stale = pool.decode_mjpeg(&packet).unwrap();
            session.cancel();
            assert!(stale.publish(session, drop).is_err());
            assert_eq!(pool.occupied(), 0);
        }
    }
    const MAIN: &[u8] = b"/mnt/MAIN.AVI";
    fn bench(pool: &VideoFramePool, session: &mut PlaybackGenerations) {
        use sunlight_media::avi::AviError;
        for name in ["SHORT", "BAD", "LARGE"] {
            let token = session.begin();
            let path = format!("/mnt/{name}.AVI");
            let source =
                BufferedSource::new(NativeFile::open(path.as_bytes(), &token).unwrap()).unwrap();
            let result = AviDemuxer::buffered(source, &token);
            match name {
                "SHORT" => assert!(matches!(result, Err(AviError::Truncated))),
                "LARGE" => assert_eq!(result.unwrap().peek_size(), Err(AviError::PacketLimit)),
                _ => {
                    let mut avi = result.unwrap();
                    assert!(pool
                        .decode_mjpeg(&avi.next_packet().unwrap().unwrap())
                        .is_err());
                }
            }
            assert_eq!(pool.occupied(), 0);
        }
        debug_log("[MEDIA-03B] faults PASS");
        for name in ["MAIN", "PCM", "FRAC", "ODD", "ONE", "WIDE"] {
            let path = format!("/mnt/{name}.AVI");
            let token = session.begin();
            let stats = Stats::default();
            let file = Meter(NativeFile::open(path.as_bytes(), &token).unwrap(), &stats);
            let avi = AviDemuxer::buffered(BufferedSource::new(file).unwrap(), &token).unwrap();
            run(avi, "buffer", name, &stats, pool, session);
        }
        let token = session.begin();
        let stats = Stats::default();
        let file = Meter(NativeFile::open(MAIN, &token).unwrap(), &stats);
        run(
            AviDemuxer::open(file, &token).unwrap(),
            "direct",
            "MAIN",
            &stats,
            pool,
            session,
        );
        let token = session.begin();
        let mut file = NativeFile::open(MAIN, &token).unwrap();
        let length = file.length().unwrap() as usize;
        assert!(length <= 512 * 1024);
        let mut bytes = Vec::new();
        bytes.resize(length, 0);
        let mut offset = 0;
        while offset < length {
            let count = file.read(&mut bytes[offset..]).unwrap();
            assert!(count > 0);
            offset += count;
        }
        file.close().unwrap();
        run(
            AviDemuxer::open(MemorySource::new(&bytes), &token).unwrap(),
            "memory",
            "MAIN",
            &Stats::default(),
            pool,
            session,
        );
    }

    fn show(pool: &VideoFramePool, session: &mut PlaybackGenerations) {
        let token = session.begin();
        let source = BufferedSource::new(NativeFile::open(MAIN, &token).unwrap()).unwrap();
        let mut avi = AviDemuxer::buffered(source, &token).unwrap();
        let mut window = Window::connect(WindowConfig {
            width: 320,
            height: 240,
            title: "AVI frame diagnostic",
            decoration: WindowDecoration::Normal,
        })
        .unwrap();
        let _ = window.set_close_grace(2000);
        let mut step = true;
        loop {
            if step {
                if let Some(packet) = avi.next_packet().unwrap() {
                    let frame = pool
                        .decode_mjpeg(&packet)
                        .unwrap()
                        .publish(session, |frame| frame)
                        .unwrap();
                    let begin = cycles();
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

                    let copied = cycles();
                    window.commit();
                    let submitted = cycles();
                    if packet.index == 0 {
                        let _ = window.activate();
                    }
                    debug_log(&format!(
                        "[MEDIA-03B] display {} {} {}",
                        packet.index,
                        copied - begin,
                        submitted - copied
                    ));
                }
                step = false;
            }
            let event = window.poll_event_timeout(100);
            if take_close_requested() || !window.is_valid() {
                break;
            }
            match event {
                Event::Key('q' | 'Q' | '\x1b')
                | Event::KeyPress {
                    keycode: 1,
                    pressed: true,
                    ..
                } => break,
                Event::Key(' ')
                | Event::KeyPress {
                    keycode: 0x4d,
                    pressed: true,
                    ..
                } => step = true,
                Event::KeyPress {
                    keycode: 0x47,
                    pressed: true,
                    ..
                } => {
                    avi.rewind(&session.begin()).unwrap();
                    step = true;
                }
                _ => {}
            }
        }
        session.cancel();
        drop(window);
    }
    #[no_mangle]
    extern "C" fn _start() -> ! {
        let pool = VideoFramePool::default();
        let mut session = PlaybackGenerations::new();
        let fds = fd_count();
        let base = heap_stats();
        clock();
        bench(&pool, &mut session);
        session.cancel();
        for label in ["bench", "visual"] {
            if label == "visual" {
                show(&pool, &mut session)
            }
            let after = heap_stats();
            assert_eq!(fds, fd_count());
            assert_eq!(pool.occupied(), 0);
            debug_log(&format!("[MEDIA-03B] cleanup {label} fds={fds} leases=0 live={} user={} backing={} high={} capacity={} allocs={} frees={} failed={}",after.live_allocation_count,after.requested_user_bytes,after.allocated_backing_bytes,after.high_water_allocated_bytes,after.heap_capacity,after.allocation_count-base.allocation_count,after.free_count-base.free_count,after.failed_allocation_count-base.failed_allocation_count));
            assert_eq!(base.live_allocation_count, after.live_allocation_count);
            assert_eq!(base.requested_user_bytes, after.requested_user_bytes);
            assert_eq!(base.failed_allocation_count, after.failed_allocation_count);
        }
        ProcessExit::exit(0)
    }
}
