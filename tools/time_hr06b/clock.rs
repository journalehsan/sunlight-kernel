#![no_std]
#![no_main]
extern crate alloc;
mod cadence;
mod legacy;
mod timing;
#[cfg(feature = "wait-trace")]
mod trace;
mod traffic;
use timing::Samples;

use alloc::{format, string::String};
use cadence::Cadence;
use core::fmt::Write;
use sunlight_ipc::*;
use sunlight_tz::client::TzClient;
use sunlight_ui::{
    app::{take_close_requested, Window, WindowConfig, WindowDecoration},
    widgets::solar_clock::draw_deadline_face,
    Event, Rect, Theme,
};

#[global_allocator]
static ALLOC: sunlight_libc::alloc::SunlightAlloc = sunlight_libc::alloc::SunlightAlloc;
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    debug_log(&format!("HR06B panic {info}"));
    ProcessExit::exit(1)
}

const REGISTER: u64 = 0x485206b0;
const WAIT: u64 = REGISTER + 1;
const HELLO: u64 = WAIT + 1;
const READY: u64 = HELLO + 1;
const SECOND: u64 = 1_000_000_000;

extern "C" fn relay(arg: *mut u8) -> *mut u8 {
    let sink = CapabilityToken(arg as u64);
    if ipc_call(sink, IpcMsg::with_label(HELLO)).label == HELLO {
        if let Some(display) = nameserver_lookup("display_server") {
            loop {
                let ready = ipc_call(display, IpcMsg::with_label(WAIT));
                let valid = ready.label == WAIT && ready.words[0] == 1;
                let reply = ipc_call(
                    sink,
                    IpcMsg::with_label(READY)
                        .word(0, valid as u64)
                        .word(1, ready.words[1])
                        .word(2, monotonic_now_ns().unwrap()),
                );
                if !valid || reply.label != READY {
                    break;
                }
            }
        } else {
            ipc_call(sink, IpcMsg::with_label(READY));
        }
    }
    core::ptr::null_mut()
}

#[derive(Default)]
struct Civil {
    anchor: Option<(u64, u64)>,
    refresh: u64,
    caption: String,
    digits: String,
    render: Samples,
    copy: Samples,
    submit: Samples,
}

impl Civil {
    fn day_ns(&self, now: u64) -> u64 {
        self.anchor.map_or(0, |(t, local)| {
            (local + now.saturating_sub(t)) % (86400 * SECOND)
        })
    }
    fn sample(&mut self, now: u64) {
        let previous_sample = self.refresh.saturating_sub(SECOND);
        if now < self.refresh && self.day_ns(now) >= self.day_ns(previous_sample) {
            return;
        }
        self.refresh = now.saturating_add(SECOND);
        self.caption.clear();
        if let Ok(client) = TzClient::connect() {
            if let Ok(t) = client.get_local_time() {
                use sunlight_libc::time::{clock_gettime, Timespec, CLOCK_REALTIME};
                let mut utc = Timespec {
                    tv_sec: 0,
                    tv_nsec: 0,
                };
                let sampled = unsafe { clock_gettime(CLOCK_REALTIME, &mut utc) } == 0;
                let stamp = monotonic_now_ns().unwrap();
                let local =
                    (u64::from(t.hour) * 3600 + u64::from(t.minute) * 60 + u64::from(t.second))
                        * SECOND;
                // Only attach a fractional UTC sample to a matching civil
                // second. A timezone call can straddle a second boundary.
                if sampled
                    && (utc.tv_sec + t.utc_offset_secs).rem_euclid(86400) as u64 == local / SECOND
                {
                    self.anchor = Some((stamp, local + utc.tv_nsec as u64));
                } else if self.anchor.is_none() || self.day_ns(stamp) / SECOND != local / SECOND {
                    self.anchor = Some((stamp, local));
                }
                let zone = client.get_zone().ok();
                let _ = write!(
                    self.caption,
                    "{:04}-{:02}-{:02}   {}",
                    t.year,
                    t.month,
                    t.day,
                    zone.as_ref().map_or(t.abbr_str(), |z| z.id_str())
                );
                return;
            }
        }
        self.anchor = None;
        self.caption.push_str("Local time unavailable");
    }
    fn paint(&mut self, canvas: &mut sunlight_ui::Canvas, info: Option<u64>) {
        self.sample(monotonic_now_ns().unwrap());
        let ns = self.day_ns(monotonic_now_ns().unwrap());
        let (width, height) = (canvas.width, canvas.height);
        let side = width.saturating_sub(32).min(height.saturating_sub(96));
        let y = (height.saturating_sub(side + 68) / 2) as i32;
        let face = Rect::new(((width - side) / 2) as i32, y, side, side);
        let start = monotonic_now_ns().unwrap();
        let theme = Theme::sunlight_dark();
        canvas.fill_rect(Rect::new(0, 0, width, height), theme.bg);
        if self.anchor.is_some() {
            draw_deadline_face(canvas, face, &theme, ns);
            self.digits.clear();
            let sec = ns / SECOND;
            let _ = write!(
                self.digits,
                "{:02}:{:02}:{:02}",
                sec / 3600,
                sec / 60 % 60,
                sec % 60
            );
            canvas.draw_text_centered(
                Rect::new(0, y + side as i32, width, 24),
                &self.digits,
                theme.text,
            );
        }
        canvas.draw_text_centered(
            Rect::new(0, y + side as i32 + 26, width, 20),
            &self.caption,
            theme.text_dim,
        );
        if let Some(n) = info {
            self.digits.clear();
            let _ = write!(self.digits, "Skipped intervals {n}");
            canvas.draw_text_centered(
                Rect::new(0, y + side as i32 + 47, width, 18),
                &self.digits,
                theme.text_dim,
            );
        }
        self.render.record(monotonic_now_ns().unwrap() - start);
    }
    fn draw(&mut self, w: &mut Window, info: Option<u64>) -> bool {
        self.paint(&mut w.canvas(), info);
        let painted = monotonic_now_ns().unwrap();
        let mut copied = painted;
        let ack = w.commit_observed(|| copied = monotonic_now_ns().unwrap());
        self.copy.record(copied - painted);
        self.submit.record(monotonic_now_ns().unwrap() - copied);
        ack
    }
}

extern "C" fn restore(arg: *mut u8) -> *mut u8 {
    // Diagnostic controller uses the shell's ordinary activation request.
    if sleep_until_ns(monotonic_now_ns().unwrap() + 6 * SECOND).is_ok() {
        if let Some(display) = nameserver_lookup("display_server") {
            let r = ipc_call(
                display,
                IpcMsg::with_label(sgp::SgpMsg::ACTIVATE_WINDOW).word(0, arg as u64),
            );
            debug_log(&format!("HR06B restore ack={}\n", r.words[0]));
        }
    }
    core::ptr::null_mut()
}

extern "C" fn load(_: *mut u8) -> *mut u8 {
    let end = monotonic_now_ns().unwrap() + 5 * SECOND;
    let mut value = 1u64;
    while monotonic_now_ns().unwrap() < end {
        for _ in 0..8192 {
            value = core::hint::black_box(value.rotate_left(17).wrapping_add(251));
        }
    }
    core::ptr::null_mut()
}

fn settle(h: sunlight_libc::thread::JoinHandle) -> bool {
    let end = monotonic_now_ns().unwrap() + 2 * SECOND;
    loop {
        // Same address-space quiescence check used by native pthread_join.
        match unsafe { sunlight_libc::sys::syscall1(156, h.tid.into()) } {
            1 => break,
            0 => {
                let t = monotonic_now_ns().unwrap();
                if t >= end || sleep_until_ns(t + 1_000_000).is_err() {
                    return false;
                }
            }
            _ => return false,
        }
    }
    let stack = sunlight_libc::mman::munmap(h.stack_base, h.stack_size);
    let tls = sunlight_libc::mman::munmap(h.tls_base, h.tls_size);
    stack.is_ok() && tls.is_ok()
}

fn run(mut w: Window, mode: &str, workload: &str) -> bool {
    if !w.set_close_grace(6000) {
        return false;
    }
    let rate = match mode {
        "static" | "far" => 0,
        "1" => 1,
        "24" => 24,
        "60" => 60,
        "ntsc" => 24000,
        _ => 30,
    };
    let legacy = matches!(workload, "legacy" | "legacyrestore");
    if legacy {
        let controller = if workload == "legacyrestore" {
            let Ok(h) = (unsafe {
                sunlight_libc::thread::spawn_with_stack(
                    restore,
                    w.id() as *mut u8,
                    128 * 1024,
                    false,
                )
            }) else {
                return false;
            };
            Some(h)
        } else {
            None
        };
        return legacy::run(w, mode, rate) && controller.is_none_or(settle);
    }
    let initial_rate = rate;
    let mut civil = Civil::default();
    if !civil.draw(&mut w, None) {
        return false;
    }
    let ep = endpoint_create();
    if ep.0 == 0 || ep.0 == u64::MAX {
        return false;
    }
    let worker;
    let mut success;
    let send = endpoint_bind(ep.0);
    if send.0 == 0 || send.0 == u64::MAX {
        endpoint_destroy(ep);
        return false;
    }
    {
        let Ok(handle) = (unsafe {
            sunlight_libc::thread::spawn_with_stack(relay, send.0 as *mut u8, 128 * 1024, false)
        }) else {
            endpoint_destroy(ep);
            return false;
        };
        let registered = nameserver_lookup("display_server")
            .and_then(|d| {
                ipc_call_timeout(
                    d,
                    IpcMsg::with_label(REGISTER)
                        .word(0, w.id())
                        .word(1, handle.tid.into()),
                    2000,
                )
                .ok()
            })
            .is_some_and(|r| r.label == REGISTER);
        success = ipc_recv_result(ep).is_ok_and(|msg| {
            let valid = registered && msg.label == HELLO && msg.badge == u64::from(handle.tid);
            ipc_reply_result(IpcMsg::with_label(if valid { HELLO } else { 0 })).is_ok() && valid
        });
        worker = handle;
    }
    debug_log(&format!(
        "HR06B start mode={mode} legacy={legacy} registered={success}\n"
    ));
    let mut rate = initial_rate;
    let mut previous = 30;
    let mut visible = true;
    let mut info = false;
    let mut dirty = false;
    let mut skipped = 0;
    let cadence = |rate, civil: &Civil| {
        let now = monotonic_now_ns().unwrap();
        let epoch = if rate == 1 {
            now.saturating_sub(civil.day_ns(now) % SECOND)
        } else {
            now
        };
        (rate != 0).then(|| Cadence::new(epoch, rate, if rate == 24000 { 1001 } else { 1 }))
    };
    let peer = if matches!(workload, "stop" | "burst") {
        let h = traffic::start(send, workload == "burst");
        success &= h.is_some();
        h
    } else {
        None
    };
    let controller = if matches!(workload, "restore" | "load") {
        let handle = unsafe {
            sunlight_libc::thread::spawn_with_stack(
                if workload == "load" { load } else { restore },
                w.id() as *mut u8,
                128 * 1024,
                false,
            )
        }
        .ok();
        success &= handle.is_some();
        handle
    } else {
        None
    };
    let mut frames = if mode == "far" {
        Some(Cadence::new(monotonic_now_ns().unwrap(), 1, 60))
    } else {
        cadence(rate, &civil)
    };
    let mut messages = 0;
    let mut pointer = 0;
    let mut keyboard = 0;
    let mut focus = 0;
    let mut receives = 0;
    let mut wakes = 0;
    let mut deadlines = 0;
    let began = monotonic_now_ns().unwrap();
    let mut final_phase = 0;
    let mut overshoot = Samples::default();
    let mut intervals = Samples::default();
    let mut latency = Samples::default();
    let mut last = None;
    let mut loops = 0u64;
    let mut renders = 1u64;
    let mut callbacks = 0u64;
    let mut ticks = 0u64;
    #[cfg(feature = "wait-trace")]
    let mut trace = trace::Waits::new();
    let mut input_cost = Samples::default();
    let mut peer_latency = Samples::default();
    'app: while success {
        loops += 1;
        let now = monotonic_now_ns().unwrap();
        let planned = frames.as_ref().map(Cadence::deadline);
        if let Some(lost) = frames.as_mut().and_then(|f| f.advance(now)) {
            overshoot.record(now - planned.unwrap());
            final_phase = frames
                .as_ref()
                .map_or(0, |f| now.saturating_sub(f.last_deadline()));
            if let Some(prior) = last.replace(now) {
                intervals.record(now - prior);
            }
            skipped += lost;
            callbacks += 1;
            dirty = true;
        }
        if dirty && visible {
            if !civil.draw(&mut w, info.then_some(skipped)) {
                success = false;
                break;
            }
            renders += 1;
            dirty = false;
        }
        let events = {
            receives += 1;
            deadlines += u64::from(frames.is_some());
            let wake = sunlight_ui::deadline::wait(ep, frames.as_ref().map(Cadence::deadline));
            #[cfg(feature = "wait-trace")]
            if frames.is_some() {
                trace.observe();
            }
            let m = match wake {
                Ok(Some(m)) => m,
                Ok(None) => continue,
                Err(err) => {
                    debug_log(&format!("HR06B wait failed {err:?}\n"));
                    success = false;
                    break;
                }
            };
            wakes += 1;
            if peer.as_ref().is_some_and(|h| u64::from(h.tid) == m.badge) {
                let id = m.words[0];
                let stamp = m.words[1];
                let delivered = monotonic_now_ns().unwrap();
                let stop = m.label == traffic::STOP && id == u64::MAX;
                let valid = m.cap_count == 1
                    && m.caps[0] == send
                    && (stop || (m.label == traffic::MSG && id == messages));
                if stop && valid {
                    debug_log(&format!(
                        "HR06-TX v=1 id={id} stamp={stamp} stage=delivered\n"
                    ));
                }
                let ok = ipc_reply_result(
                    IpcMsg::with_label(if valid { traffic::MSG } else { 0 }).word(0, id),
                )
                .is_ok();
                if !valid || !ok {
                    success = false;
                    break;
                }
                peer_latency.record(delivered.saturating_sub(stamp));
                if stop {
                    break;
                }
                messages += 1;
                continue;
            }
            let valid = m.label == READY && u64::from(worker.tid) == m.badge;
            let replied =
                ipc_reply_result(IpcMsg::with_label(if valid { READY } else { 0 })).is_ok();
            if !replied || !valid {
                success = false;
                break;
            }
            if m.words[0] == 0 {
                w.poll_window_snapshot();
                success = !w.is_valid();
                break;
            }
            latency.record(monotonic_now_ns().unwrap().saturating_sub(m.words[2]));
            let shown = m.words[1] != 0;
            if shown != visible {
                debug_log(&format!("HR06B visible={shown}\n"));
                visible = shown;
                civil.refresh = 0;
                dirty = shown;
                frames = if shown { cadence(rate, &civil) } else { None };
            }
            let start = monotonic_now_ns().unwrap();
            let decoded = w.diagnostic_input();
            input_cost.record(monotonic_now_ns().unwrap() - start);
            decoded
        };
        if !w.is_valid() || take_close_requested() {
            break;
        }
        if let Some(resize) = w.take_window_event() {
            debug_log(&format!("HR06B {resize:?}\n"));
            dirty = true;
        }

        for e in [Some(events.0), events.1].into_iter().flatten() {
            pointer += u64::from(e.pos().is_some());
            keyboard += u64::from(matches!(e, Event::Key(_) | Event::KeyPress { .. }));
            focus += u64::from(matches!(e, Event::FocusChanged { .. }));
            match e {
                Event::Key('q' | 'Q' | '\x1b')
                | Event::KeyPress {
                    keycode: 1,
                    pressed: true,
                    ..
                } => break 'app,
                Event::Key('d' | 'D') => {
                    info = !info;
                    dirty = true;
                }
                Event::Key(key @ ('1' | '3' | '6' | ' ')) => {
                    rate = match key {
                        '1' => 1,
                        '3' => 30,
                        '6' => 60,
                        _ if rate == 0 => previous,
                        _ => {
                            previous = rate;
                            0
                        }
                    };
                    frames = if visible { cadence(rate, &civil) } else { None };
                    dirty = true;
                }
                Event::Tick => ticks += 1,
                _ => {}
            }
        }
    }
    debug_log(&format!("HR06B closing elapsed={} messages={messages} pointer={pointer} keyboard={keyboard} focus={focus} waits={receives} message_wakes={wakes} timed_calls={deadlines} final_phase_ns={final_phase}\n",monotonic_now_ns().unwrap()-began));
    drop(w);
    let destroyed = endpoint_destroy(ep);
    #[cfg(feature = "wait-trace")]
    {
        success &= trace.finish(ep);
    }
    let settled = controller.is_none_or(settle)
        & settle(worker)
        & peer.is_none_or(|h| settle(h) && traffic::completed());
    for (name, samples) in [
        ("overshoot", &mut overshoot),
        ("interval", &mut intervals),
        ("render", &mut civil.render),
        ("copy", &mut civil.copy),
        ("submit", &mut civil.submit),
        ("relay", &mut latency),
        ("input", &mut input_cost),
        ("peer", &mut peer_latency),
    ] {
        samples.report(name);
    }
    debug_log(&format!("HR06B loops={loops} ticks={ticks} callbacks={callbacks} frames={renders} skipped={skipped} endpoint={destroyed} joined={settled}\n"));
    success && destroyed && settled
}

#[no_mangle]
extern "C" fn _start(argc: u64, argv: *const *const u8) -> ! {
    let mut args = [""; 3];
    unsafe { sunlight_libc::crt0::collect_utf8_args(argc, argv, &mut args, 64) };
    let before = sunlight_libc::alloc::heap_stats();
    let ok = Window::connect(WindowConfig {
        width: 420,
        height: 448,
        title: "Sunlight Clock",
        decoration: WindowDecoration::Normal,
    })
    .is_some_and(|w| run(w, args[1], args[2]));
    let after = sunlight_libc::alloc::heap_stats();
    debug_log(&format!("HR06B heap alloc={} free={} live_before={} live_after={} bytes_before={} bytes_after={} failed={}\n",
        after.allocation_count-before.allocation_count,after.free_count-before.free_count,before.live_allocation_count,after.live_allocation_count,
        before.requested_user_bytes,after.requested_user_bytes,after.failed_allocation_count-before.failed_allocation_count));
    ProcessExit::exit(if ok { 0 } else { 1 })
}
