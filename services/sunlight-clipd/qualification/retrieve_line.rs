#![no_std]
#![no_main]

mod extra;

const TEXT_LINE: &str = "clip02 Latin فارسی العربية Cafe\u{301} 😀";

#[no_mangle]
pub extern "C" fn _start() -> ! {
    extra::verify("verify-line", TEXT_LINE)
}
