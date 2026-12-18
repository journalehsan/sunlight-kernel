use super::{
    super::{interrupts, lapic, shadow_clock},
    plan,
};
use crate::{sched::Scheduler, timekeeping::global_ticks};
use core::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{AcqRel, Acquire, Relaxed, Release},
};

static ACTIVE: AtomicBool = AtomicBool::new(false);

pub(super) fn observed_backend() -> &'static str {
    #[cfg(feature = "time_hr_tsc_deadline")]
    if DEADLINE.load(Acquire) != 0 {
        return "tsc-deadline";
    }
    if ACTIVE.load(Acquire) {
        "lapic-oneshot"
    } else {
        "lapic-periodic"
    }
}
static STOP: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicBool = AtomicBool::new(false);
static TARGET: AtomicU64 = AtomicU64::new(0);
static PM: AtomicU64 = AtomicU64::new(0);

#[cfg(any(time_hr_production, feature = "time_hr_auto_qualification"))]
use super::selection::candidate;
#[cfg(any(time_hr_production, feature = "time_hr_auto_qualification"))]
static AUTO: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "time_hr_tsc_deadline")]
static DEADLINE: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "time_hr_tsc_deadline")]
static REQUEST: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "time_hr_tsc_deadline")]
static GUARDED: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "time_hr_tsc_deadline")]
pub fn request(mode: u64) -> u64 {
    if cfg!(feature = "time_hr_auto_qualification")
        || mode > 2
        || REQUEST
            .compare_exchange(0, mode + 1, AcqRel, Acquire)
            .is_err()
    {
        return u64::MAX;
    }
    0
}

#[cfg(feature = "time_hr_tsc_deadline")]
pub fn mode() -> u64 {
    if DEADLINE.load(Acquire) != 0 {
        2
    } else {
        u64::from(ACTIVE.load(Acquire))
    }
}

#[cfg(feature = "time_hr_tsc_deadline")]
fn leave_deadline() {
    if DEADLINE.swap(0, AcqRel) != 0 {
        unsafe { lapic::disarm_deadline() };
    }
}

#[cfg(feature = "time_hr_smp_test")]
pub fn stop() {
    STOP.store(true, Release);
}

pub(super) fn restore() {
    #[cfg(feature = "time_hr_supervision")]
    super::supervision::retire();
    STOP.store(true, Release);
    let was_active = ACTIVE.swap(false, AcqRel);
    PENDING.store(false, Release);
    #[cfg(feature = "time_hr_tsc_deadline")]
    let was_active = {
        let deadline = DEADLINE.load(Relaxed) != 0;
        leave_deadline();
        was_active || deadline
    };
    if was_active {
        unsafe {
            lapic::arm_lapic_timer();
        }
        #[cfg(feature = "time_hr_smp_test")]
        super::trace::add(5, 1);
    }
}

fn demote(_reason: &str) {
    restore();
    #[cfg(any(time_hr_production, feature = "time_hr_auto_qualification"))]
    if AUTO.swap(false, AcqRel) {
        candidate::demoted(_reason, lapic::periodic_ready());
    }
}

#[cfg(any(time_hr_production, feature = "time_hr_auto_qualification"))]
pub(super) fn activate_candidate(sched: &Scheduler) {
    let reference = match candidate::admission() {
        Ok(raw) => raw,
        Err(reason) => return candidate::rejected(reason),
    };
    let now = shadow_clock::monotonic_now_ns();
    let hz = lapic::timer_frequency_hz();
    let Some(target) = plan::select(global_ticks(), interrupts::now_ns(), now, sched.first_absolute_deadline())
    else {
        return candidate::rejected("invalid-first-event");
    };
    let Some(count) = plan::candidate_count(hz, target.saturating_sub(now)) else {
        return candidate::rejected("invalid-first-count");
    };
    if !shadow_clock::qualified() {
        return candidate::rejected("source-retired-before-activation");
    }
    #[cfg(feature = "time_hr_smp_test")]
    let start = crate::sched::hr_trace::stamp();
    unsafe { lapic::program_once(count, true) };
    TARGET.store(target, Relaxed);
    PM.store(u64::from(reference), Relaxed);
    AUTO.store(true, Release);
    ACTIVE.store(true, Release);
    if !lapic::oneshot_ready(count) {
        return demote("first-program-readback");
    }
    if !shadow_clock::qualified() {
        return demote("source-retired-during-activation");
    }
    candidate::armed();
    #[cfg(feature = "time_hr_smp_test")]
    super::trace::programmed(target, u64::from(count.get()), start);
}

pub fn maintenance() -> bool {
    let active = ACTIVE.load(Acquire);
    let due =
        !active || plan::boundary(global_ticks()).is_none_or(|next| interrupts::now_ns() >= next);
    #[cfg(feature = "time_hr_tsc_deadline")]
    let due = if !active && GUARDED.load(Acquire) && shadow_clock::qualified() {
        plan::boundary(global_ticks()).is_none_or(|next| interrupts::now_ns() >= next)
    } else {
        due
    };
    if let Some(raw) = shadow_clock::sample_pm() {
        if due {
            PM.store(raw as u64, Relaxed);
        } else if raw.wrapping_sub(PM.load(Relaxed) as u32) & 0xffffff >= 42955 {
            demote("logical-boundary-overdue-by-pm");
            shadow_clock::periodic();
        }
    } else if active {
        demote("pm-reference-unavailable");
    }
    due
}

pub fn service(sched: &Scheduler, arrival: bool) {
    service_on_bsp(sched, arrival, false);
}

fn service_on_bsp(sched: &Scheduler, arrival: bool, _remote: bool) {
    PENDING.store(false, Release);
    #[cfg(feature = "time_hr_tsc_deadline")]
    let request = if arrival { REQUEST.swap(0, AcqRel) } else { 0 };
    #[cfg(feature = "time_hr_supervision")]
    let admission = if request == 3 {
        super::supervision::admission()
    } else {
        None
    };
    #[cfg(feature = "time_hr_tsc_deadline")]
    let request = {
        if request != 0 {
            super::trace::add(29, 1);
        }
        if request == 1 {
            GUARDED.store(true, Release);
            restore();
            return;
        }
        if request >= 2 {
            let allowed =
                shadow_clock::qualified() && (request != 3 || lapic::deadline_supported());
            #[cfg(feature = "time_hr_supervision")]
            let allowed = allowed && (request != 3 || admission.is_some());
            if !allowed {
                super::trace::add(27, 1);
                0
            } else {
                STOP.store(false, Release);
                GUARDED.store(true, Release);
                request
            }
        } else {
            request
        }
    };
    let active = ACTIVE.load(Acquire);
    if !active && cfg!(any(time_hr_production, feature = "time_hr_auto_qualification")) {
        return;
    }
    if !active && (!arrival || STOP.load(Acquire) || !shadow_clock::qualified()) {
        return;
    }
    let hz = lapic::timer_frequency_hz();
    if STOP.load(Acquire) {
        demote("explicit-restoration");
        return;
    }
    if !shadow_clock::qualified() {
        demote("monotonic-source-retired");
        return;
    }
    if interrupts::tsc_hz() == 0
        || (!active
            && (!plan::calibrated(hz, lapic::timer_initial_count()) || !lapic::periodic_ready()))
    {
        demote("invalid-calibration");
        return;
    }
    let now = shadow_clock::monotonic_now_ns();
    let Some(target) = plan::select(
        global_ticks(),
        interrupts::now_ns(),
        now,
        sched.first_absolute_deadline(),
    ) else {
        demote("invalid-next-event");
        return;
    };
    if !arrival && target >= TARGET.load(Relaxed) {
        #[cfg(feature = "time_hr_tsc_deadline")]
        super::trace::add(30, 1);
        return;
    }
    #[cfg(feature = "time_hr_tsc_deadline")]
    {
        let armed = DEADLINE.load(Relaxed);
        if request == 3 || (armed != 0 && request != 2) {
            if arrival && armed != 0 && request == 0 && unsafe { lapic::armed_deadline() } == armed
            {
                super::trace::add(26, 1);
                return;
            }
            if arrival && armed != 0 && request == 0 {
                super::trace::add(25, 1);
            }
            if arm_deadline(now, target, armed, sched, _remote) {
                #[cfg(feature = "time_hr_supervision")]
                if let Some(raw) = admission {
                    super::supervision::activate(raw);
                }
                ACTIVE.store(true, Release);
                return;
            }
            restore();
            return;
        }
        #[cfg(feature = "time_hr_supervision")]
        super::supervision::retire();
        leave_deadline();
    }
    let count = plan::count(hz, target.saturating_sub(now));
    #[cfg(any(time_hr_production, feature = "time_hr_auto_qualification"))]
    let count = if AUTO.load(Relaxed) {
        plan::candidate_count(hz, target.saturating_sub(now))
    } else {
        count
    };
    let Some(count) = count else {
        demote("unrepresentable-count");
        return;
    };
    if !shadow_clock::qualified() {
        demote("source-retired-before-rearm");
        return;
    }
    #[cfg(feature = "time_hr_smp_test")]
    let start = crate::sched::hr_trace::stamp();
    unsafe {
        #[cfg(feature = "time_hr_tsc_deadline")]
        let active = active && request != 2;
        lapic::program_once(count, !active);
    }
    #[cfg(feature = "time_hr_smp_test")]
    super::trace::programmed(target, u64::from(count.get()), start);
    TARGET.store(target, Relaxed);
    ACTIVE.store(true, Release);
    #[cfg(any(time_hr_production, feature = "time_hr_auto_qualification"))]
    if AUTO.load(Relaxed) && !shadow_clock::qualified() {
        demote("source-retired-during-rearm");
    }
}

#[cfg(feature = "time_hr_tsc_deadline")]
fn arm_deadline(now: u64, target: u64, armed: u64, _sched: &Scheduler, _remote: bool) -> bool {
    use super::trace;
    use crate::sched::hr_trace::stamp;
    #[cfg(feature = "time_hr_supervision_inject")]
    let injection = match super::supervision::injection() {
        5 if !_remote => 0,
        mode => mode,
    };
    #[cfg(feature = "time_hr_supervision_inject")]
    if (9..=13).contains(&injection) {
        if injection != 11 || unsafe { lapic::armed_deadline() } == armed {
            return shadow_clock::qualified();
        }
        super::supervision::resume_delayed();
    }
    let Some(epoch) = shadow_clock::event_epoch() else {
        return false;
    };
    let raw = shadow_clock::event_counter();
    let start = stamp();
    let Some(cycles) = super::tsc::target(epoch.cycles, epoch.ns, epoch.hz, now, target, raw)
    else {
        return false;
    };
    #[cfg(feature = "time_hr_supervision_inject")]
    let cycles = if injection == 3 {
        let Some(delayed) = cycles
            .get()
            .checked_add(epoch.hz / 1000 * 15)
            .and_then(core::num::NonZeroU64::new)
        else {
            return false;
        };
        delayed
    } else {
        cycles
    };
    let Some(effective) = epoch.at(cycles.get()) else {
        return false;
    };
    trace::add(23, stamp().saturating_sub(start));
    if !shadow_clock::qualified() {
        return false;
    }
    let start = stamp();
    #[cfg(not(feature = "time_hr_supervision_inject"))]
    unsafe {
        lapic::program_deadline(cycles, armed == 0)
    };
    #[cfg(feature = "time_hr_supervision_inject")]
    unsafe {
        match injection {
            1 | 4 | 5 => lapic::diagnostic_deadline(cycles, false),
            2 => lapic::diagnostic_deadline(cycles, true),
            _ => lapic::program_deadline(cycles, armed == 0),
        }
        if (1..=5).contains(&injection) {
            super::supervision::injected(injection, _sched.sleep_count() as u64, _remote);
        }
    }
    trace::programmed(effective, cycles.get(), start);
    DEADLINE.store(cycles.get(), Release);
    TARGET.store(target, Relaxed);
    trace::add(24, 1);
    if armed == 0 {
        trace::add(28, 1);
    }
    shadow_clock::qualified()
}

pub fn inserted(sched: &Scheduler, deadline: u64) {
    if !ACTIVE.load(Acquire) || deadline >= TARGET.load(Relaxed) {
        return;
    }
    if crate::sched::current_cpu_id() == 0 {
        service(sched, false);
    } else {
        PENDING.store(true, Release);
    }
}

pub fn notify() {
    if !PENDING.load(Acquire) {
        return;
    }
    x86_64::instructions::interrupts::without_interrupts(|| {
        let sent = unsafe { lapic::send_fixed_ipi_bounded(0, interrupts::RESCHEDULE_VECTOR) };
        #[cfg(feature = "time_hr_smp_test")]
        super::trace::add(if sent { 6 } else { 7 }, 1);
        let _ = sent;
    });
}

pub fn doorbell(sched: &Scheduler) {
    if PENDING.load(Acquire) {
        #[cfg(feature = "time_hr_smp_test")]
        super::trace::add(8, 1);
        service_on_bsp(sched, false, true);
    }
}
