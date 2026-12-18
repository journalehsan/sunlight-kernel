#![no_std]
#![no_main]
extern crate alloc;
use alloc::{format, vec};
use core::{
    arch::x86_64::*,
    sync::atomic::{AtomicU64, Ordering::SeqCst},
};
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
fn stamp() -> u64 {
    unsafe {
        _mm_lfence();
        let cycles = _rdtsc();
        _mm_lfence();
        cycles
    }
}
fn cpu() -> u64 {
    (__cpuid(1).ebx >> 24) as u64
}
fn sleep(us: u64) {
    assert_eq!(
        unsafe {
            nanosleep(
                &Timespec {
                    tv_sec: (us / 1000000) as i64,
                    tv_nsec: (us % 1000000) as i64 * 1000,
                },
                core::ptr::null_mut(),
            )
        },
        0
    )
}
fn ctl(op: u64) -> u64 {
    unsafe { syscall3(0x48520a, op, 0, 0) }
}
fn pin(dest: u64) {
    assert_eq!(ctl(dest), 0);
    for attempt in 0..512 {
        if cpu() == dest {
            return;
        }
        if attempt % 16 == 15 {
            sleep(1000);
        } else {
            unsafe {
                syscall3(21, 0, 0, 0);
            }
        }
    }
    panic!("pin {dest} {}", cpu())
}
fn waits() {
    let ep = endpoint_create();
    for kind in 0..3 {
        for _ in 0..5 {
            for us in [1000u64, 2000, 5000, 10000, 16667, 33333, 41667, 100000] {
                let ms = us.div_ceil(1000);
                let legacy = monotonic_millis();
                let start = now();
                match kind {
                    0 => sleep(us),
                    1 => assert_eq!(unsafe { syscall3(159, 0, 0, ms) }, 0),
                    _ => assert!(matches!(
                        ipc_recv_timeout_result(ep, ms),
                        Err(IpcError::DeadlineExpired)
                    )),
                };
                let elapsed = now().checked_sub(start).unwrap();
                debug_log(&format!(
                    "HR wait {kind} {us} {ms} {elapsed} {}",
                    monotonic_millis() - legacy
                ));
            }
        }
    }
    debug_log(&format!("HR destroy {}", endpoint_destroy(ep)));
}
fn examples() {
    let fd = sunlight_libc::open(b"/mnt/VIDEO.ELF").unwrap();
    let mut buf = [0; 64];
    let start = now();
    assert_eq!(sunlight_libc::read(fd, &mut buf).unwrap(), 64);
    let file = now() - start;
    sunlight_libc::close(fd).unwrap();
    let start = now();
    assert!(nameserver_lookup("vfs").is_some());
    let ipc = now() - start;
    let start = now();
    for index in 0..10000u64 {
        core::hint::black_box(index.wrapping_mul(index));
    }
    debug_log(&format!(
        "HR examples {file} {ipc} {} {}",
        now() - start,
        get_time_utc()
    ));
}
fn quantiles(samples: &mut [u64]) -> [u64; 6] {
    samples.sort_unstable();
    [0, 500, 950, 990, 999, 1000]
        .map(|rank: usize| samples[(rank * samples.len()).div_ceil(1000).saturating_sub(1)])
}
fn bench(label: &str, read: impl Fn() -> u64) {
    let mut samples = vec![0; 8192];
    let start = stamp();
    for _ in 0..32768 {
        core::hint::black_box(read());
    }
    let total = stamp() - start;
    for value in &mut samples {
        let start = stamp();
        core::hint::black_box(read());
        *value = stamp() - start;
    }
    debug_log(&format!(
        "HR cost {label} {total} {:?}",
        quantiles(&mut samples)
    ));
}
fn increments(count: usize) {
    let mut samples = vec![0; count];
    let start = stamp();
    let mut prev = now();
    let mut back = 0;
    for value in &mut samples {
        let next = now();
        back += usize::from(next < prev);
        *value = next.saturating_sub(prev);
        prev = next;
    }
    let cycles = stamp() - start;
    samples.sort_unstable();
    let zeros = samples.partition_point(|value| *value == 0);
    debug_log(&format!(
        "HR inc {count} {cycles} {back} {zeros} {} {} {}",
        samples.get(zeros).unwrap_or(&0),
        samples[count / 2],
        samples[count - 1]
    ));
}
static READY: AtomicU64 = AtomicU64::new(0);
static GO: AtomicU64 = AtomicU64::new(0);
static DONE: AtomicU64 = AtomicU64::new(0);
fn await_value(cell: &AtomicU64, value: u64) {
    let limit = stamp() + 50_000_000_000;
    while cell.load(SeqCst) < value {
        assert!(stamp() < limit);
        core::hint::spin_loop();
    }
}
extern "C" fn worker(arg: *mut u8) -> *mut u8 {
    let id = arg as u64;
    pin(id);
    reader(id);
    arg
}
fn reader(id: u64) {
    let mut samples = vec![0; 4096];
    READY.fetch_add(1, SeqCst);
    if id == 0 {
        await_value(&READY, ctl(64));
        GO.store(1, SeqCst);
    }
    await_value(&GO, 1);
    let first = cpu();
    let mut last = now();
    let mut equal = 0;
    let mut back = 0;
    let start = stamp();
    for _ in 0..32768 {
        let current = now();
        equal += usize::from(current == last);
        back += usize::from(current < last);
        last = current;
    }
    let end = stamp();
    DONE.fetch_add(1, SeqCst);
    if id == 0 {
        await_value(&DONE, ctl(64));
        GO.store(2, SeqCst);
    }
    await_value(&GO, 2);
    for value in &mut samples {
        let start = stamp();
        core::hint::black_box(now());
        *value = stamp() - start;
    }
    DONE.fetch_add(1, SeqCst);
    await_value(&DONE, ctl(64) * 2);
    debug_log(&format!(
        "HR reader {id} {first} {} {start} {end} {equal} {back} {:?}",
        cpu(),
        quantiles(&mut samples)
    ));
    DONE.fetch_add(1, SeqCst);
}

static STOP: AtomicU64 = AtomicU64::new(0);
static HANDOFF: AtomicU64 = AtomicU64::new(0);
fn observe(previous: u64, generation: u8) -> (u64, u8) {
    let value = now();
    assert!(value >= previous);
    let info = monotonic_clock_info().unwrap();
    assert!(info.generation() >= generation);
    assert_eq!(
        info.resolution_ns,
        if info.generation() == 0 { 1 } else { 10000000 }
    );
    assert!(value <= ctl(67) + 20000000);
    (value, info.generation())
}
extern "C" fn monitor(arg: *mut u8) -> *mut u8 {
    pin(1);
    let mut last = now();
    let mut generation = 0;
    let mut checks = 0;
    HANDOFF.store(last, SeqCst);
    while STOP.load(SeqCst) == 0 && checks < 2000000 {
        (last, generation) = observe(last, generation);
        checks += 1;
        if checks % 256 == 0 {
            sleep(1000);
        }
    }
    debug_log(&format!("HR monitor {checks} {generation} {last}"));
    STOP.store(2, SeqCst);
    arg
}
fn recover(count: u64) {
    if count > 1 {
        unsafe { sunlight_libc::thread::spawn(monitor, 1 as *mut u8) }.unwrap();
        await_value(&HANDOFF, 1);
    }
    let mut last = now();
    assert!(last >= HANDOFF.load(SeqCst));
    let mut generation = 0;
    let mut moves = 0;
    let mut changed = 0;
    let fault = if option_env!("HR_JUMP").is_some() {
        70
    } else {
        69
    };
    assert_eq!(ctl(66), 0);
    let start = stamp();
    assert_ne!(ctl(fault), u64::MAX);
    let mut detected = 0;
    for index in 1..=160 {
        if count > 1 {
            pin(index % count);
            moves += 1;
        }
        let previous = last;
        (last, generation) = observe(last, generation);
        if generation == 1 && detected == 0 {
            detected = stamp() - start;
        }
        if generation == 1 && last > previous {
            changed += 1;
        }
        if index % 8 == 0 {
            sleep(10000);
        }
    }
    assert!(changed > 0);
    debug_log(&format!(
        "HR recovered {fault} {moves} {detected} {changed} {last} {}",
        ctl(67)
    ));
    bench("degraded", now);
    if count > 1 {
        STOP.store(1, SeqCst);
        await_value(&STOP, 2);
    }
}
#[no_mangle]
extern "C" fn _start() -> ! {
    let info = monotonic_clock_info().unwrap();
    debug_log(&format!("HR info {} {info:?}", now()));
    assert_eq!(
        unsafe { syscall3(monotonic::SYSCALL, 2, u64::MAX, u64::MAX) },
        u64::MAX
    );
    assert_eq!(
        unsafe { syscall3(monotonic::SYSCALL, 1, u64::MAX, u64::MAX) },
        info.mode.encode_v1(info.resolution_ns)
    );
    let count = ctl(64);
    if count <= 8 {
        pin(0);
    }
    bench("empty", || 0);
    bench("raw", stamp);
    bench("pid", getpid);
    bench("legacy", monotonic_millis);
    bench("direct", || unsafe {
        syscall3(monotonic::SYSCALL, 0, 0, 0)
    });
    bench("sdk", now);
    increments(if info.generation() == 0 && info.resolution_ns == 1 {
        1000000
    } else {
        20000
    });
    examples();
    waits();
    if count <= 8 {
        for id in 1..count {
            unsafe { sunlight_libc::thread::spawn(worker, id as *mut u8) }.unwrap();
        }
        reader(0);
        await_value(&DONE, 3 * count);
        if ctl(66) == 0 {
            recover(count);
        }
    }
    debug_log(&format!("HR done {}", now()));
    ProcessExit::exit(0)
}
