#![no_std]
#![no_main]

extern crate alloc;
use alloc::format;
use sunlight_ipc::{debug_log, monotonic_now_ns, ProcessExit};
use sunlight_libc::{close, kill, pipe, read, spawn, waitpid, write, Fd};

#[global_allocator]
static ALLOC: sunlight_libc::alloc::SunlightAlloc = sunlight_libc::alloc::SunlightAlloc;

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    debug_log(&format!("HR FAIL {info}"));
    ProcessExit::exit(1)
}

#[no_mangle]
extern "C" fn _start() -> ! {
    if option_env!("HR_CHILD").is_some() {
        let mut previous = monotonic_now_ns().unwrap();
        assert_eq!(write(Fd(1), &previous.to_le_bytes()).unwrap(), 8);
        for _ in 0..1_000_000 {
            let current = monotonic_now_ns().unwrap();
            assert!(current >= previous);
            previous = current;
        }
        ProcessExit::exit(2)
    }
    let (input, output) = pipe().unwrap();
    let pid = spawn(b"/mnt/CHILD.ELF", &[], Some(output)).unwrap();
    close(output).unwrap();
    let mut bytes = [0; 8];
    assert_eq!(read(input, &mut bytes).unwrap(), 8);
    let mut last = u64::from_le_bytes(bytes);
    for _ in 0..256 {
        let current = monotonic_now_ns().unwrap();
        assert!(current >= last);
        last = current;
    }
    kill(pid, 9).unwrap();
    assert_eq!(waitpid(pid).unwrap(), 137);
    assert!(monotonic_now_ns().unwrap() >= last);
    debug_log(&format!("HR done terminated {pid}"));
    ProcessExit::exit(0)
}
