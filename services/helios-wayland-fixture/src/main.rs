#![no_std]
#![no_main]

mod desktop;
mod protocol;
use protocol::{log, serve, Descriptor};
use sunlight_ipc::{debug_log, process_yield, ProcessExit, SunlightSyscall};
use sunlight_libc::sys;

#[no_mangle]
pub extern "C" fn _start() -> ! {
    let name = b"/sunlight/native-unix/wayland-fixture";
    let listener = unsafe {
        sys::syscall3(
            SunlightSyscall::NativeUnixListen as u64,
            name.as_ptr() as u64,
            name.len() as u64,
            0,
        )
    } as i64;
    if listener < 0 {
        debug_log("[WL-FIXTURE] FAIL listen\n");
        ProcessExit::exit(1);
    }
    let listener = Descriptor(listener as i32);
    debug_log("[WL-FIXTURE] listener registered\n");
    let result = loop {
        let accepted =
            unsafe { sys::syscall1(SunlightSyscall::NativeUnixAccept as u64, listener.0 as u64) }
                as i64;
        if accepted == -11 {
            process_yield();
        } else if accepted >= 0 {
            let stream = Descriptor(accepted as i32);
            debug_log("[WL-FIXTURE] client accepted\n");
            break serve(&stream, true);
        } else {
            break Err("accept");
        }
    };
    drop(listener);
    match result {
        Ok(()) => debug_log("[WL-FIXTURE] complete after disconnect\n"),
        Err(error) => log(format_args!("[WL-FIXTURE] FAIL {error}\n")),
    }
    ProcessExit::exit(i32::from(result.is_err()))
}
