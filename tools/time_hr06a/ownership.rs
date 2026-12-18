extern crate sunlight_ipc;

mod sched {
    pub mod deadline {
        include!("../../kernel/src/sched/deadline.rs");
    }
}
#[path = "../../kernel/src/ipc/absolute_receive.rs"]
mod absolute_receive;

use absolute_receive::Wait;
use sched::deadline::{Deadline, Kind, Owner, Queue, BUDGET};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use sunlight_ipc::IpcReceiveError::*;

fn owner(slot: usize, incarnation: u64) -> Owner {
    Owner {
        slot,
        tid: slot + 1,
        incarnation,
        vm: incarnation + 1,
    }
}

fn deadline(ns: u64) -> Deadline {
    Deadline::absolute(ns).unwrap()
}

fn wait(endpoint: u32, ns: u64, generation: u64) -> Wait<u64> {
    Wait {
        token: u64::from(endpoint),
        endpoint,
        deadline: deadline(ns),
        generation,
        result: None,
    }
}

#[test]
fn first_owner_wins_and_replacement_cannot_consume_stale_entry() {
    for delivery_first in [false, true] {
        let mut heap = Queue::<2>::new();
        let original = owner(0, 21);
        let (generation, _) = heap
            .insert_kind(original, deadline(100), Kind::IpcReceive(15))
            .unwrap();
        let old = heap.first().unwrap();
        let mut active = wait(15, 100, generation);
        let mut fifo = VecDeque::new();
        assert!(heap.pop_due(99).is_none());
        if delivery_first {
            fifo.push_back(11);
            assert!(active.pending_for(15));
            assert_eq!(heap.remove(original, generation), Some(true));
            assert!(active.complete(Ok(fifo.pop_front().unwrap())));
            assert!(heap.pop_due(100).is_none());
            assert!(!active.complete(Err(Timeout)));
            assert_eq!(active.result, Some(Ok(11)));
        } else {
            assert!(active.matches_entry(heap.pop_due(100).unwrap()));
            assert!(active.complete(Err(Timeout)));
            fifo.push_back(11);
            assert!(!active.pending_for(15));
            assert!(!active.complete(Ok(11)));
            assert_eq!(fifo.pop_front(), Some(11));
        }
        let replacement = owner(0, 22);
        let (fresh, _) = heap
            .insert_kind(replacement, deadline(100), Kind::IpcReceive(15))
            .unwrap();
        let mut next = wait(15, 100, fresh);
        assert!(!next.matches_entry(old));
        assert!(heap.remove(original, fresh).is_none());
        assert!(heap.remove(replacement, generation).is_none());
        assert!(next.matches_entry(heap.first().unwrap()));
        assert_eq!(heap.remove(replacement, fresh), Some(true));
        assert!(next.complete(Err(PeerClosed)));
        assert!(!next.complete(Err(Interrupted)));
        assert!(heap.first().is_none());
    }
}

#[test]
fn all_512_slots_and_one_budget_for_both_kinds() {
    let mut heap = Queue::<512>::new();
    for slot in 0..512 {
        let result = if slot % 2 == 0 {
            heap.insert(owner(slot, 1), deadline(20))
        } else {
            heap.insert_kind(owner(slot, 1), deadline(20), Kind::IpcReceive(slot as u32))
        };
        assert!(result.is_some());
    }
    assert!(heap
        .insert_kind(owner(0, 2), deadline(19), Kind::IpcReceive(900))
        .is_none());
    assert!(heap.pop_due(19).is_none());
    for batch in 0..16 {
        for offset in 0..BUDGET {
            let slot = BUDGET * batch + offset;
            let found = heap.pop_due(20).unwrap();
            assert_eq!(found.owner, owner(slot, 1));
            assert_eq!(
                found.kind,
                if slot % 2 == 0 {
                    Kind::Sleep
                } else {
                    Kind::IpcReceive(slot as u32)
                }
            );
        }
        assert_eq!(heap.pending(20), batch != 15);
    }
    assert_eq!(heap.len, 0);
}

#[test]
fn mixed_operations_reconcile_fifo_and_wait_identity() {
    const SLOTS: usize = 32;
    let mut heap = Queue::<SLOTS>::new();
    let mut waits: [Option<Wait<u64>>; SLOTS] = [None; SLOTS];
    let mut generation = [0; SLOTS];
    let mut fifo: [VecDeque<u64>; SLOTS] = std::array::from_fn(|_| VecDeque::new());
    let mut owned = BTreeMap::new();
    let mut sent = BTreeSet::new();
    let mut settled = BTreeSet::new();
    let mut seed = 0x4852_060a_u64;
    let mut now = 0;
    let mut serial = 0;
    let mut counts = [0; 7];
    for step in 0..200_000_u64 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let slot = (seed as usize >> 8) % SLOTS;
        let endpoint = slot as u32;
        let id = owner(slot, generation[slot]);
        let key = (slot, id.incarnation);
        let action = seed % 7;
        counts[action as usize] += 1;
        match action {
            0 | 1 if !owned.contains_key(&key) => {
                if action == 1 {
                    if let Some(message) = fifo[slot].pop_front() {
                        assert!(settled.insert(message));
                        continue;
                    }
                }
                let due = now + 1 + (seed >> 16) % 128;
                let kind = if action == 0 {
                    Kind::Sleep
                } else {
                    Kind::IpcReceive(endpoint)
                };
                let (ticket, earlier) = heap.insert_kind(id, deadline(due), kind).unwrap();
                assert_eq!(earlier, owned.values().all(|&(other, _, _)| due < other));
                serial += 1;
                assert_eq!(ticket, serial);
                if action == 1 {
                    waits[slot] = Some(wait(endpoint, due, ticket));
                }
                assert!(owned.insert(key, (due, ticket, kind)).is_none());
            }
            2 => {
                assert!(sent.insert(step));
                fifo[slot].push_back(step);
                if let Some(mut waiting) = waits[slot].take() {
                    assert!(waiting.pending_for(endpoint));
                    let (due, ticket, kind) = owned.remove(&key).unwrap();
                    assert_eq!(kind, Kind::IpcReceive(endpoint));
                    assert_eq!(waiting.deadline, deadline(due));
                    assert!(heap.remove(id, ticket).is_some());
                    let message = fifo[slot].pop_front().unwrap();
                    assert!(settled.insert(message));
                    assert!(waiting.complete(Ok(message)));
                    assert!(!waiting.complete(Err(Timeout)));
                }
            }
            3 | 4 | 5 => {
                if let Some((_, ticket, _)) = owned.remove(&key) {
                    assert!(heap.remove(id, ticket).is_some());
                    if let Some(mut waiting) = waits[slot].take() {
                        assert!(waiting.complete(Err(match action {
                            3 => Interrupted,
                            4 => PeerClosed,
                            _ => Cancelled,
                        })));
                    }
                    assert!(heap.remove(id, ticket).is_none());
                }
                if action >= 4 {
                    generation[slot] += 1;
                    for message in fifo[slot].drain(..) {
                        assert!(settled.insert(message));
                    }
                }
            }
            6 => {
                now += seed % 5;
                for _ in 0..BUDGET {
                    let expected = owned.iter().min_by_key(|(_, value)| (value.0, value.1));
                    let actual = heap.pop_due(now);
                    let Some((&expired, &(due, ticket, kind))) =
                        expected.filter(|(_, v)| v.0 <= now)
                    else {
                        assert!(actual.is_none());
                        break;
                    };
                    let entry = actual.unwrap();
                    assert_eq!(entry.owner, owner(expired.0, expired.1));
                    assert_eq!(
                        (entry.generation, entry.kind, entry.deadline),
                        (ticket, kind, deadline(due))
                    );
                    if let Some(mut waiting) = waits[expired.0].take() {
                        assert!(waiting.matches_entry(entry));
                        assert!(waiting.complete(Err(Timeout)));
                    }
                    owned.remove(&expired).unwrap();
                }
            }
            _ => {}
        }
        assert_eq!(heap.len, owned.len());
        assert_eq!(
            heap.first()
                .map(|entry| (entry.deadline.remaining(0), entry.generation)),
            owned.values().map(|&(due, ticket, _)| (due, ticket)).min()
        );
        assert_eq!(
            sent.len(),
            settled.len() + fifo.iter().map(VecDeque::len).sum::<usize>()
        );
    }
    for messages in fifo {
        for message in messages {
            assert!(settled.insert(message));
        }
    }
    assert_eq!(sent, settled);
    for ((slot, incarnation), (_, ticket, _)) in owned {
        assert!(heap.remove(owner(slot, incarnation), ticket).is_some());
        if let Some(mut waiting) = waits[slot].take() {
            assert!(waiting.complete(Err(Cancelled)));
        }
    }
    assert!(waits.iter().all(Option::is_none));
    assert_eq!(heap.len, 0);
    println!(
        "200000 operations, outcomes drawn {counts:?}, reconciled {} messages",
        sent.len()
    );
}
