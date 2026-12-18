use super::*;
use core::sync::atomic::Ordering::Relaxed;

const WIDTH: usize = 25;
static ROWS: [[AtomicU64; WIDTH]; 512] = [const { [const { AtomicU64::new(0) }; WIDTH] }; 512];
static SEQ: AtomicU64 = AtomicU64::new(0);
static TARGET: AtomicU64 = AtomicU64::new(0);
static ARRIVED: AtomicU64 = AtomicU64::new(0);

pub fn stamp() -> u64 {
    unsafe {
        core::arch::x86_64::_mm_lfence();
        core::arch::x86_64::_rdtsc()
    }
}
pub fn mark(field: usize, value: u64) {
    ROWS[SEQ.load(Relaxed) as usize % 512][field].store(value, Relaxed);
}
pub struct Timer(pub usize);
impl Drop for Timer {
    fn drop(&mut self) {
        if self.0 == 0 {
            mark(17, stamp());
            SEQ.fetch_add(1, Ordering::Release);
        }
    }
}
pub fn read(op: u64, arg: u64) -> u64 {
    match op {
        92 => SEQ.load(Ordering::Acquire),
        93 => ROWS[(arg / WIDTH as u64) as usize % 512][arg as usize % WIDTH].load(Relaxed),
        94 => crate::arch::x86_64::interrupts::tsc_hz(),
        95 => current_cpu_id() as u64,
        96 => TARGET.swap(arg, Relaxed),
        97 => TARGET.load(Relaxed),
        98 => ARRIVED.fetch_add(arg, Relaxed),
        99 => ARRIVED.swap(0, Relaxed),
        109 => NEXT.swap(0, Relaxed),
        110 => NEXT.load(Relaxed),
        111 if arg < 512 * 11 => EVENTS[arg as usize / 11][arg as usize % 11].load(Relaxed),
        100 => BORROWER_SLOTS_REUSED.load(Relaxed) as u64,
        _ => u64::MAX,
    }
}
impl Scheduler {
    pub(crate) fn hr_resources(&self, op: u64) -> u64 {
        let live = self
            .processes
            .iter()
            .filter(|p| p.state != ProcessState::Reaped);
        match op {
            101 => live.count() as u64,
            102 => live.filter(|p| !p.owns_address_space).count() as u64,
            103 => self.processes.len() as u64,
            104 => crate::memory::heap::heap_stats().free as u64,
            105 => crate::PMM.lock().free_page_count() as u64,
            106 => self.current_process_index().unwrap() as u64,
            107 => self.current_process().foreground.incarnation,
            108 => live.filter(|p| p.sleep_wait.is_some()).count() as u64,
            _ => u64::MAX,
        }
    }
}

pub(crate) fn hr06_label(label: u64) -> bool {
    matches!(label, 0x4852_0600 | 0x4852_0601)
}

// Written and read under SCHEDULER. Stop on overflow so lost events are visible.
static EVENTS: [[AtomicU64; 11]; 512] = [const { [const { AtomicU64::new(0) }; 11] }; 512];
static NEXT: AtomicU64 = AtomicU64::new(0);

impl Scheduler {
    pub(super) fn hr_event(&self, slot: usize, event: u64, generation: u64, target: u64) {
        let index = NEXT.fetch_add(1, Relaxed);
        let Some(row) = EVENTS.get(index as usize) else {
            return;
        };
        let p = &self.processes[slot];
        let owner = self.native_group_owner_index(slot).unwrap_or(slot);
        for (cell, value) in row.iter().zip([
            event,
            current_cpu_id() as u64,
            self.processes[owner].pid as u64,
            p.pid as u64,
            slot as u64,
            p.foreground.incarnation,
            p.address_space.identity().generation,
            generation,
            target,
            p.queued_on_core as u64,
            self.sleep_count(),
        ]) {
            cell.store(value, Relaxed);
        }
    }
}
