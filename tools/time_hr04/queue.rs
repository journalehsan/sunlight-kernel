include!("../../kernel/src/sched/deadline.rs");
#[test]
fn continued_registration_cannot_overtake_due_work() {
    for population in [1, 8, 16, 31, 32, 33, 63, 64, 65, 128, 512] {
        let mut queue = Queue::<512>::new();
        for slot in 0..population {
            queue.insert(owner(slot), Deadline(100)).unwrap();
        }
        let mut seen = 0;
        for tick in 0..population.div_ceil(BUDGET) {
            let now = 100 + tick as u64 * 10;
            let before = population - seen;
            let mut freed = Vec::new();
            for _ in 0..BUDGET {
                let Some(entry) = queue.pop_due(now) else {
                    break;
                };
                assert_eq!(entry.owner, owner(seen));
                freed.push(seen);
                seen += 1;
            }
            assert_eq!(freed.len(), before.min(BUDGET));
            println!(
                "batch {population} {now} {before} {} {} {:?}",
                freed.len(),
                population - seen,
                queue.first().map(|e| e.deadline)
            );
            for slot in freed {
                queue.insert(owner(slot), Deadline(1000)).unwrap();
            }
        }
        assert_eq!(seen, population);
        for slot in 0..population {
            assert_eq!(queue.pop_due(1000).unwrap().owner, owner(slot));
        }
        assert_eq!(queue.len, 0);
    }
}

#[test]
fn serialized_kill_and_replacement() {
    let mut queue = Queue::<512>::new();
    for cycle in 0..1000 {
        let old = Owner {
            incarnation: cycle,
            ..owner(4)
        };
        let (token, _) = queue.insert(old, Deadline(1)).unwrap();
        if cycle % 2 == 0 {
            assert!(queue.remove(old, token).is_some());
            assert!(queue.pop_due(1).is_none());
        } else {
            assert_eq!(queue.pop_due(1).unwrap().generation, token);
            assert!(queue.remove(old, token).is_none());
        }
        let next = Owner {
            incarnation: cycle + 1,
            vm: 4,
            ..old
        };
        let (fresh, _) = queue.insert(next, Deadline(2)).unwrap();
        assert!(queue.remove(old, fresh).is_none());
        assert!(queue.remove(next, token).is_none());
        assert_eq!(queue.pop_due(2).unwrap().owner, next);
        assert!(queue.first().is_none());
    }
}
fn owner(slot: usize) -> Owner {
    Owner {
        slot,
        tid: slot + 10,
        incarnation: 1,
        vm: 3,
    }
}
#[test]
fn bounds() {
    let end = i64::MAX as u64;
    assert_eq!(Deadline::after(end, 0).unwrap().remaining(end), 0);
    assert!(Deadline::after(end, 1).is_none());
    assert!(Deadline::after(1, u64::MAX).is_none());
    assert!(Deadline::absolute(1).unwrap().due(2));
    println!("queue bytes {}", std::mem::size_of::<Queue<512>>());
}
#[test]
fn capacity_and_budget() {
    let mut queue = Queue::<512>::new();
    assert!(queue.first().is_none());
    for slot in 0..512 {
        assert!(queue.insert(owner(slot), Deadline(43)).is_some())
    }
    assert!(queue.insert(owner(512), Deadline(1)).is_none());
    for now in [10, 42, 42] {
        assert!(queue.pop_due(now).is_none());
    }
    for batch in 0..16 {
        assert!(queue.pending(43));
        for offset in 0..BUDGET {
            assert_eq!(
                queue.pop_due(43).unwrap().owner.slot,
                batch * BUDGET + offset
            );
        }
    }
    assert!(!queue.pending(43));
}
#[test]
fn cancellation_and_reuse() {
    let mut queue = Queue::<8>::new();
    for slot in (0..8).rev() {
        queue.insert(owner(slot), Deadline(slot as u64)).unwrap();
    }
    for slot in [0, 4, 7] {
        let generation = 8 - slot as u64;
        assert!(queue.remove(owner(slot), generation).is_some());
        assert!(queue.remove(owner(slot), generation).is_none());
        let new = Owner {
            incarnation: 2,
            ..owner(slot)
        };
        let (next, _) = queue.insert(new, Deadline(100)).unwrap();
        assert!(queue.remove(owner(slot), next).is_none());
        assert!(queue.remove(new, generation).is_none());
    }
    while let Some(entry) = queue.pop_due(100) {
        assert!(queue.remove(entry.owner, entry.generation).is_none());
    }
    queue.serial = u64::MAX;
    assert!(queue.insert(owner(0), Deadline(1)).is_none());
}
#[test]
fn mixed_model() {
    let mut queue = Queue::<64>::new();
    let mut model = [None::<Entry>; 64];
    let mut seed = 837348u64;
    let mut now = 0;
    let mut serial = 0;
    for step in 0..150000 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let slot = seed as usize % 64;
        let mut task = owner(slot);
        task.incarnation = step;
        let earliest = |model: &[Option<Entry>]| {
            model
                .iter()
                .flatten()
                .copied()
                .min_by_key(|entry| (entry.deadline.0, entry.generation))
        };
        match (seed >> 8) % 5 {
            0 | 1 => {
                let deadline = Deadline(now + (seed >> 16) % 32);
                let result = queue.insert(task, deadline);
                if model[slot].is_none() {
                    serial += 1;
                    assert_eq!(result.unwrap().0, serial);
                    model[slot] = Some(Entry {
                        kind: Kind::Sleep,
                        owner: task,
                        deadline,
                        generation: serial,
                    });
                } else {
                    assert!(result.is_none())
                }
            }
            2 => {
                if let Some(entry) = model[slot].take() {
                    assert!(queue.remove(entry.owner, entry.generation).is_some())
                } else {
                    assert!(queue.remove(task, serial).is_none())
                }
            }
            _ => {
                now += (seed >> 20) % 2;
                let expected = earliest(&model).filter(|entry| entry.deadline.0 <= now);
                assert_eq!(queue.pop_due(now), expected);
                if let Some(entry) = expected {
                    model[entry.owner.slot] = None;
                }
            }
        }
        assert_eq!(queue.first(), earliest(&model));
        assert_eq!(queue.len, model.iter().flatten().count());
        for (index, cell) in queue.heap.iter().enumerate() {
            assert_eq!(cell.is_some(), index < queue.len);
            assert_eq!(queue.positions[index].is_some(), model[index].is_some());
            if let Some(entry) = cell {
                assert_eq!(model[entry.owner.slot], *cell);
                assert_eq!(
                    queue.positions[entry.owner.slot].unwrap().get() as usize,
                    index + 1
                );
                if index > 0 {
                    assert!(queue.heap[(index - 1) / 2].unwrap().key() <= entry.key());
                }
            }
        }
    }
}
