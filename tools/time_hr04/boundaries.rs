//! rustc --test --edition=2021 tools/time_hr04/boundaries.rs
//! Exercise the real locked operations. Dispatch and cleanup are explicit
//! fixture transitions. They never run halfway through a scheduler operation.
#![allow(dead_code)]
#[path = "../../kernel/src/sched/deadline.rs"]
mod deadline;
#[path = "../../kernel/src/arch/x86_64/shadow_clock/math.rs"]
mod math;
#[path = "../../kernel/src/sched/sleep.rs"]
mod sleep;
use sleep::Wait;
use std::cell::Cell;
thread_local! {
    static NOW:Cell<u64>=const {Cell::new(0)};
    static POSTS:Cell<usize>=const {Cell::new(0)};
}
mod arch {
    pub mod x86_64 {
        pub mod shadow_clock {
            pub fn monotonic_now_ns() -> u64 {
                crate::NOW.get()
            }
        }
    }
}
mod process {
    pub mod thread_admission {
        pub const MAX_THREAD_TASK_SLOTS: usize = 512;
    }
}
struct Core;
struct State {
    rr_queue: Vec<usize>,
}
impl Core {
    fn lock(&self) -> State {
        State {
            rr_queue: Vec::new(),
        }
    }
}
static CORE_STATES: [Core; 1] = [Core];
fn request_reschedule_on(_: usize) {
    POSTS.set(POSTS.get() + 1)
}
#[derive(PartialEq, Debug)]
enum ProcessState {
    Running,
    BlockedOnDeadline,
    Ready,
    Finished,
    Reaped,
}
use ProcessState::*;
struct Identity {
    generation: u64,
    incarnation: u64,
}
impl Identity {
    fn identity(&self) -> &Self {
        self
    }
}
struct Task {
    pid: usize,
    foreground: Identity,
    address_space: Identity,
    sleep_wait: Option<Wait>,
    state: ProcessState,
    block_start_tick: u64,
    priority_wake_pending: bool,
    queued: bool,
}
impl Task {
    fn new(id: usize) -> Self {
        let identity = || Identity {
            generation: id as u64,
            incarnation: id as u64,
        };
        Self {
            pid: id,
            foreground: identity(),
            address_space: identity(),
            sleep_wait: None,
            state: Running,
            block_start_tick: 0,
            priority_wake_pending: false,
            queued: false,
        }
    }
    fn is_exiting(&self) -> bool {
        matches!(self.state, Finished | Reaped)
    }
}
struct Scheduler {
    processes: [Task; 4],
    deadlines: deadline::Queue<4>,
    global_tick: u64,
    online_cores: usize,
    current: usize,
    live: bool,
    wakes: usize,
}
impl Scheduler {
    fn new() -> Self {
        NOW.set(0);
        POSTS.set(0);
        Self {
            processes: std::array::from_fn(|i| Task::new(i + 10)),
            deadlines: deadline::Queue::new(),
            global_tick: 0,
            online_cores: 1,
            current: 0,
            live: false,
            wakes: 0,
        }
    }
    fn current_process_index(&self) -> Option<usize> {
        Some(self.current)
    }
    fn set_state(&mut self, i: usize, state: ProcessState) {
        self.processes[i].state = state
    }
    fn live_owner_core(&self, _: usize) -> Option<usize> {
        self.live.then_some(0)
    }
    fn target_core_for_process(&self, _: usize) -> usize {
        0
    }
    fn record_wakeup(&mut self, i: usize, _: bool) {
        assert_eq!(self.processes[i].state, BlockedOnDeadline);
        self.wakes += 1;
    }
    fn enqueue_process_to_core(&mut self, i: usize, _: usize) {
        assert_eq!(self.processes[i].state, Ready);
        assert!(!std::mem::replace(&mut self.processes[i].queued, true));
    }
    fn terminate(&mut self) {
        self.retire_sleep(0);
        self.processes[0].state = Finished;
        self.processes[0].queued = false;
    }
}
#[test]
fn termination_cuts() {
    for live in [false, true] {
        for cut in 0..5 {
            let mut s = Scheduler::new();
            s.live = live;
            if cut > 0 {
                assert_eq!(s.sleep_monotonic(10, 0), None);
            }
            let stale = s.deadlines.first();
            NOW.set(10);
            if cut >= 2 {
                s.expire_sleeps();
                assert_eq!(s.processes[0].queued, !live);
                assert_eq!(POSTS.get(), live as usize);
                assert_eq!(s.processes[0].sleep_wait, Some(Wait::Expired));
                if cut >= 3 {
                    s.processes[0].queued = false;
                    s.set_state(0, Running);
                }
                if cut == 4 {
                    assert_eq!(s.sleep_monotonic(10, 0), Some(0));
                }
            }
            s.terminate();
            assert_eq!(s.sleep_monotonic(20, 0), Some(u64::MAX));
            assert_eq!(s.deadlines.len, 0);
            s.set_state(0, Reaped);
            s.expire_sleeps();
            assert_eq!(s.wakes, (cut >= 2) as usize);
            s.processes[0] = Task::new(20);
            s.live = false;
            for target in 11..111 {
                assert_eq!(s.sleep_monotonic(target, 0), None);
                if let Some(old) = stale {
                    assert!(s.deadlines.remove(old.owner, old.generation).is_none());
                }
                s.expire_sleeps();
                assert_eq!(s.processes[0].state, BlockedOnDeadline);
                NOW.set(target);
                s.expire_sleeps();
                s.interrupt_sleep(0);
                assert!(s.processes[0].queued);
                s.processes[0].queued = false;
                s.set_state(0, Running);
                assert_eq!(s.sleep_monotonic(target, 0), Some(0));
                assert_eq!(s.deadlines.len, 0);
            }
            assert_eq!(s.wakes, 100 + (cut >= 2) as usize);
        }
    }
}

#[test]
fn recovery_cuts() {
    use math::{Epoch, Reference, Timeline};
    for raw in [0, 3600000000000] {
        let clock = Timeline::new();
        let pm = Reference::new(0, 0);
        let epoch = Epoch {
            cycles: 0,
            ns: 0,
            hz: 1000000000,
        };
        let mut s = Scheduler::new();
        for i in 0..4 {
            s.current = i;
            assert_eq!(s.sleep_monotonic(2000000000, 0), None);
        }
        let stale = clock.guarded(
            epoch,
            &pm,
            || {
                s.interrupt_sleep(1);
                assert!(!clock.failed());
                clock.validate(epoch, &pm, || raw, || Some(3579545));
                assert!(clock.failed());
                s.interrupt_sleep(2);
                s.terminate();
                15000000
            },
            || None,
        );
        assert_eq!(stale, 0);
        assert_eq!(s.deadlines.len, 1);
        assert_eq!(
            s.deadlines.first().unwrap().deadline.remaining(0),
            2000000000
        );
        for seconds in 1..=2 {
            pm.refresh(|| Some(3579545 * seconds));
            NOW.set(clock.guarded(epoch, &pm, || panic!(), || None));
            s.expire_sleeps();
            assert_eq!(s.deadlines.len, 2 - seconds as usize);
        }
        assert_eq!(s.wakes, 3);
        for i in 1..4 {
            s.current = i;
            assert_eq!(s.sleep_monotonic(2000000000, 0), Some((i != 3) as u64));
        }
    }
}
