use super::super::{lapic, shadow_clock};
use crate::serial_println;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Policy {
    Default,
    Auto,
    Periodic,
    Invalid,
}

use core::sync::atomic::{AtomicU8, Ordering};

static BOOT_POLICY: AtomicU8 = AtomicU8::new(0);

pub(crate) fn boot_policy() -> Option<&'static str> {
    Some(match BOOT_POLICY.load(Ordering::Relaxed) {
        1 => "default",
        2 => "auto",
        3 => "periodic",
        4 => "invalid",
        _ => return None,
    })
}

fn policy(cmdline: &str) -> Policy {
    let mut policy = Policy::Default;
    for option in cmdline.split_ascii_whitespace() {
        let requested = match option {
            "clockevent=auto" => Policy::Auto,
            "clockevent=periodic" => Policy::Periodic,
            "clockevent" => Policy::Invalid,
            _ if option.starts_with("clockevent=") => Policy::Invalid,
            _ => continue,
        };
        if policy != Policy::Default {
            return Policy::Invalid;
        }
        policy = requested;
    }
    policy
}

fn selected(backend: &str, eligible: bool, reason: &str, min_ns: u64) {
    let (source, resolution) = shadow_clock::source();
    serial_println!(
        "[CLOCKEVENT] source={} resolution_ns={} backend={} tick_hz={} lapic_hz={} divider=16 min_event_ns={} eligible={} reason={}",
        source, resolution, backend, crate::timekeeping::TICK_HZ,
        lapic::timer_frequency_hz(), min_ns, eligible, reason
    );
}

pub(crate) fn configure(cmdline: &str) {
    let policy = policy(cmdline);
    BOOT_POLICY.store(policy as u8 + 1, Ordering::Relaxed);
    #[cfg(any(time_hr_production, feature = "time_hr_auto_qualification"))]
    if matches!(policy, Policy::Default | Policy::Auto) && !cfg!(feature = "time_hr_tsc_deadline") {
        use core::sync::atomic::Ordering::Release;
        candidate::PENDING.store(true, Release);
        return;
    }
    selected(
        "lapic-periodic",
        false,
        match policy {
            Policy::Invalid => "invalid-clockevent",
            Policy::Periodic => "compatibility-override",
            _ if cfg!(feature = "time_hr_oneshot") => "isolated-diagnostic-build",
            _ => "auto-not-qualified-for-ordinary-release",
        },
        crate::timekeeping::NS_PER_TICK,
    );
}

#[cfg(any(time_hr_production, feature = "time_hr_auto_qualification"))]
pub(super) mod candidate {
    use super::*;
    use crate::sched::{Scheduler, SCHEDULER_READY};
    use core::sync::atomic::{
        AtomicBool,
        Ordering::{AcqRel, Acquire, Relaxed, Release},
    };

    pub(super) static PENDING: AtomicBool = AtomicBool::new(false);
    static STARTING: AtomicBool = AtomicBool::new(false);

    pub(in super::super) fn admission() -> Result<u32, &'static str> {
        use super::super::plan;
        if !SCHEDULER_READY.load(Acquire) {
            return Err("scheduler-not-ready");
        }
        if !shadow_clock::qualified() {
            return Err("monotonic-source-not-qualified");
        }
        if !matches!(
            super::super::super::cpu_identity::topology().count(),
            1 | 2 | 4
        ) {
            return Err("topology-outside-candidate-envelope");
        }
        if !lapic::bsp_xapic_ready() {
            return Err("bsp-xapic-unavailable");
        }
        let hz = lapic::timer_frequency_hz();
        if !plan::calibrated(hz, lapic::timer_initial_count())
            || !plan::candidate_rate(hz)
            || !lapic::periodic_ready()
        {
            return Err("lapic-calibration-or-periodic-readback");
        }
        shadow_clock::sample_pm().ok_or("pm-reference-unavailable")
    }

    pub(crate) fn activate(sched: &Scheduler) {
        if PENDING.load(Relaxed) && PENDING.swap(false, AcqRel) {
            super::super::owner::activate_candidate(sched);
        }
    }

    pub(in super::super) fn rejected(reason: &str) {
        selected(
            "lapic-periodic",
            false,
            reason,
            crate::timekeeping::NS_PER_TICK,
        );
    }

    pub(in super::super) fn armed() {
        STARTING.store(true, Release);
    }

    pub(crate) fn stale_first_arrival() -> bool {
        if !STARTING.load(Relaxed) {
            return false;
        }
        if lapic::oneshot_running() {
            return true;
        }
        STARTING.store(false, Relaxed);
        selected(
            "lapic-oneshot",
            true,
            "first-expired-countdown",
            super::super::plan::MIN_NS,
        );
        false
    }

    pub(in super::super) fn demoted(reason: &str, restored: bool) {
        STARTING.store(false, Relaxed);
        let (source, _) = shadow_clock::source();
        serial_println!(
            "[CLOCKEVENT] transition=lapic-oneshot-to-periodic source={} reason={} periodic_readback={}",
            source, reason, restored
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{policy, Policy};

    #[test]
    fn only_explicit_supported_policy_tokens_are_recognized() {
        assert_eq!(policy("noquiet"), Policy::Default);
        assert_eq!(policy("input_diag=usb clockevent=auto"), Policy::Auto);
        assert_eq!(policy("clockevent=periodic"), Policy::Periodic);
        for argument in ["clockevent", "clockevent=", "clockevent=tsc-deadline"] {
            assert_eq!(policy(argument), Policy::Invalid);
        }
    }

    #[test]
    fn ambiguous_policy_is_periodic_even_if_one_value_is_valid() {
        for arguments in [
            "clockevent=auto clockevent=periodic",
            "clockevent=auto clockevent=auto",
            "clockevent=periodic clockevent=wrong",
        ] {
            assert_eq!(policy(arguments), Policy::Invalid);
        }
    }
}
