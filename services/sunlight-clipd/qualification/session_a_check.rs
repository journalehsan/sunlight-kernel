#![no_std]
#![no_main]

mod session_fixture;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    session_fixture::run_a_check()
}
