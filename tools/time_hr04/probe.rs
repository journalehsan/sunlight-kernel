#![no_std]
#![no_main]
extern crate alloc;
mod qualification;
#[path = "../time_hr05a/native.rs"]
mod event;
#[path = "../time_hr05b/native.rs"]
mod deadline_event;
#[path = "../time_hr05c/native.rs"]
mod supervision;
#[path = "../time_hr05d/native.rs"]
mod production_event;
use alloc::{format, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering::SeqCst};
use sunlight_ipc::*;
use sunlight_libc::{
    sys::syscall3,
    time::{nanosleep, Timespec},
};
#[global_allocator]
static ALLOC: sunlight_libc::alloc::SunlightAlloc = sunlight_libc::alloc::SunlightAlloc;
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    debug_log(&format!("HR FAIL {info}"));
    ProcessExit::exit(1)
}
fn now() -> u64 {
    monotonic_now_ns().unwrap()
}

use sunlight_libc::{kill, spawn, thread, waitpid};
fn ctl(op: u64) -> u64 {
    unsafe { syscall3(0x48520a, op, 0, 0) }
}
fn legacy(ns: u64) {
    assert_eq!(
        unsafe {
            nanosleep(
                &Timespec {
                    tv_sec: 0,
                    tv_nsec: ns as i64,
                },
                core::ptr::null_mut(),
            )
        },
        0
    )
}
fn samples(diag: bool) {
    assert_eq!(sleep_until_ns(u64::MAX), Err(SleepError::Overflow));
    assert_eq!(sleep_for_ns(i64::MAX as u64), Err(SleepError::Overflow));
    sleep_until_ns(0).unwrap();
    sleep_for_ns(0).unwrap();
    let endpoint = endpoint_create();
    assert!(matches!(
        ipc_recv_timeout_result(endpoint, 5),
        Err(IpcError::DeadlineExpired)
    ));
    assert_eq!(unsafe { syscall3(159, 0, 0, 5) }, 0);
    for index in 0..5 {
        for us in [
            100, 250, 500, 1000, 2000, 5000, 10000, 16667, 33333, 41667, 100000, 1000000,
        ] {
            let start = now();
            let end = start + us * 1000;
            sleep_until_ns(end).unwrap();
            let returned = now();
            let trace = if diag {
                [ctl(87), ctl(88), ctl(89), ctl(90)]
            } else {
                [0; 4]
            };
            debug_log(&format!(
                "HR wait {index} {us} {start} {end} {} {} {} {} {returned}",
                trace[0], trace[1], trace[2], trace[3]
            ));
            assert!(returned >= end);
        }
    }
}
fn drift() {
    for (rate, scale) in [
        (60, 1),
        (24, 1),
        (25, 1),
        (30, 1),
        (24000, 1001),
        (30000, 1001),
    ] {
        for mode in 0..3 {
            let frames = if rate == 60 { 120 } else { 12 };
            let mut times = Vec::with_capacity(frames);
            let step = 1000000000u64 * scale / rate;
            let epoch = now();
            for index in 1..=frames {
                let target = epoch + index as u64 * 1000000000 * scale / rate;
                let start = now();
                match mode {
                    0 => legacy(step),
                    1 => sleep_for_ns(step).unwrap(),
                    _ => sleep_until_ns(target).unwrap(),
                }
                let returned = now();
                if mode != 0 {
                    assert!(returned >= if mode == 1 { start + step } else { target })
                }
                times.push((start, returned));
            }
            for (index, (start, returned)) in times.into_iter().enumerate() {
                debug_log(&format!(
                    "HR frame {rate} {scale} {mode} {index} {epoch} {start} {returned}"
                ))
            }
        }
    }
}
static DONE: AtomicU64 = AtomicU64::new(0);
static END: AtomicU64 = AtomicU64::new(0);
extern "C" fn worker(arg: *mut u8) -> *mut u8 {
    let target = END.load(SeqCst) + arg as u64;
    sleep_until_ns(target).unwrap();
    assert!(now() >= target);
    sleep_for_ns(1000000).unwrap();
    DONE.fetch_add(1, SeqCst);
    arg
}
fn wait_count(count: u64) {
    let limit = now() + 8000000000;
    while ctl(91) != count {
        assert!(now() < limit, "occupancy {} expected {count}", ctl(91));
        legacy(1000000)
    }
}
fn batch(count: u64, offset: u64, fault: u64) {
    DONE.store(0, SeqCst);
    END.store(now() + 1000000000, SeqCst);
    let mut tids = Vec::new();
    for id in 0..count {
        let handle = unsafe {
            thread::spawn_with_stack(worker, (id * offset) as *mut u8, 128 * 1024, false)
        }
        .unwrap();
        tids.push(handle.tid);
    }
    wait_count(count);
    if fault != 0 {
        assert_eq!(ctl(66), 0);
        assert_ne!(ctl(fault), u64::MAX);
    }
    let limit = now() + 6000000000;
    while DONE.load(SeqCst) != count {
        assert!(now() < limit);
        legacy(1000000)
    }
    wait_count(0);
    for tid in tids {
        while unsafe { syscall3(156, tid as u64, 0, 0) } != 1 {
            assert!(now() < limit);
            legacy(1000000);
        }
    }
    debug_log(&format!(
        "HR batch {count} {offset} {fault} {} {}",
        ctl(71),
        ctl(72)
    ));
    if fault != 0 {
        assert_eq!(ctl(66), 1);
        assert!(now() <= ctl(67) + 20000000);
    }
}
extern "C" fn interrupt(arg: *mut u8) -> *mut u8 {
    for _ in 0..8 {
        assert_eq!(sleep_for_ns(5000000000), Err(SleepError::Interrupted));
        DONE.fetch_add(1, SeqCst);
    }
    sleep_for_ns(1000000).unwrap();
    DONE.fetch_add(1, SeqCst);
    arg
}
fn lifecycle() {
    DONE.store(0, SeqCst);
    let handle = unsafe { thread::spawn(interrupt, core::ptr::null_mut()) }.unwrap();
    for index in 1..=8 {
        wait_count(1);
        kill(handle.tid as _, 28).unwrap();
        while DONE.load(SeqCst) < index {
            legacy(1000000)
        }
    }
    while DONE.load(SeqCst) != 9 {
        legacy(1000000)
    }
    for groups in [1, 2] {
        let mut children = Vec::new();
        for _ in 0..groups {
            children.push(spawn(b"/mnt/CHILD.ELF", &[], None).unwrap());
        }
        wait_count(groups * 8);
        for pid in children {
            kill(pid, 9).unwrap();
            assert_eq!(waitpid(pid).unwrap(), 137);
            debug_log(&format!("HR killed {pid}"));
        }
        wait_count(0);
    }
}
#[no_mangle]
extern "C" fn _start() -> ! {
    if option_env!("HR_AUTO_EVENT").is_some() {
        production_event::run();
    }
    if option_env!("HR_SUPERVISION").is_some() {
        supervision::run()
    }
    if option_env!("HR_DEADLINE_EVENT").is_some() {
        deadline_event::run()
    }
    if option_env!("HR_EVENT").is_some() {
        event::run()
    }
    if option_env!("HR_04A").is_some() {
        qualification::run()
    }
    if option_env!("HR_CHILD").is_some() {
        END.store(now() + 30000000000, SeqCst);
        for _ in 0..7 {
            unsafe { thread::spawn(worker, core::ptr::null_mut()) }.unwrap();
        }
        sleep_for_ns(30000000000).unwrap();
        ProcessExit::exit(2)
    }
    let info = monotonic_clock_info().unwrap();
    debug_log(&format!("HR start {:?} {}", info.mode, info.generation()));
    let diag = option_env!("HR_ORDINARY").is_none();
    samples(diag);
    if option_env!("HR_FULL").is_some() {
        drift();
        batch(1, 0, 0);
        batch(8, 2000000, 0);
        batch(16, 0, 0);
        lifecycle();
    }
    if diag {
        if ctl(66) == 0 {
            batch(
                8,
                0,
                if option_env!("HR_JUMP").is_some() {
                    70
                } else {
                    69
                },
            );
        }
        let stats: Vec<_> = (71..=86).map(ctl).collect();
        debug_log(&format!("HR stats {stats:?} {}", ctl(91)));
        assert_eq!(stats[0], stats[1] + stats[2]);
        assert_eq!(ctl(91), 0);
    }
    debug_log(&format!(
        "HR done {:?}",
        monotonic_clock_info().unwrap().mode
    ));
    ProcessExit::exit(0)
}
