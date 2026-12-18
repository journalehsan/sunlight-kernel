include!("../../kernel/src/sched/deadline.rs");

fn main() {
    for count in [1, 8, 32, 64, 128, 512] {
        let mut queue = Queue::<512>::new();
        let owner = |slot| Owner {
            slot,
            tid: slot + 1,
            incarnation: 1,
            vm: 1,
        };
        for slot in 1..count {
            queue.insert(owner(slot), Deadline(slot as u64)).unwrap();
        }
        let mut durations = [0u128; 3];
        for _ in 0..100000 {
            let start = std::time::Instant::now();
            let (generation, _) = std::hint::black_box(&mut queue)
                .insert(owner(0), Deadline(0))
                .unwrap();
            let registered = std::time::Instant::now();
            std::hint::black_box(std::hint::black_box(&queue).first());
            let inspected = std::time::Instant::now();
            assert!(std::hint::black_box(&mut queue)
                .remove(owner(0), generation)
                .unwrap());
            durations[2] += inspected.elapsed().as_nanos();
            durations[1] += (inspected - registered).as_nanos();
            durations[0] += (registered - start).as_nanos();
        }
        println!("{count} {:?}", durations.map(|value| value / 100000));
    }
}
