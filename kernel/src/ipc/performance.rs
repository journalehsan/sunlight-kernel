use crate::process::IpcCallId;

#[derive(Clone, Copy)]
struct Point {
    cpu: usize,
    ticks: u64,
}

impl Point {
    fn now() -> Self {
        Self {
            cpu: crate::sched::current_cpu_id(),
            ticks: stamp(),
        }
    }

    fn since(self, start: Self) -> Option<u64> {
        (self.cpu == start.cpu)
            .then(|| self.ticks.checked_sub(start.ticks))
            .flatten()
    }
}

struct Transit {
    call: IpcCallId,
    sequence: u64,
    enqueue: Point,
    receive: Option<Point>,
    reply: Option<Point>,
    wake: Option<Point>,
    consumed: bool,
}

static TRANSIT: spin::Mutex<Option<Transit>> = spin::Mutex::new(None);

pub(crate) fn selected(label: u64, sequence: u64) -> bool {
    label == 0x5100 && sequence % 512 == 256
}

pub(super) fn enqueue(call: IpcCallId, sequence: u64) {
    *TRANSIT.lock() = Some(Transit {
        call,
        sequence,
        enqueue: Point::now(),
        receive: None,
        reply: None,
        wake: None,
        consumed: false,
    });
}

pub(super) enum Stage {
    Receive,
    Reply,
    Wake,
    Consumed,
}

pub(super) fn mark(call: IpcCallId, stage: Stage) {
    if let Some(sample) = TRANSIT.lock().as_mut().filter(|sample| sample.call == call) {
        match stage {
            Stage::Receive => sample.receive = Some(Point::now()),
            Stage::Reply => sample.reply = Some(Point::now()),
            Stage::Wake => sample.wake = Some(Point::now()),
            Stage::Consumed => sample.consumed = true,
        }
    }
}

pub(crate) fn returned(pid: usize, sequence: u64, dispatch_ticks: u64) {
    let end = Point::now();
    let mut slot = TRANSIT.lock();
    if !slot
        .as_ref()
        .is_some_and(|row| row.call.pid == pid && row.sequence == sequence && row.consumed)
    {
        return;
    }
    let row = slot.take().unwrap();
    drop(slot);
    if let (Some(receive), Some(reply), Some(wake)) = (row.receive, row.reply, row.wake) {
        crate::serial_println!(
            "[IPC-TRANSIT] seq={} dispatch={} enqueue_receive={:?} reply_wake={:?} wake_return={:?}",
            sequence, dispatch_ticks, receive.since(row.enqueue), wake.since(reply), end.since(wake),
        );
    }
}

#[inline]
pub(crate) fn stamp() -> u64 {
    unsafe {
        core::arch::x86_64::_mm_lfence();
        let ticks = core::arch::x86_64::_rdtsc();
        core::arch::x86_64::_mm_lfence();
        ticks
    }
}

pub(crate) fn sparse_tick(sched: &mut crate::sched::Scheduler, hhdm: x86_64::VirtAddr, tick: u64) {
    use crate::process::Process;
    use crate::PMM;

    let original = sched.processes.len();
    for extra in [0, 64] {
        for offset in 0..extra {
            let Ok(task) = (unsafe {
                Process::try_new(
                    0x7fff_2000 + offset,
                    0,
                    "ipc-tick-probe",
                    &mut PMM.lock(),
                    hhdm,
                )
            }) else {
                break;
            };
            sched.processes.push(task);
        }
        let mut samples = [0; 129];
        let mut brackets = [0; 129];
        for (sample, bracket) in samples.iter_mut().zip(&mut brackets) {
            let start = stamp();
            *bracket = stamp() - start;
            let start = stamp();
            super::expire_deadlines(sched, tick);
            *sample = stamp() - start;
        }
        samples.sort_unstable();
        brackets.sort_unstable();
        assert_eq!(sched.ipc_call_deadline_slots.len(), 1);
        crate::serial_println!(
            "[IPC-TICK] slots={} calls={} receives={} median={} p99={} bracket={}",
            sched.processes.len(),
            sched.ipc_call_deadline_slots.len(),
            sched.ipc_recv_deadline_slots.len(),
            samples[64],
            samples[127],
            brackets[64],
        );
    }
    while sched.processes.len() > original {
        let mut task = sched.processes.pop().unwrap();
        unsafe {
            task.address_space
                .reclaim_user_space(&mut PMM.lock(), hhdm, true);
        }
    }
}
