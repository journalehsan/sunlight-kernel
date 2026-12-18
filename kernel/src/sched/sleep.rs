use super::{
    deadline::{Deadline, Owner, BUDGET},
    request_reschedule_on, ProcessState, Scheduler, CORE_STATES,
};
use crate::{
    arch::x86_64::shadow_clock::monotonic_now_ns as now,
    process::thread_admission::MAX_THREAD_TASK_SLOTS,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wait {
    Pending(u64),
    Expired,
    Interrupted,
}

#[cfg(feature = "time_hr_smp_test")]
fn cycles() -> u64 {
    unsafe {
        core::arch::x86_64::_mm_lfence();
        core::arch::x86_64::_rdtsc()
    }
}

impl Scheduler {
    #[cfg(any(time_hr_production, feature = "time_hr_oneshot"))]
    pub(crate) fn first_sleep(&self) -> Option<u64> {
        self.deadlines.first().map(|entry| entry.deadline.remaining(0))
    }
    #[cfg(feature = "time_hr_smp_test")]
    pub(super) fn trace_sleep_dispatch(&mut self, slot: usize) {
        let task = &mut self.processes[slot];
        if task.sleep_wait == Some(Wait::Expired) && task.sleep_trace[3] == 0 {
            task.sleep_trace[3] = now();
            self.hr_event(slot, 4, 0, 0);
        }
    }
    fn sleep_owner(&self, slot: usize) -> Owner {
        let task = &self.processes[slot];
        Owner {
            slot,
            tid: task.pid,
            incarnation: task.foreground.incarnation,
            vm: task.address_space.identity().generation,
        }
    }
    #[cfg(feature = "time_hr_smp_test")]
    pub(crate) fn sleep_count(&self) -> u64 {
        self.deadlines.len as u64
    }

    pub(crate) fn sleep_monotonic(&mut self, value: u64, mode: u64) -> Option<u64> {
        let Some(slot) = self.current_process_index() else {
            return Some(u64::MAX);
        };
        if self.processes[slot].is_exiting() {
            return Some(u64::MAX);
        }
        if let Some(wait) = self.processes[slot].sleep_wait {
            if matches!(wait, Wait::Pending(_)) {
                return None;
            }
            #[cfg(feature = "time_hr_smp_test")]
            self.hr_event(slot, 5, 0, 0);
            self.processes[slot].sleep_wait = None;
            return Some(u64::from(wait == Wait::Interrupted));
        }
        let start = now();
        #[cfg(feature = "time_hr_smp_test")]
        {
            self.processes[slot].sleep_trace = [start, 0, 0, 0];
        }
        let deadline = match mode {
            0 => Deadline::absolute(value),
            1 => Deadline::after(start, value),
            _ => return Some(u64::MAX),
        };
        let Some(deadline) = deadline else {
            return Some(2);
        };
        if deadline.due(start) {
            return Some(0);
        }
        for state in &CORE_STATES[..self.online_cores] {
            let mut core = state.lock();
            let extra = MAX_THREAD_TASK_SLOTS.saturating_sub(core.rr_queue.len());
            if core.rr_queue.try_reserve_exact(extra).is_err() {
                return Some(3);
            }
        }
        let owner = self.sleep_owner(slot);
        #[cfg(feature = "time_hr_smp_test")]
        let begin = cycles();
        let Some((generation, _earlier)) = self.deadlines.insert(owner, deadline) else {
            return Some(3);
        };
        #[cfg(feature = "time_hr_smp_test")]
        {
            self.sleep_stats[0] += 1;
            self.sleep_stats[3] = self.sleep_stats[3].max(self.deadlines.len as u64);
            self.sleep_stats[4] += cycles() - begin;
            self.sleep_stats[12] |= 1 << super::current_cpu_id();
        }
        self.processes[slot].sleep_wait = Some(Wait::Pending(generation));
        self.processes[slot].block_start_tick = self.global_tick;
        self.set_state(slot, ProcessState::BlockedOnDeadline);
        #[cfg(any(time_hr_production, feature = "time_hr_oneshot"))]
        if _earlier {
            crate::arch::x86_64::clock_event::inserted(self, deadline.remaining(0));
        }
        #[cfg(feature = "time_hr_smp_test")]
        self.hr_event(slot, 1, generation, deadline.remaining(0));
        None
    }
    fn cancel_sleep(&mut self, slot: usize) -> bool {
        let Some(Wait::Pending(generation)) = self.processes[slot].sleep_wait else {
            return false;
        };
        let owner = self.sleep_owner(slot);
        #[cfg(feature = "time_hr_smp_test")]
        let begin = cycles();
        if self.deadlines.remove(owner, generation).is_none() {
            return false;
        }
        #[cfg(feature = "time_hr_smp_test")]
        {
            self.sleep_stats[14] = crate::arch::x86_64::shadow_clock::diagnostic(66);
            self.sleep_stats[5] += cycles() - begin;
            self.sleep_stats[2] += 1;
            self.hr_event(slot, 2, generation, 0);
        }
        true
    }
    pub(super) fn retire_sleep(&mut self, slot: usize) {
        #[cfg(feature = "time_hr_smp_test")]
        self.hr_event(slot, 6, 0, 0);
        self.cancel_sleep(slot);
        self.processes[slot].sleep_wait = None;
    }
    pub(super) fn interrupt_sleep(&mut self, slot: usize) {
        if self.cancel_sleep(slot) {
            self.finish_sleep(slot, Wait::Interrupted)
        }
    }
    fn finish_sleep(&mut self, slot: usize, result: Wait) {
        self.processes[slot].sleep_wait = Some(result);
        self.record_wakeup(slot, false);
        self.processes[slot].state = ProcessState::Ready;
        self.processes[slot].priority_wake_pending = true;
        #[cfg(feature = "time_hr_smp_test")]
        {
            self.processes[slot].sleep_trace[2] = now();
        }
        #[cfg(feature = "time_hr_smp_test")]
        let enqueue = cycles();
        if let Some(cpu) = self.live_owner_core(slot) {
            request_reschedule_on(cpu)
        } else {
            let target = self.target_core_for_process(slot);
            self.enqueue_process_to_core(slot, target);
        }
        #[cfg(feature = "time_hr_smp_test")]
        if result == Wait::Expired {
            self.sleep_stats[13] = cycles() - enqueue;
        }
    }
    pub(crate) fn expire_sleeps(&mut self) {
        #[cfg(feature = "time_hr_smp_test")]
        use super::hr_trace::mark;
        #[cfg(feature = "time_hr_smp_test")]
        {
            mark(8, self.deadlines.len as u64);
            let lookup = cycles();
            mark(
                9,
                self.deadlines
                    .first()
                    .map_or(0, |e| e.deadline.remaining(0)),
            );
            for field in 10..15 {
                mark(field, 0);
            }
            mark(19, 0);
            mark(20, 0);
            mark(21, cycles() - lookup);
            mark(15, cycles());
        }
        if self.deadlines.first().is_none() {
            #[cfg(feature = "time_hr_smp_test")]
            mark(10, cycles());
            return;
        }
        #[cfg(feature = "time_hr_smp_test")]
        let begin = cycles();
        #[cfg(feature = "time_hr_smp_test")]
        let (mut wake, mut count) = (0, 0);
        #[cfg(feature = "time_hr_smp_test")]
        let (mut removal, mut insertion) = (0, 0);
        let timestamp = now();
        for _ in 0..BUDGET {
            #[cfg(feature = "time_hr_smp_test")]
            let pop = cycles();
            let Some(entry) = self.deadlines.pop_due(timestamp) else {
                break;
            };
            #[cfg(feature = "time_hr_smp_test")]
            {
                removal += cycles() - pop;
            }
            let slot = entry.owner.slot;
            if self.sleep_owner(slot) != entry.owner
                || self.processes[slot].sleep_wait != Some(Wait::Pending(entry.generation))
                || self.processes[slot].state != ProcessState::BlockedOnDeadline
            {
                continue;
            }
            #[cfg(feature = "time_hr_smp_test")]
            {
                self.sleep_stats[1] += 1;
                self.processes[slot].sleep_trace[1] = timestamp;
                crate::arch::x86_64::clock_event::trace::capture(slot);
            }
            #[cfg(feature = "time_hr_smp_test")]
            let before = cycles();
            self.finish_sleep(slot, Wait::Expired);
            #[cfg(feature = "time_hr_smp_test")]
            {
                wake += cycles() - before;
                insertion += self.sleep_stats[13];
                self.hr_event(slot, 3, entry.generation, timestamp);
                count += 1;
            }
        }
        let _pending = self.deadlines.pending(timestamp);
        #[cfg(feature = "time_hr_smp_test")]
        {
            let cost = cycles() - begin;
            mark(10, cycles());
            mark(11, timestamp);
            mark(12, count);
            mark(13, wake);
            mark(19, removal);
            mark(20, insertion);
            mark(
                14,
                self.deadlines
                    .first()
                    .map_or(0, |e| e.deadline.remaining(0)),
            );
            self.sleep_stats[6] += cost;
            self.sleep_stats[7] += 1;
            self.sleep_stats[8] = self.sleep_stats[8].max(cost);
            self.sleep_stats[9] += u64::from(_pending);
        }
    }
}
