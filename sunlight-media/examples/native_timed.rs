//! Native timed MJPEG diagnostic; install a clip as /mnt/MAIN.AVI.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#[cfg(not(target_os = "none"))]
fn main() {}
#[cfg(target_os = "none")]
mod guest {
    use sunlight_media::{
        avi::AviDemuxer, generation::PlaybackGenerations, source::BufferedSource,
        video::VideoFramePool,
    };

    use sunlight_media::source::{MediaSource, NativeFile, SourceError};
    extern crate alloc;

    use alloc::{format, vec::Vec};
    use core::arch::x86_64::{_mm_lfence, _rdtsc};
    use core::fmt::{self, Write};
    use sunlight_ipc::{debug_log, monotonic_millis, ProcessExit};
    use sunlight_libc::{
        alloc::{heap_stats, SunlightAlloc},
        close, dup, Errno, Fd,
    };
    use sunlight_media::{
        timing::Timestamp,
        video_clock::{Decision, State, VideoClock},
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
        let _ = write!(line, "[M4] FAIL {info}");
        debug_log(core::str::from_utf8(&line.0[..line.1]).unwrap_or("[M4] FAIL"));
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
    struct Meter<'a>(&'a mut dyn MediaSource, &'a Stats);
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
            if self.1.reads.get() == 12 {
                inject_close("read");
            }
            self.1
                .ticks
                .set(self.1.ticks.get() + cycles().wrapping_sub(start));
            self.1.bytes.set(self.1.bytes.get() + count);
            self.1.reads.set(self.1.reads.get() + 1);
            Ok(count)
        }
        fn seek_absolute(&mut self, pos: u64) -> Result<(), SourceError> {
            self.1.seeks.set(self.1.seeks.get() + 1);
            let start = cycles();
            let result = self.0.seek_absolute(pos);
            self.1
                .ticks
                .set(self.1.ticks.get() + cycles().wrapping_sub(start));
            result
        }
    }

    fn inject_close(point: &str) {
        if option_env!("MEDIA_CLOSE") == Some(point) {
            sunlight_ui::app::request_close();
            debug_log(&format!("[M4] injected {point} {}", cycles()));
        }
    }

    fn now() -> u64 {
        monotonic_millis().checked_mul(1_000_000).unwrap()
    }

    fn play(pool: &VideoFramePool) {
        let startup = now();
        let stats = Stats::default();
        let mut session = PlaybackGenerations::new();
        let mut token = session.begin();
        let mode = option_env!("MEDIA_EXPERIMENT").unwrap_or("A");
        let null = matches!(mode, "C" | "D");
        let synthetic = mode == "E";
        let mut native = NativeFile::open(b"/mnt/MAIN.AVI", &token).unwrap();
        let mut bytes = Vec::new();
        let mut memory;
        let source: &mut dyn MediaSource = if matches!(mode, "B" | "D") {
            let size = usize::try_from(native.length().unwrap()).unwrap();
            assert!(size <= 512 * 1024);
            bytes.resize(size, 0);
            let mut offset = 0;
            while offset < size {
                let count = native.read(&mut bytes[offset..]).unwrap();
                assert!(count > 0);
                offset += count;
            }
            native.close().unwrap();
            memory = sunlight_media::source::MemorySource::new(&bytes);
            &mut memory
        } else {
            &mut native
        };
        let file = Meter(source, &stats);
        let mut avi = AviDemuxer::buffered(BufferedSource::new(file).unwrap(), &token).unwrap();
        let meta = avi.metadata();
        let first = Timestamp::new(avi.streams()[meta.selected].start.into(), meta.base);
        let mut window = Window::connect(WindowConfig {
            width: meta.width as _,
            height: meta.height as _,
            title: "Timed MJPEG",
            decoration: WindowDecoration::Normal,
        })
        .unwrap();
        let grace = window.set_close_grace(2000);
        let mut rows = Vec::with_capacity(1800);
        let mut waits = Vec::with_capacity(4096);
        let mut lost_waits = 0;
        let mut synthetic_index = 0;
        let prepared = if synthetic {
            let packet = avi.next_packet().unwrap().unwrap();
            Some(
                pool.decode_mjpeg(&packet)
                    .unwrap()
                    .publish(&mut session, |frame| frame)
                    .unwrap(),
            )
        } else {
            None
        };
        let invariant = {
            use core::arch::x86_64::__cpuid;
            __cpuid(0x80000000).eax >= 0x80000007 && __cpuid(0x80000007).edx & 256 != 0
        };
        debug_log(&format!(
            "[M4] mode {mode} invariant={invariant} grace={grace}"
        ));
        let mut omitted = 0u64;
        let mut generation = 1u64;
        let mut looping = false;
        let realtime = option_env!("MEDIA_REALTIME").is_some();
        let mut polls = [0u64; 3];
        let mut ticks = [0u64; 3];
        let mut blocked = [0u64; 3];
        let mut iterations = 0u64;
        let mut step = false;
        let mut held = None;
        let mut pending = None;
        let mut eof = false;
        let mut submitted = 0u64;
        let mut cancelled = 0u64;
        let mut last_poll = now();
        let mut anchor = now();
        let inspection = option_env!("HR03_INSPECT").map(|_| sunlight_ipc::monotonic_now_ns().unwrap());
        let origin = cycles();
        let mut clock = VideoClock::start(&token, Some(first), anchor).unwrap();
        debug_log(&format!(
            "[M4] start {} {} {} {} {} {} {} {}",
            meta.width,
            meta.height,
            meta.base.numerator(),
            meta.base.denominator(),
            anchor,
            origin,
            anchor - startup,
            realtime
        ));
        loop {
            iterations += 1;
            if take_close_requested() || !window.is_valid() {
                break;
            }
            let mut wait = 50;
            let active = clock.state() == State::Playing;
            if (active || step) && !eof && pending.is_none() {
                let begin = cycles();
                let io = stats.ticks.get();
                if synthetic {
                    if synthetic_index == u64::from(meta.declared_frames) {
                        eof = true;
                    } else {
                        let pts = Timestamp::new(first.ticks + synthetic_index as i64, meta.base);
                        pending = Some((
                            synthetic_index,
                            pts,
                            begin,
                            begin,
                            begin,
                            begin,
                            0,
                            false,
                            cycles(),
                        ));
                        synthetic_index += 1;
                    }
                } else if let Some(packet) = avi.next_packet().unwrap() {
                    let extracted = cycles();
                    let pts = packet.pts;
                    let index = packet.index;
                    let decode = cycles();
                    {
                        held = Some(pool.decode_mjpeg(&packet).unwrap());
                    }
                    let decoded = cycles();
                    if index == 12 {
                        inject_close("prepare");
                    }
                    let final_frame = avi.peek_size().unwrap().is_none();

                    pending = Some((
                        index,
                        pts,
                        begin,
                        extracted,
                        decode,
                        decoded,
                        stats.ticks.get() - io,
                        final_frame,
                        cycles(),
                    ));
                } else {
                    assert!(avi.next_packet().unwrap().is_none());
                    eof = true;
                    step = false;
                }
            }
            if take_close_requested() {
                break;
            }
            if let Some((index, pts, begin, extracted, decode, decoded, io, final_frame, ready)) =
                pending
            {
                let decision = clock.decide(&token, pts, now()).unwrap();
                match decision {
                    Decision::Wait(ns) => wait = ns.div_ceil(1_000_000).min(50),
                    Decision::Hold if !step => {}
                    Decision::Cancelled | Decision::Obsolete => break,
                    _ => {
                        let manual = step;
                        if step {
                            clock.step(pts).unwrap();
                            step = false;
                        }
                        let deadline = clock.deadline(pts).unwrap();
                        let mut published = 0;
                        let mut copied = 0;
                        let mut submit = 0;
                        let mut done = 0;
                        let mut reply = false;
                        let mut visible = 0;
                        if realtime && decision == Decision::Expired && !final_frame {
                            held = None;
                        } else {
                            let owned;
                            let frame = if let Some(frame) = prepared.as_ref() {
                                frame
                            } else {
                                owned = held
                                    .take()
                                    .unwrap()
                                    .publish(&mut session, |frame| frame)
                                    .unwrap();
                                assert_eq!(owned.pts(), Some(pts));
                                &owned
                            };
                            published = cycles();
                            if !null {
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
                            submit = now();
                            copied = cycles();
                            if !null {
                                reply = window.commit_observed(|| {
                                    visible = cycles();
                                    if index == 12 {
                                        inject_close("commit");
                                    }
                                });
                            }
                            done = cycles();
                            assert!(null || reply);
                            submitted += 1;
                            if submitted == 1 {
                                let _ = window.activate();
                            }
                            if manual {
                                debug_log(&format!("[M4] step {generation} {index}"))
                            }
                        }
                        if rows.len() < 1800 {
                            rows.push([
                                generation,
                                index,
                                pts.ticks as u64,
                                deadline,
                                begin,
                                extracted,
                                decode,
                                decoded,
                                io,
                                ready,
                                published,
                                copied,
                                submit,
                                done,
                                reply as u64,
                                manual as u64,
                                visible,
                            ]);
                        } else {
                            omitted += 1
                        }
                        pending = None;
                        if now() - last_poll < 40_000_000 {
                            continue;
                        }
                        wait = 1;
                    }
                }
            }

            if eof && active {
                let end = now();
                let observed = if synthetic {
                    synthetic_index
                } else {
                    avi.observed()
                };
                if clock.finish(observed, end).unwrap() {
                    let tsc = cycles();
                    if let Some(start) = inspection {
                        let elapsed = sunlight_ipc::monotonic_now_ns().unwrap().checked_sub(start);
                        debug_log(&format!("[M4] hr03 {} {elapsed:?}", end - anchor));
                    }
                    let heap = heap_stats();
                    debug_log(&format!(
                        "[M4] eof {generation} {} {end} {tsc} {} {} {} {} {}",
                        observed,
                        fd_count(),
                        pool.occupied(),
                        heap.live_allocation_count,
                        heap.requested_user_bytes,
                        heap.high_water_allocated_bytes
                    ));
                    if null {
                        break;
                    }
                    if looping {
                        generation += 1;
                        token = session.begin();
                        avi.rewind(&token).unwrap();
                        clock.next_loop(&token).unwrap();
                        eof = false;
                        continue;
                    }
                } else {
                    let next = Timestamp::new(
                        first.ticks.checked_add_unsigned(observed).unwrap(),
                        meta.base,
                    );
                    wait = (clock.deadline(next).unwrap() - end)
                        .div_ceil(1_000_000)
                        .min(50);
                }
            }
            let slot = match clock.state() {
                State::Playing => 0,
                State::Paused => 1,
                _ => 2,
            };
            polls[slot] += 1;
            let before = cycles();
            let mut snapshot = 0;
            let event = window.poll_event_observed(wait, || {
                snapshot = cycles();
                if submitted >= 12 && pending.is_some() && wait > 1 {
                    inject_close("wait");
                }
            });
            let returned = cycles();
            blocked[slot] += returned - before;
            last_poll = now();
            if waits.len() < 4096 {
                waits.push([
                    generation,
                    submitted,
                    slot as u64,
                    wait,
                    before,
                    snapshot,
                    returned,
                    last_poll,
                    matches!(event, Event::Tick) as u64,
                ]);
            } else {
                lost_waits += 1;
            }
            if take_close_requested() || !window.is_valid() {
                break;
            }
            match event {
                Event::Tick => ticks[slot] += 1,
                Event::Key('q' | 'Q' | '\x1b')
                | Event::KeyPress {
                    keycode: 1,
                    pressed: true,
                    ..
                } => break,
                Event::Key(' ') => {
                    match clock.state() {
                        State::Playing => clock.pause(last_poll).unwrap(),
                        State::Paused => clock.resume(last_poll).unwrap(),
                        _ => continue,
                    }
                    debug_log(&format!(
                        "[M4] {:?} {generation} {last_poll} {submitted}",
                        clock.state()
                    ));
                }
                Event::Key('l' | 'L') if !synthetic => {
                    looping = !looping;
                    debug_log(&format!("[M4] loop {looping}"))
                }
                Event::KeyPress {
                    keycode: 0x4d,
                    pressed: true,
                    ..
                } if clock.state() == State::Paused && !eof => step = true,
                Event::Key('r' | 'R')
                | Event::KeyPress {
                    keycode: 0x47,
                    pressed: true,
                    ..
                } if !synthetic => {
                    generation += 1;
                    token = session.begin();
                    cancelled += held.is_some() as u64;
                    held = None;
                    pending = None;
                    avi.rewind(&token).unwrap();
                    eof = false;
                    step = false;
                    anchor = now();
                    clock = VideoClock::start(&token, Some(first), anchor).unwrap();
                    debug_log(&format!("[M4] restart {generation} {anchor}"));
                }
                _ => {}
            }
        }
        clock.stop();
        session.cancel();
        cancelled += held.is_some() as u64;
        drop(held);
        drop(avi);
        debug_log(&format!(
            "[M4] stop {} {} {iterations} {submitted} {cancelled} {omitted} {:?} {:?} {:?} {} {}",
            now(),
            cycles(),
            polls,
            ticks,
            blocked,
            stats.reads.get(),
            stats.seeks.get()
        ));
        debug_log(&format!("[M4] export {} {lost_waits}", cycles()));
        for wait in waits {
            debug_log(&format!("[M4] w {wait:?}"))
        }
        for row in rows {
            debug_log(&format!("[M4] f {row:?}"))
        }
        debug_log(&format!("[M4] exported {}", cycles()));
        drop(window);
    }
    #[no_mangle]
    extern "C" fn _start() -> ! {
        let base = heap_stats();
        let fds = fd_count();
        let pool = VideoFramePool::default();
        play(&pool);
        assert_eq!(pool.occupied(), 0);
        drop(pool);
        let after = heap_stats();
        assert_eq!(fd_count(), fds);
        debug_log(&format!(
            "[M4] cleanup {fds} 0 {} {} {} {} {} {}",
            after.live_allocation_count,
            after.requested_user_bytes,
            after.high_water_allocated_bytes,
            after.allocation_count - base.allocation_count,
            after.free_count - base.free_count,
            after.failed_allocation_count - base.failed_allocation_count
        ));
        assert_eq!(base.live_allocation_count, after.live_allocation_count);
        assert_eq!(base.failed_allocation_count, after.failed_allocation_count);
        ProcessExit::exit(0)
    }
}
