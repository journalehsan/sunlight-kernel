#![no_std]
#![no_main]

mod extra;

/// Single-line token covering Latin, Persian, Arabic, mixed direction, a
/// combining mark and an emoji. TextInput is single-line, so this is the
/// payload that may be inserted into Run's Open field.
const TEXT_LINE: &str = "clip02 Latin فارسی العربية Cafe\u{301} 😀";

#[no_mangle]
pub extern "C" fn _start() -> ! {
    extra::publish("line", TEXT_LINE, false)
}
