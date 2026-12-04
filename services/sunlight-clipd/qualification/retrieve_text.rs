#![no_std]
#![no_main]

mod extra;

const TEXT: &str = "clip01 Latin فارسی العربية Cafe\u{301} 😀\nsecond line";

#[no_mangle]
pub extern "C" fn _start() -> ! {
    extra::verify("verify-text", TEXT)
}
