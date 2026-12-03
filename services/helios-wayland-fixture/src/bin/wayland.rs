#![no_std]
#![no_main]

extern crate alloc;
#[path = "../desktop.rs"]
mod desktop;
#[path = "../protocol.rs"]
mod protocol;

use protocol::{log, serve, Descriptor};
use sunlight_ipc::{debug_log, ProcessExit, SunlightSyscall};
use sunlight_libc::{env, getuid, stat, sys};

core::arch::global_asm!(".global _start", "_start:", "mov rax, [rsp]",
    "lea rdi, [rsp + rax * 8 + 16]", "and rsp, -16", "call wayland_start", "ud2");

#[no_mangle]
pub extern "C" fn wayland_start(envp: *const *const u8) -> ! {
    env::init(envp);
    let Some((directory, display)) = env::getenv(b"XDG_RUNTIME_DIR").zip(env::getenv(b"WAYLAND_DISPLAY")) else {
        debug_log("[WAYLAND] missing session environment\n");
        ProcessExit::exit(1)
    };
    if !stat(directory.as_bytes()).is_ok_and(|metadata| metadata.uid as u64 == getuid() && metadata.mode & 0o7777 == 0o700) {
        debug_log("[WAYLAND] invalid runtime directory\n");
        ProcessExit::exit(1)
    }
    let name = alloc::format!("{directory}/{display}");
    let listener = unsafe { sys::syscall3(SunlightSyscall::NativeUnixListen as u64,
        name.as_ptr() as u64, name.len() as u64, getuid()) } as i64;
    if listener < 0 {
        log(format_args!("[WAYLAND] listen failed errno={}\n", -listener));
        ProcessExit::exit(1)
    }
    let listener = Descriptor(listener as i32);
    use sunlight_ipc::{ipc_call_timeout, nameserver_lookup, IpcMsg, SessionMsg, SESSION_ENDPOINT};
    if !nameserver_lookup(SESSION_ENDPOINT).is_some_and(|endpoint|
        ipc_call_timeout(endpoint, IpcMsg::with_label(SessionMsg::WAYLAND_READY), 5000)
            .is_ok_and(|reply| reply.label == SessionMsg::REPLY)) {
        debug_log("[WAYLAND] sessiond did not acknowledge listener\n");
        ProcessExit::exit(1)
    }
    log(format_args!("[WAYLAND] ready {name}\n"));
    loop {
        let accepted = unsafe { sys::syscall1(SunlightSyscall::NativeUnixAccept as u64, listener.0 as u64) } as i64;
        if accepted == -11 {
            let mut wait = [sunlight_libc::PollFd { fd: listener.0, events: 1, revents: 0 }];
            if sunlight_libc::poll(&mut wait, -1).is_err() { ProcessExit::exit(1); }
        } else if accepted >= 0 {
            debug_log("[WAYLAND] client accepted\n");
            if let Err(reason) = serve(&Descriptor(accepted as i32), false) {
                log(format_args!("[WAYLAND] disconnect: {reason}\n"));
            }
        } else { ProcessExit::exit(1) }
    }
}
