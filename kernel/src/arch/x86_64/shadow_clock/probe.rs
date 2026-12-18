use super::*;
static TURN: AtomicU64 = AtomicU64::new(0);
static VALUE: AtomicU64 = AtomicU64::new(0);
static COUNT: AtomicU64 = AtomicU64::new(0);
static READY: AtomicU64 = AtomicU64::new(0);

fn measure(id: usize, solo: bool) {
    let mut costs = [0u64; 1024];
    let mut last = monotonic_now_ns();
    let (mut equal, mut back, mut step) = (0, 0, u64::MAX);
    for index in 0..1_000_000 {
        let now = if index % 976 == 0 && index / 976 < costs.len() {
            let start = ordered();
            let now = monotonic_now_ns();
            costs[index / 976] = ordered().saturating_sub(start);
            now
        } else {
            monotonic_now_ns()
        };
        if now == last {
            equal += 1
        } else if now < last {
            back += 1
        } else {
            step = step.min(now - last)
        }
        last = now;
    }
    costs.sort_unstable();
    serial_println!(
        "[HR2] read={} solo={} n=1000000 equal={} back={} step={} cycles1024={:?} source={:?}",
        id,
        solo,
        equal,
        back,
        step,
        [costs[0], costs[511], costs[972], costs[1013], costs[1023]],
        source()
    );
}

pub(super) fn solo(tsc: bool) {
    COUNT.store(
        super::super::cpu_identity::topology().count() as u64,
        Release,
    );
    if tsc {
        measure(0, true)
    }
}

pub(super) fn worker(id: usize, tsc: bool) {
    if !tsc {
        return;
    }
    let count = COUNT.load(Acquire);
    READY.fetch_add(1, core::sync::atomic::Ordering::AcqRel);
    if !wait(&READY, count) {
        return;
    }
    let mut back = 0;
    if count > 1 {
        for round in 0..10000 {
            let turn = round * count + id as u64;
            if !wait(&TURN, turn) {
                return;
            }
            let last = VALUE.load(Relaxed);
            let now = monotonic_now_ns();
            back += (now < last) as usize;
            VALUE.store(now, Relaxed);
            TURN.store(turn + 1, Release)
        }
        serial_println!("[HR2] ring={} n=10000 back={}", id, back);
    }
    measure(id, false)
}

fn wait(value: &AtomicU64, target: u64) -> bool {
    for _ in 0..10_000_000 {
        if value.load(Acquire) == target {
            return true;
        }
        core::hint::spin_loop()
    }
    serial_println!("[HR2] timeout target={}", target);
    false
}
