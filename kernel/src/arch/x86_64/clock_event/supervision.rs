use super::{
    super::{lapic, shadow_clock},
    owner,
    supervision_state::{
        elapsed, observe, Observation, Phase, Progress, ACK_LIMIT, MAX_AGE, MAX_GAP,
    },
};
use crate::sched::hr_trace::stamp;
use core::sync::atomic::{AtomicU64, Ordering::*};
use x86_64::structures::idt::InterruptStackFrame;

pub const RECOVERY_VECTOR: u8 = 0xf5;
const SUPERVISOR: usize = 1;

#[repr(align(64))]
struct Record(AtomicU64);
static PROGRESS: Record = Record(AtomicU64::new(0));
static MAILBOX: Record = Record(AtomicU64::new(0));
static HEARTBEAT: AtomicU64 = AtomicU64::new(0);
static PREVIOUS: AtomicU64 = AtomicU64::new(0);
static PREVIOUS_RAW: AtomicU64 = AtomicU64::new(0);
static LAST_TICK: AtomicU64 = AtomicU64::new(0);
static STATS: [AtomicU64; 36] = [const { AtomicU64::new(0) }; 36];

fn add(index: usize, value: u64) {
    STATS[index].fetch_add(value, Relaxed);
}

fn set(index: usize, value: u64) {
    STATS[index].store(value, Relaxed);
}

pub fn stat(index: u64) -> u64 {
    match index {
        26 => PROGRESS.0.load(Acquire),
        27 => HEARTBEAT.load(Acquire),
        28 => MAILBOX.0.load(Acquire),
        _ => STATS
            .get(index as usize)
            .map_or(u64::MAX, |stat| stat.load(Acquire)),
    }
}

pub(super) fn admission() -> Option<u32> {
    let progress = Progress(PROGRESS.0.load(Acquire));
    if progress.phase() != Phase::Dormant {
        return None;
    }
    let heartbeat = HEARTBEAT.load(Acquire).checked_sub(1)? as u32;
    let raw = shadow_clock::sample_pm()?;
    (elapsed(raw, heartbeat) <= MAX_GAP).then_some(raw)
}

pub(super) fn activate(raw: u32) {
    let progress = Progress::new().transition(Phase::Armed, raw);
    PROGRESS.0.store(progress.0, Release);
}

pub(super) fn retire() {
    let progress = Progress(PROGRESS.0.load(Acquire));
    if matches!(progress.phase(), Phase::Armed | Phase::Claimed) {
        PROGRESS
            .0
            .store(progress.transition(Phase::Retired, 0).0, Release);
    }
}

pub fn complete_maintenance(tick: u64) {
    let progress = Progress(PROGRESS.0.load(Acquire));
    let phase = progress.phase();
    if !(matches!(phase, Phase::Armed | Phase::Claimed)
        || (phase == Phase::Countdown && STATS[10].load(Relaxed) == 0))
        || tick <= LAST_TICK.load(Relaxed)
    {
        return;
    }
    LAST_TICK.store(tick, Relaxed);
    let start = stamp();
    if let Some(raw) = shadow_clock::sample_pm() {
        match phase {
            Phase::Armed | Phase::Claimed => {
                if let Some(next) = progress.complete(raw) {
                    PROGRESS.0.store(next.0, Release);
                    add(12, 1);
                } else {
                    owner::restore();
                }
            }
            Phase::Countdown if STATS[10].load(Relaxed) == 0 => {
                add(11, 1);
                if STATS[11].load(Relaxed) >= 2
                    && elapsed(raw, progress.reference())
                        >= super::supervision_state::SUSPECT / 4 * 3
                    && lapic::periodic_ready()
                {
                    set(10, u64::from(raw) + 1);
                    set(22, tick);
                }
            }
            _ => (),
        }
    }
    add(13, stamp().wrapping_sub(start));
}

pub fn ap_tick(cpu: usize) {
    if cpu != SUPERVISOR {
        return;
    }
    let progress = Progress(PROGRESS.0.load(Acquire));
    if progress.phase() == Phase::Dormant {
        if HEARTBEAT.load(Relaxed) != 0 || lapic::periodic_ready() {
            if let Some(raw) = shadow_clock::sample_pm() {
                HEARTBEAT.store(u64::from(raw) + 1, Release);
            }
        }
        return;
    }
    if !matches!(progress.phase(), Phase::Armed | Phase::Claimed) {
        return;
    }
    let start = stamp();
    add(0, 1);
    if let Some(raw) = shadow_clock::sample_pm() {
        match progress.phase() {
            Phase::Armed => {
                let previous = Progress(PREVIOUS.swap(progress.0, Relaxed));
                let prev_raw = PREVIOUS_RAW.swap(u64::from(raw), Relaxed) as u32;
                if previous.0 != 0 && elapsed(raw, prev_raw) <= MAX_GAP {
                    STATS[24].fetch_max(u64::from(elapsed(raw, prev_raw)), Relaxed);
                }
                match observe(progress, raw, previous, prev_raw) {
                    Observation::Fresh => {
                        if previous.phase() == Phase::Armed
                            && previous != progress
                            && elapsed(raw, progress.reference()) <= MAX_AGE
                        {
                            STATS[23]
                                .fetch_max(u64::from(elapsed(raw, progress.reference())), Relaxed);
                        }
                    }
                    Observation::Inconclusive => add(2, 1),
                    Observation::Suspect => add(1, 1),
                    Observation::Confirmed if MAILBOX.0.load(Acquire) == 0 => {
                        let claimed = progress.transition(Phase::Claimed, progress.reference());
                        if PROGRESS
                            .0
                            .compare_exchange(progress.0, claimed.0, AcqRel, Acquire)
                            .is_ok()
                        {
                            set(14, u64::from(raw) + 1);
                            set(15, u64::from(elapsed(raw, progress.reference())));
                            add(3, 1);
                            MAILBOX.0.store(claimed.0, Release);
                            #[cfg(feature = "time_hr_supervision_inject")]
                            let drop_irq = STATS[16].load(Relaxed) == 4;
                            #[cfg(not(feature = "time_hr_supervision_inject"))]
                            let drop_irq = false;
                            if drop_irq {
                                add(25, 1);
                            } else if (0..4)
                                .any(|_| unsafe { lapic::try_send_fixed_ipi(0, RECOVERY_VECTOR) })
                            {
                                add(4, 1);
                            } else {
                                MAILBOX.0.store(0, Release);
                                add(5, 1);
                            }
                        } else {
                            add(6, 1);
                        }
                    }
                    Observation::Confirmed => (),
                }
            }
            Phase::Claimed
                if STATS[19].load(Relaxed) == 0
                    && elapsed(raw, STATS[14].load(Relaxed).saturating_sub(1) as u32)
                        > ACK_LIMIT =>
            {
                set(19, u64::from(raw) + 1);
                #[cfg(feature = "time_hr_supervision_inject")]
                if STATS[16].load(Relaxed) == 4 {
                    crate::serial_println!("[HR05C] fixture acknowledgement timeout");
                }
            }
            _ => (),
        }
    } else {
        add(2, 1);
    }
    add(7, stamp().wrapping_sub(start));
}

pub extern "x86-interrupt" fn recovery_irq(_frame: InterruptStackFrame) {
    unsafe { lapic::send_eoi() };
    if crate::sched::current_cpu_id() != 0 {
        return;
    }
    let claimed = Progress(MAILBOX.0.swap(0, AcqRel));
    if claimed.phase() != Phase::Claimed {
        return;
    }
    let Some(raw) = shadow_clock::sample_pm() else {
        return;
    };
    let sent = STATS[14].load(Relaxed).saturating_sub(1) as u32;
    let restoring = claimed.transition(Phase::Restoring, raw);
    if elapsed(raw, sent) > ACK_LIMIT || PROGRESS.0.load(Acquire) != claimed.0 {
        add(20, 1);
        return;
    }
    if lapic::timer_pending() {
        add(29, 1);
        return;
    }
    if PROGRESS
        .0
        .compare_exchange(claimed.0, restoring.0, AcqRel, Acquire)
        .is_err()
    {
        add(20, 1);
        return;
    }
    set(30, unsafe { lapic::armed_deadline() });
    set(31, shadow_clock::event_counter());
    set(32, super::trace::read(0, 0));
    set(8, u64::from(raw) + 1);
    shadow_clock::periodic();
    owner::restore();
    if let Some(raw) = shadow_clock::sample_pm().filter(|_| lapic::periodic_ready()) {
        set(9, u64::from(raw) + 1);
        set(21, crate::timekeeping::global_ticks());
        PROGRESS
            .0
            .store(restoring.transition(Phase::Countdown, raw).0, Release);
    } else {
        PROGRESS
            .0
            .store(restoring.transition(Phase::Retired, raw).0, Release);
    }
}

#[cfg(feature = "time_hr_supervision_inject")]
static INJECT: AtomicU64 = AtomicU64::new(0);

#[cfg(feature = "time_hr_supervision_inject")]
pub fn inject(kind: u64) -> u64 {
    if kind == 6
        && Progress(PROGRESS.0.load(Acquire)).phase() == Phase::Countdown
        && STATS[10].load(Acquire) != 0
        && STATS[35].compare_exchange(0, 1, AcqRel, Acquire).is_ok()
    {
        return u64::from(!unsafe { lapic::try_send_fixed_ipi(0, 0x20) });
    }
    if !(1..=5).contains(&kind)
        || Progress(PROGRESS.0.load(Acquire)).phase() != Phase::Armed
        || INJECT.compare_exchange(0, kind, AcqRel, Acquire).is_err()
    {
        return u64::MAX;
    }
    0
}

#[cfg(feature = "time_hr_supervision_inject")]
pub(super) fn injection() -> u64 {
    INJECT.load(Acquire)
}

#[cfg(feature = "time_hr_supervision_inject")]
pub(super) fn injected(kind: u64, pending: u64, remote: bool) {
    INJECT.store(kind + 8, Release);
    set(33, pending);
    set(34, u64::from(remote));
    set(16, kind);
    set(17, shadow_clock::reference() + 1);
    set(18, super::trace::read(0, 0));
}

#[cfg(feature = "time_hr_supervision_inject")]
pub(super) fn resume_delayed() {
    INJECT.store(16, Release);
}
