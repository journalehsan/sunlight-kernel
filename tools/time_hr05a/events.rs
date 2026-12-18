#[path = "../../kernel/src/sched/deadline.rs"]
mod deadline;
#[path = "../../kernel/src/arch/x86_64/clock_event/plan.rs"]
mod plan;
use deadline::*;
use plan::*;

fn owner(slot: usize) -> Owner {
    Owner {
        slot,
        tid: slot,
        incarnation: 1,
        vm: 1,
    }
}
#[test]
fn range_and_admission() {
    assert!(!calibrated(0, 0));
    assert!(!calibrated(u64::MAX, u32::MAX));
    assert!(calibrated(62500000, 625000));
    assert!(count(0, 1).is_none());
    assert_eq!(count(62500000, 0).unwrap().get(), 3125);
    assert_eq!(count(62500000, 100001).unwrap().get(), 6251);
    assert_eq!(count(u64::MAX, u64::MAX).unwrap().get(), u32::MAX);
    assert_eq!(select(u64::MAX, 0, 0, None), None);
    assert_eq!(select(0, 1, u64::MAX, None), None);
    assert_eq!(select(0, 1, 1, Some(u64::MAX)), Some(PERIOD));
}
#[test]
fn continuation() {
    for size in [31usize, 32, 33, 64, 65, 128, 512] {
        let mut queue = Queue::<512>::new();
        for slot in 0..size {
            queue
                .insert(owner(slot), Deadline::after(10, 5).unwrap())
                .unwrap();
        }
        let mut now = 15;
        let mut batches = 0;
        while queue.pending(now) {
            for _ in 0..BUDGET {
                if queue.pop_due(now).is_none() {
                    break;
                }
            }
            batches += 1;
            let target = select(
                0,
                now,
                now,
                queue.first().map(|entry| entry.deadline.remaining(0)),
            )
            .unwrap();
            if queue.len > 0 {
                assert!(target <= now);
            }
            now += count(1_000_000_000, target.saturating_sub(now))
                .unwrap()
                .get() as u64;
        }
        assert_eq!(batches, size.div_ceil(32));
        assert_eq!(queue.len, 0);
    }
}
#[test]
fn mixed() {
    let mut queue = Queue::<64>::new();
    let mut live = [None; 64];
    let (mut now, mut ticks, mut target) = (0u64, 0, PERIOD);
    let mut seed = 17u64;
    let mut pending = false;
    let mut inserted = 0;
    let mut retired = 0;
    for step in 0..120000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let slot = (seed >> 32) as usize % 64;
        match seed % 8 {
            0..=3 if live[slot].is_none() => {
                let due = now + 1 + (seed >> 19) % 30_000_000;
                let (serial, earlier) = queue
                    .insert(owner(slot), Deadline::absolute(due).unwrap())
                    .unwrap();
                live[slot] = Some((serial, due));
                inserted += 1;
                pending |= earlier && due < target;
            }
            4 => {
                if let Some((serial, _)) = live[slot].take() {
                    assert!(queue.remove(owner(slot), serial).is_some());
                    assert!(queue.remove(owner(slot), serial).is_none());
                    retired += 1;
                }
            }
            5 => {
                if pending {
                    target = target.min(
                        select(
                            ticks,
                            now,
                            now,
                            queue.first().map(|entry| entry.deadline.remaining(0)),
                        )
                        .unwrap(),
                    );
                    pending = false;
                }
            }
            _ => {
                if step % 3 != 0 {
                    now += if step % 101 == 0 {
                        38_000_000
                    } else {
                        (seed >> 12) % 2_000_000
                    };
                }
                if now >= boundary(ticks).unwrap() {
                    ticks = now / PERIOD;
                }
                for _ in 0..BUDGET {
                    let Some(entry) = queue.pop_due(now) else {
                        break;
                    };
                    let (serial, due) = live[entry.owner.slot].take().unwrap();
                    assert_eq!(entry.generation, serial);
                    assert!(due <= now);
                    retired += 1;
                }
                pending = false;
                target = select(
                    ticks,
                    now,
                    now,
                    queue.first().map(|entry| entry.deadline.remaining(0)),
                )
                .unwrap();
            }
        }
        let minimum = live
            .iter()
            .flatten()
            .map(|pair| pair.1)
            .min()
            .unwrap_or(u64::MAX);
        assert!(pending || target <= minimum);
        assert!(target <= boundary(ticks).unwrap());
        assert_eq!(ticks, now / PERIOD);
        assert_eq!(queue.len, inserted - retired);
        assert_eq!(queue.len, live.iter().flatten().count());
    }
}
