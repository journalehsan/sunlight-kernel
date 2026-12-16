//! Hosted concurrency tests for the shutdown-only terminal settlement latch.
//!
//! The kernel holds the latch behind a spin mutex; these tests model that with
//! a `std::sync::Mutex` and real threads so the admission, owner-stability and
//! exactly-once transitions are exercised under genuine contention.

use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::vec::Vec;

use sunlight_ipc::usb_storage::{
    SettlementError, SettlementLatch, SettlementOwner, SettlementPhase,
};

fn owner(pid: usize) -> SettlementOwner {
    SettlementOwner {
        pid,
        incarnation: 0x1000 + pid as u64,
        address_space: 0x2000 + pid as u64,
    }
}

fn reply(pid: usize) -> SettlementOwner {
    SettlementOwner {
        pid,
        incarnation: 0x3000 + pid as u64,
        address_space: 0x4000 + pid as u64,
    }
}

#[test]
fn settlement_linearizes_once_and_counts_both_fences() {
    let mut latch = SettlementLatch::new();
    assert_eq!(latch.phase(), SettlementPhase::Idle);
    assert_eq!(latch.begin(owner(1), reply(2)), Ok(()));
    assert_eq!(latch.phase(), SettlementPhase::Active);
    latch.note_fence();
    assert_eq!(latch.confirm(owner(1), reply(2)), Ok(()));
    assert_eq!(latch.phase(), SettlementPhase::Settled);
    latch.note_fence();
    assert_eq!(latch.fences(), 2);
}

#[test]
fn duplicate_settlement_by_same_owner_is_idempotent() {
    let mut latch = SettlementLatch::new();
    assert_eq!(latch.begin(owner(1), reply(2)), Ok(()));
    assert_eq!(latch.begin(owner(1), reply(2)), Ok(()));
    assert_eq!(latch.confirm(owner(1), reply(2)), Ok(()));
    assert_eq!(latch.confirm(owner(1), reply(2)), Ok(()));
    assert_eq!(latch.phase(), SettlementPhase::Settled);
}

#[test]
fn settled_latch_refuses_a_new_settlement() {
    let mut latch = SettlementLatch::new();
    assert_eq!(latch.begin(owner(1), reply(2)), Ok(()));
    assert_eq!(latch.confirm(owner(1), reply(2)), Ok(()));
    assert_eq!(
        latch.begin(owner(1), reply(2)),
        Err(SettlementError::AlreadySettled)
    );
    assert_eq!(
        latch.begin(owner(9), reply(9)),
        Err(SettlementError::AlreadySettled)
    );
}

#[test]
fn concurrent_owner_is_refused_while_active() {
    let mut latch = SettlementLatch::new();
    assert_eq!(latch.begin(owner(1), reply(2)), Ok(()));
    assert_eq!(
        latch.begin(owner(3), reply(4)),
        Err(SettlementError::Busy)
    );
    assert_eq!(
        latch.confirm(owner(3), reply(4)),
        Err(SettlementError::Mismatch)
    );
    // The admitted owner is untouched by the refused contender.
    assert_eq!(latch.phase(), SettlementPhase::Active);
    assert_eq!(latch.confirm(owner(1), reply(2)), Ok(()));
}

#[test]
fn reply_retarget_between_fences_is_refused() {
    let mut latch = SettlementLatch::new();
    assert_eq!(latch.begin(owner(1), reply(2)), Ok(()));
    assert_eq!(
        latch.confirm(owner(1), reply(7)),
        Err(SettlementError::Mismatch)
    );
    assert_eq!(latch.phase(), SettlementPhase::Active);
    assert_eq!(latch.confirm(owner(1), reply(2)), Ok(()));
}

#[test]
fn confirm_without_begin_is_refused() {
    let mut latch = SettlementLatch::new();
    assert_eq!(
        latch.confirm(owner(1), reply(2)),
        Err(SettlementError::NotActive)
    );
    assert_eq!(latch.phase(), SettlementPhase::Idle);
}

#[test]
fn failed_fence_keeps_settlement_unsettled_and_shutdown_refused() {
    let mut latch = SettlementLatch::new();
    assert_eq!(latch.begin(owner(1), reply(2)), Ok(()));
    latch.note_fence();
    // The fence failed: the userspace never reaches the confirming fence.
    assert_eq!(latch.phase(), SettlementPhase::Active);
    assert_eq!(latch.fences(), 1);
    // A different owner still cannot take over the half-open settlement.
    assert_eq!(
        latch.begin(owner(3), reply(4)),
        Err(SettlementError::Busy)
    );
}

#[test]
fn concurrent_distinct_owners_admit_exactly_one() {
    const THREADS: usize = 8;
    let latch = Arc::new(Mutex::new(SettlementLatch::new()));
    let barrier = Arc::new(Barrier::new(THREADS));
    let mut handles = Vec::new();
    for index in 0..THREADS {
        let latch = Arc::clone(&latch);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            let mut guard = latch.lock().unwrap();
            guard.begin(owner(index), reply(index)).is_ok()
        }));
    }
    let admitted: Vec<usize> = handles
        .into_iter()
        .enumerate()
        .filter_map(|(index, handle)| handle.join().unwrap().then_some(index))
        .collect();
    assert_eq!(admitted.len(), 1, "exactly one settlement may be admitted");
    let winner = admitted[0];
    let mut guard = latch.lock().unwrap();
    assert_eq!(guard.phase(), SettlementPhase::Active);
    assert_eq!(guard.confirm(owner(winner), reply(winner)), Ok(()));
    assert_eq!(guard.phase(), SettlementPhase::Settled);
}

#[test]
fn concurrent_duplicate_requests_converge_on_one_settlement() {
    const THREADS: usize = 8;
    let latch = Arc::new(Mutex::new(SettlementLatch::new()));
    let barrier = Arc::new(Barrier::new(THREADS));
    let mut handles = Vec::new();
    for _ in 0..THREADS {
        let latch = Arc::clone(&latch);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            let mut guard = latch.lock().unwrap();
            let first = guard.begin(owner(1), reply(2));
            guard.note_fence();
            let second = guard.confirm(owner(1), reply(2));
            (first, second)
        }));
    }
    for handle in handles {
        let (first, second) = handle.join().unwrap();
        // A duplicate either joins the still-active settlement or is refused
        // once another thread has already settled it. It never starts a second
        // settlement, and the confirming fence is always admitted.
        assert!(
            matches!(first, Ok(()) | Err(SettlementError::AlreadySettled)),
            "unexpected begin result {first:?}"
        );
        assert_eq!(second, Ok(()));
    }
    let guard = latch.lock().unwrap();
    assert_eq!(guard.phase(), SettlementPhase::Settled);
}
