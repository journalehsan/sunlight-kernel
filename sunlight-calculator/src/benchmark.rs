use super::*;
use core::fmt::{self, Write};
use sunlight_ipc::monotonic_millis;

struct Serial;
impl Write for Serial {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        debug_log(value);
        Ok(())
    }
}

pub(super) fn initialized(started: u64) {
    let elapsed = monotonic_millis() - started;
    let live = sunlight_libc::alloc::heap_stats().requested_user_bytes;
    let _ = writeln!(Serial, "[FONT05] init_ms={elapsed} catalog_live={live}");
}

pub(super) fn exercise(app: &mut CalcApp, canvas: &mut Canvas) {
    let theme = Theme::sunlight_dark();
    app.view(canvas, &theme);
    let start = monotonic_millis();
    for _ in 0..128 {
        app.view(canvas, &theme);
    }
    let redraw = monotonic_millis() - start;
    let start = monotonic_millis();
    for _ in 0..128 {
        app.update(Event::Key('0'));
        app.view(canvas, &theme);
    }
    let input = monotonic_millis() - start;
    let live = sunlight_libc::alloc::heap_stats().requested_user_bytes;
    let _ = writeln!(
        Serial,
        "[FONT05] redraw128_ms={redraw} input128_ms={input} live={live}"
    );
    #[cfg(feature = "advanced-text")]
    {
        let stats = app.fonts.borrow().stats();
        let _ = writeln!(Serial, "[FONT05] layout={:?} mask={:?}", stats.0, stats.1);
    }
}

pub(super) fn sample_rss() {
    let Ok(mut telemetry) = sunlight_telemetry::Telemetry::init() else {
        return;
    };
    for _ in 0..3 {
        let delay = sunlight_libc::time::Timespec {
            tv_sec: 1,
            tv_nsec: 150_000_000,
        };
        unsafe {
            sunlight_libc::time::nanosleep(&delay, core::ptr::null_mut());
        }
        if telemetry.poll() {
            let snapshot = telemetry.snapshot();
            if let Some(process) = snapshot.procs[..snapshot.proc_count]
                .iter()
                .find(|process| process.pid == sunlight_ipc::getpid() as u32)
            {
                let _ = writeln!(Serial, "[FONT05] rss_kib={}", process.mem_kb);
            }
        }
    }
}
