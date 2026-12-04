#![no_std]
#![no_main]

mod probe;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    probe::run(false)
}
