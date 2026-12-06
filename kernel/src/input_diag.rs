//! Bounded, opt-in capture of pointer diagnostics for the trusted TTY viewer.
use core::fmt::{self, Write};
use core::sync::atomic::{AtomicU8, Ordering};
use sunlight_ipc::input_diag::{Capture, Line, Source, Status};

const USB: u8 = 1;
const AUX: u8 = 2;
const AUTOMATIC: u8 = 4;
const SERIAL: u8 = 8;
const AUTO_FREEZE_MS: u64 = 30_000;

static MODE: AtomicU8 = AtomicU8::new(0);
static CAPTURE: spin::Mutex<Capture<2048>> = spin::Mutex::new(Capture::new());

pub fn configure(cmdline: &str) {
    if option_env!("SUNLIGHT_INPUT_DIAGNOSTICS") != Some("1") {
        return;
    }
    let mut mode = 0;
    for option in cmdline.split_ascii_whitespace() {
        match option {
            "input_diag=usb" => mode |= USB,
            "input_diag=aux" => mode |= AUX,
            "input_diag=both" => mode |= USB | AUX,
            "input_diag=auto" => mode |= USB | AUX | AUTOMATIC,
            "input_diag_serial=1" => mode |= SERIAL,
            _ => {}
        }
    }
    if mode & (USB | AUX) != 0 {
        CAPTURE.lock().start(crate::timekeeping::monotonic_ms());
        MODE.store(mode, Ordering::Release);
    }
}

pub fn enabled(source: Source) -> bool {
    let mask = match source {
        Source::Usb => USB,
        Source::Aux => AUX,
        _ => USB | AUX,
    };
    MODE.load(Ordering::Acquire) & mask != 0
}

pub fn record(source: Source, args: fmt::Arguments<'_>) {
    if !enabled(source) {
        return;
    }
    let mut text = Line::new();
    let _ = text.write_fmt(args);
    let accepted = {
        let mut capture = CAPTURE.lock();
        let time = crate::timekeeping::monotonic_ms();
        if MODE.load(Ordering::Relaxed) & AUTOMATIC != 0 && time >= AUTO_FREEZE_MS {
            capture.freeze(time);
        }
        capture.push(time, source, text.as_str())
    };
    if accepted && MODE.load(Ordering::Relaxed) & SERIAL != 0 {
        crate::serial_println!("{}", text.as_str().trim_end());
    }
}

pub fn manage(operation: u64) -> Status {
    let mode = MODE.load(Ordering::Acquire);
    if mode == 0 {
        return Status::default();
    }
    let auto = mode & AUTOMATIC != 0;
    let mut capture = CAPTURE.lock();
    let time = crate::timekeeping::monotonic_ms();
    if auto && time >= AUTO_FREEZE_MS {
        capture.freeze(time);
    }
    use sunlight_ipc::input_diag::{FREEZE, MARK, START};
    match operation {
        START if !auto => capture.start(time),
        MARK => {
            capture.push(time, Source::Marker, "OPERATOR MARK");
        }
        FREEZE => capture.freeze(time),
        _ => {}
    }
    capture.status(auto)
}

pub fn read(index: u64, output: &mut Line) -> bool {
    let capture = CAPTURE.lock();
    if let Some(record) = capture.frozen_record(index) {
        let _ = write!(
            output,
            "#{} {}ms {}",
            record.sequence,
            record.millis,
            record.text()
        );
        true
    } else {
        false
    }
}
