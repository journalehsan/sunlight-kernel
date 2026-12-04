//! SUNLIGHT-CLIPBOARD-03 session-termination helper.
//!
//! Terminates the login shell of a target account session so the session
//! broker observes the participant gone and revokes the session. This exists
//! because the current TTY `exit` builtin returns the frontend to the login
//! prompt without terminating the shell process, so typing `exit` does not
//! actually end the session. The fixture uses this to drive a real session
//! termination and observe clipd reclaim the session's clipboard state.
//!
//! Usage: `clip-session-kill <pid>`. Sends SIGTERM (15).
#![no_std]
#![no_main]

use sunlight_ipc::{debug_log, ProcessExit};

fn parse_pid(argc: u64, argv: *const *const u8) -> u64 {
    if argc < 2 || argv.is_null() {
        return 0;
    }
    let ptr = unsafe { *argv.add(1) };
    if ptr.is_null() {
        return 0;
    }
    let mut pid = 0u64;
    let mut index = 0usize;
    loop {
        let byte = unsafe { *ptr.add(index) };
        if byte == 0 {
            break;
        }
        if byte.is_ascii_digit() {
            pid = pid
                .saturating_mul(10)
                .saturating_add(u64::from(byte - b'0'));
        }
        index += 1;
    }
    pid
}

#[no_mangle]
pub extern "C" fn _start(argc: u64, argv: *const *const u8) -> ! {
    let pid = parse_pid(argc, argv);
    let mut line = heapless::String::<96>::new();
    use core::fmt::Write;
    let _ = write!(&mut line, "[CLIP03] KILL pid={pid} ");
    let ok = pid != 0 && sunlight_libc::kill(pid, 15).is_ok();
    let _ = line.push_str(if ok { "PASS" } else { "FAIL" });
    debug_log(&line);
    ProcessExit::exit(if ok { 0 } else { 1 })
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    debug_log("[CLIP03] KILL PANIC\n");
    ProcessExit::exit(1)
}
