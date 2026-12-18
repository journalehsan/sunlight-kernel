#[path = "../../kernel/src/sched/deadline.rs"]
mod deadline;
#[path = "../../kernel/src/arch/x86_64/shadow_clock/math.rs"]
#[allow(dead_code)]
mod math;
#[path = "../../kernel/src/arch/x86_64/clock_event/supervision_state.rs"]
mod state;

use deadline::{Deadline, Owner, Queue, BUDGET};
use state::*;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

fn ms(value: u64) -> u32 {
    (value * 3_579_545).div_ceil(1000) as u32
}

fn armed(raw: u32) -> Progress {
    Progress::new().transition(Phase::Armed, raw)
}

#[test]
fn normal_progress_and_delayed_publication() {
    let mut record = armed(0);
    for index in 1..1000 {
        let raw = ms(10 * index);
        assert_eq!(
            observe(record, raw, record, raw - ms(10)),
            Observation::Fresh
        );
        record = record.complete(raw).unwrap();
    }
    let raw = record.reference();
    assert_eq!(
        observe(record, raw + ms(24), record, raw + ms(14)),
        Observation::Suspect
    );
    let next = record.complete(raw + ms(25)).unwrap();
    assert_eq!(
        observe(next, raw + ms(34), record, raw + ms(24)),
        Observation::Fresh
    );
}

#[test]
fn missing_comparator_across_pm_wrap() {
    let record = armed(0xff_c000);
    let first = record.reference().wrapping_add(ms(22)) & 0xff_ffff;
    let second = record.reference().wrapping_add(ms(32)) & 0xff_ffff;
    assert_eq!(
        observe(record, first, Progress::new(), 0),
        Observation::Suspect
    );
    assert_eq!(
        observe(record, second, record, first),
        Observation::Confirmed
    );
}

#[test]
fn reference_stop_backstep_and_delayed_supervisor_are_inconclusive() {
    let record = armed(ms(100));
    assert_eq!(
        observe(record, ms(125), record, ms(125)),
        Observation::Inconclusive
    );
    assert_eq!(
        observe(record, ms(139), record, ms(140)),
        Observation::Inconclusive
    );
    assert_eq!(
        observe(record, ms(157), record, ms(123)),
        Observation::Inconclusive
    );
    assert_eq!(
        observe(record, ms(167), record, ms(157)),
        Observation::Confirmed
    );
    assert_eq!(
        observe(record, ms(201), record, ms(190)),
        Observation::Inconclusive
    );
}

fn cas(record: &AtomicU64, from: Progress, to: Progress) -> bool {
    record
        .compare_exchange(from.0, to.0, SeqCst, SeqCst)
        .is_ok()
}

#[test]
fn single_claim_and_stale_notification() {
    let initial = armed(17);
    let record = AtomicU64::new(initial.0);
    let claim = initial.transition(Phase::Claimed, 17);
    std::thread::scope(|scope| {
        let claim_once = || cas(&record, initial, claim);
        let first = scope.spawn(claim_once);
        let second = scope.spawn(claim_once);
        assert_ne!(first.join().unwrap(), second.join().unwrap());
    });
    let advanced = claim.complete(23).unwrap();
    record.store(advanced.0, SeqCst);
    assert!(!cas(&record, claim, claim.transition(Phase::Restoring, 24)));
    assert!(!cas(&record, initial, claim));
    assert_eq!(record.load(SeqCst), advanced.0);
}

#[test]
fn no_claims_during_transition_or_after_countdown() {
    let initial = armed(0);
    let claim = initial.transition(Phase::Claimed, 0);
    let state = AtomicU64::new(claim.0);
    let restoring = claim.transition(Phase::Restoring, ms(36));
    assert!(cas(&state, claim, restoring));
    assert_eq!(
        observe(restoring, ms(67), claim, ms(35)),
        Observation::Fresh
    );
    let restored = restoring.transition(Phase::Countdown, ms(36));
    assert!(cas(&state, restoring, restored));
    assert_ne!(restored.generation(), initial.generation());
    assert!(!cas(&state, claim, restoring));
    assert!(restored.complete(ms(50)).is_none());
}

#[test]
fn no_ack_has_no_retry_for_claimed_identity() {
    let claim = armed(0).transition(Phase::Claimed, 0);
    assert!(elapsed(ms(90), ms(35)) > ACK_LIMIT);
    for reference in [ms(40), ms(90), ms(150), ms(300)] {
        assert_eq!(observe(claim, reference, claim, ms(35)), Observation::Fresh);
    }
    let retired = claim.transition(Phase::Retired, 0);
    assert!(retired.complete(ms(301)).is_none());
}

#[test]
fn progress_identity_cannot_wrap_into_a_reusable_generation() {
    let before = Progress(armed(0).0 | 0x7fff_ffff_f800_0000);
    assert!(before.complete(0).is_none());
    assert_eq!(before.generation(), 0);
}

#[test]
fn clock_retirement_keeps_application_epoch_separate_from_event_state() {
    let timeline = math::Timeline::new();
    let reference = math::Reference::new(0, 1_000_000_000);
    let epoch = math::Epoch {
        cycles: 0,
        ns: 1_000_000_000,
        hz: 1_000_000_000,
    };
    let progress = armed(0);
    let before = timeline.guarded(epoch, &reference, || 0, || Some(0));
    timeline.validate(epoch, &reference, || 0, || Some(ms(40)));
    assert!(timeline.failed());
    let later = timeline.guarded(epoch, &reference, || 9_000_000_000, || Some(ms(40)));
    assert!(later >= before && later < before + 41_000_000);
    assert_eq!(progress.generation(), 0);
    assert_eq!(
        progress.transition(Phase::Countdown, ms(40)).generation(),
        1
    );
}

#[test]
fn expiration_continuation_cancellation_and_slot_reuse_after_recovery() {
    let mut queue = Queue::<64>::new();
    let mut serials = Vec::new();
    let owner = |slot, incarnation| Owner {
        slot,
        tid: slot,
        incarnation,
        vm: 7,
    };
    for slot in 0..40 {
        serials.push(
            queue
                .insert(owner(slot, 1), Deadline::absolute(100).unwrap())
                .unwrap()
                .0,
        );
    }
    for _ in 0..BUDGET {
        assert!(queue.pop_due(100).is_some());
    }
    assert!(queue.pending(100));
    let fallback = armed(0).transition(Phase::Countdown, ms(35));
    assert_eq!(fallback.phase(), Phase::Countdown);
    let terminated = owner(33, 1);
    assert!(queue.remove(terminated, serials[33]).is_some());
    let replacement = owner(33, 2);
    let next = queue
        .insert(replacement, Deadline::absolute(110).unwrap())
        .unwrap()
        .0;
    assert!(queue.remove(terminated, next).is_none());
    let remaining = core::iter::from_fn(|| queue.pop_due(100)).count();
    assert_eq!(remaining, 7);
    assert_eq!(queue.pop_due(110).unwrap().owner, replacement);
    assert!(queue.pop_due(u64::MAX).is_none());
}
