use super::*;
use core::hint::black_box;
use core::sync::atomic::Ordering::AcqRel;
static OLD: Timeline = Timeline::new();
const N: usize = 32768;
#[repr(align(64))]
struct Local(spin::Mutex<[u64; N]>);
static COST: [Local; 8] = [const { Local(spin::Mutex::new([0; N])) }; 8];
static READY: AtomicU64 = AtomicU64::new(0);
static COUNT: AtomicU64 = AtomicU64::new(0);
#[repr(align(64))]
struct Progress(AtomicU64);
static PROGRESS: [Progress; 8] = [const { Progress(AtomicU64::new(0)) }; 8];
pub(super) fn solo(tsc: bool) {
    if tsc {
        COUNT.store(
            super::super::cpu_identity::topology().count() as u64,
            Release,
        );
    }
}
fn barrier(phase: &mut u64, count: u64) -> bool {
    *phase += count;
    READY.fetch_add(1, AcqRel);
    (0..30_000_000).any(|_| {
        core::hint::spin_loop();
        READY.load(Acquire) >= *phase
    })
}
pub(super) fn worker(id: usize, tsc: bool) {
    let count = COUNT.load(Acquire);
    if !tsc || !(1..=8).contains(&count) {
        return;
    }
    if id == 0 {
        serial_println!(
            "[HA] layout epoch={:x} time={:x} size={} slot={:x}",
            EPOCH.get().unwrap() as *const _ as usize,
            &TIME as *const _ as usize,
            core::mem::size_of::<Timeline>(),
            &SLOTS as *const _ as usize
        );
    }
    let mut phase = 0;
    let mut costs = COST[id].0.lock();
    let epoch = EPOCH.get().copied().flatten();
    for width in [1, 2, 4, 8] {
        if width > count {
            break;
        }
        for mode in [
            "empty",
            "raw",
            "convert",
            "metadata",
            "original",
            "retry",
            "full",
            "dense_old",
            "dense_new",
            "fresh",
        ] {
            if matches!(mode, "original" | "retry" | "dense_old")
                && option_env!("HR02B_COMPARE_OLD").is_none()
            {
                continue;
            }
            let mut retries = 0u64;
            let mut worst = 0;
            let mut slow = 0;
            let mut max_retries = 0;
            let mut last = 0;
            let mut back = 0;
            let mut step = u64::MAX;
            costs.fill(0);
            PROGRESS[id].0.store(0, Relaxed);
            if !barrier(&mut phase, count) {
                serial_println!(
                    "[HA] timeout {} {} {} {:?}",
                    id,
                    width,
                    mode,
                    PROGRESS.each_ref().map(|value| value.0.load(Relaxed))
                );
                return;
            }
            if (id as u64) < width {
                let mut equal = 0;
                let mut gap = 0;
                let mut lag = 0;
                let mut behind = 0;
                let mut ahead = 0;
                let mut age = 0;
                let mut watermark_gap = 0;
                let start = ordered();
                let mut checkpoint = start;
                for (index, cost) in costs.iter_mut().enumerate() {
                    if mode == "dense_old" || mode == "dense_new" {
                        for _ in 0..31 {
                            let value = if mode == "dense_old" {
                                OLD.original(
                                    EPOCH.get().copied().flatten(),
                                    ordered,
                                    crate::timekeeping::monotonic_ns,
                                )
                            } else {
                                monotonic_now_ns()
                            };
                            back += usize::from(value < last);
                            equal += usize::from(value == last);
                            if value > last && last != 0 {
                                step = step.min(value - last);
                            }
                            last = value;
                        }
                    }
                    let mut attempts = 0u64;
                    let mut sample = 0;
                    let before = ordered();
                    let value = match mode {
                        "empty" => black_box(0),
                        "raw" => ordered(),
                        "convert" => epoch
                            .and_then(|base| base.at(ordered()))
                            .unwrap_or_default(),
                        "metadata" => {
                            black_box(EPOCH.get().copied().flatten());
                            ordered()
                        }
                        "full" | "dense_new" => monotonic_now_ns(),
                        "fresh" => read_with(|| {
                            sample = ordered();
                            sample
                        }),
                        "original" => OLD.original(
                            EPOCH.get().copied().flatten(),
                            ordered,
                            crate::timekeeping::monotonic_ns,
                        ),
                        _ => OLD.original(
                            EPOCH.get().copied().flatten(),
                            || {
                                attempts += 1;
                                ordered()
                            },
                            crate::timekeeping::monotonic_ns,
                        ),
                    };
                    black_box(value);
                    let finish = ordered();
                    *cost = finish.saturating_sub(before);
                    if mode == "fresh" && sample != 0 {
                        if let Some(base) = epoch {
                            let local = base.at(sample).unwrap_or_default();
                            behind += usize::from(value < local);
                            ahead += usize::from(value > local);
                            lag = lag.max(local.saturating_sub(value));
                            age =
                                age.max(base.at(finish).unwrap_or_default().saturating_sub(value));
                            watermark_gap =
                                watermark_gap.max(TIME.watermark().saturating_sub(value));
                        }
                    }
                    if (index + 1) % 1024 == 0 {
                        gap = gap.max(finish.saturating_sub(checkpoint));
                        checkpoint = finish;
                        PROGRESS[id].0.store((index + 1) as u64, Relaxed);
                    }
                    equal += usize::from(value == last);
                    let extra = attempts.saturating_sub(1u64);
                    retries += extra;
                    max_retries = max_retries.max(extra);
                    if *cost > 10000 && extra > 0 {
                        slow += 1
                    }
                    if extra == 0 {
                        worst = worst.max(*cost)
                    }
                    back += usize::from(value < last);
                    if value > last && last != 0 {
                        step = step.min(value - last)
                    }
                    last = value;
                }
                let end = ordered();
                if !barrier(&mut phase, count) {
                    serial_println!("[HB] finish timeout {} {} {}", width, id, mode);
                    return;
                }
                serial_println!(
                    "[HB] progress {} {} {} {} {} {} {} {} {} {}",
                    width,
                    id,
                    mode,
                    equal,
                    gap,
                    behind,
                    ahead,
                    lag,
                    age,
                    watermark_gap
                );
                costs.sort_unstable();
                let stats = [0, 16383, 29491, 31129, 32440, 32735, N - 1].map(|index| costs[index]);
                serial_println!(
                    "[HA] bench {} {} {} {} {} {} {} {} {} {} {} {:?} {:?}",
                    width,
                    id,
                    mode,
                    start,
                    end,
                    retries,
                    max_retries,
                    slow,
                    worst,
                    back,
                    step,
                    stats,
                    source()
                );
            } else if !barrier(&mut phase, count) {
                serial_println!("[HB] idle timeout {} {} {}", width, id, mode);
                return;
            }
        }
    }
    if let Some(base) = epoch {
        recovery(id, count, &mut phase, &mut costs, base);
    }
    if count > 1 {
        handoffs(id as u64, count, &mut phase)
    }
}
static TRIAL: Timeline = Timeline::new();
fn recovery(id: usize, count: u64, phase: &mut u64, costs: &mut [u64; N], base: Epoch) {
    let reference = ANCHOR.get().unwrap();
    for mode in ["validation", "detect", "replace", "transition", "fallback"] {
        if !barrier(phase, count) {
            return;
        }
        let mut last = 0;
        let mut back = 0;
        let mut changes = 0;
        let mut max_step = 0;
        let start = ordered();
        for (index, cost) in costs.iter_mut().enumerate() {
            let local = Timeline::new();
            let before = ordered();
            let value = match mode {
                "validation" => {
                    local.validate(base, reference, ordered, sample_pm);
                    black_box(local.failed()) as u64
                }
                "detect" => local.guarded(base, reference, || ordered() + base.hz, sample_pm),
                "replace" => {
                    local.retire();
                    black_box(local.failed()) as u64
                }
                _ => TRIAL.guarded(
                    base,
                    reference,
                    || {
                        let raw = ordered();
                        if index >= N / 2 {
                            raw + 3600 * base.hz
                        } else {
                            raw
                        }
                    },
                    sample_pm,
                ),
            };
            *cost = ordered() - before;
            if index != 0 {
                back += usize::from(value < last);
                changes += usize::from(value > last);
                max_step = max_step.max(value.saturating_sub(last));
            }
            last = value;
            if id == 0 && index % 256 == 0 {
                periodic();
            }
        }
        let end = ordered();
        if !barrier(phase, count) {
            return;
        }
        costs.sort_unstable();
        serial_println!(
            "[HC] {} {} {} {} {} {} {} {} {} {} {:?}",
            mode,
            id,
            start,
            end,
            back,
            changes,
            max_step,
            last,
            TRIAL.failed(),
            reference.cached(),
            [16383, 31129, 32440, N - 1].map(|i| costs[i])
        );
    }
}
#[repr(align(64))]
struct Channel {
    turn: AtomicU64,
    value: AtomicU64,
}
static LINKS: [Channel; 9] = [const {
    Channel {
        turn: AtomicU64::new(0),
        value: AtomicU64::new(0),
    }
}; 9];
fn handoffs(id: u64, count: u64, phase: &mut u64) {
    for stage in 0..=count {
        if !barrier(phase, count) {
            return;
        }
        let ring = stage == 0;
        let partner = (stage + count - id) % count;
        if !ring && id == partner {
            if !barrier(phase, count) {
                return;
            }
            continue;
        }
        let link = &LINKS[if ring { 8 } else { id.min(partner) as usize }];
        let rank = if ring { id } else { u64::from(id > partner) };
        let stride = if ring { count } else { 2 };
        let mut back = 0;
        let mut low = u64::MAX;
        let mut high = 0;
        let mut pair = (0, 0);
        let begin = ordered();
        for round in 0..25001 {
            let turn = round * stride + rank;
            if !(0..5_000_000).any(|_| {
                core::hint::spin_loop();
                link.turn.load(Acquire) == turn
            }) {
                serial_println!("[HA] timeout {} {}", stage, id);
                return;
            }
            let previous = link.value.load(Relaxed);
            let now = monotonic_now_ns();
            link.value.store(now, Relaxed);
            link.turn.store(turn + 1, Release);
            if round != 0 {
                back += usize::from(now < previous);
                let delta = now.saturating_sub(previous);
                low = low.min(delta);
                if delta >= high {
                    high = delta;
                    pair = (previous, now)
                }
            }
        }
        let elapsed = ordered() - begin;
        if !barrier(phase, count) {
            return;
        }
        if rank == 0 {
            link.turn.store(0, Release)
        }
        serial_println!(
            "[HA] pass {} {} {} {} {} {} {} {:?} {:?}",
            stage,
            id,
            if ring {
                (id + count - 1) % count
            } else {
                partner
            },
            back,
            low,
            high,
            elapsed,
            pair,
            source()
        );
    }
}
