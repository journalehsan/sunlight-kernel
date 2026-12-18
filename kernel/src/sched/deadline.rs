#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Deadline(u64);

impl Deadline {
    pub fn absolute(ns: u64) -> Option<Self> {
        (ns <= i64::MAX as u64).then_some(Self(ns))
    }
    pub fn after(now: u64, duration: u64) -> Option<Self> {
        Self::absolute(now.checked_add(duration)?)
    }
    pub fn remaining(self, now: u64) -> u64 {
        self.0.saturating_sub(now)
    }
    pub fn due(self, now: u64) -> bool {
        self.remaining(now) == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Owner {
    pub slot: usize,
    pub tid: usize,
    pub incarnation: u64,
    pub vm: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Sleep,
    IpcReceive(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub deadline: Deadline,
    pub generation: u64,
    pub owner: Owner,
    pub kind: Kind,
}

impl Entry {
    fn key(self) -> (Deadline, u64) {
        (self.deadline, self.generation)
    }
}

pub const BUDGET: usize = 32;
pub struct Queue<const N: usize> {
    heap: [Option<Entry>; N],
    positions: [Option<core::num::NonZeroU16>; N],
    pub len: usize,
    serial: u64,
}

impl<const N: usize> Queue<N> {
    pub const fn new() -> Self {
        assert!(N <= u16::MAX as usize);
        Self {
            heap: [None; N],
            positions: [None; N],
            len: 0,
            serial: 0,
        }
    }
    pub fn first(&self) -> Option<Entry> {
        self.heap.first().copied().flatten()
    }
    pub fn pending(&self, now: u64) -> bool {
        self.first().is_some_and(|entry| entry.deadline.due(now))
    }
    fn put(&mut self, index: usize, entry: Entry) {
        self.positions[entry.owner.slot] = core::num::NonZeroU16::new((index + 1) as u16);
        self.heap[index] = Some(entry);
    }
    fn place(&mut self, mut index: usize, entry: Entry) {
        while index > 0 {
            let parent = (index - 1) / 2;
            let above = self.heap[parent].unwrap();
            if above.key() <= entry.key() {
                break;
            }
            self.put(index, above);
            index = parent;
        }
        while index * 2 + 1 < self.len {
            let mut child = index * 2 + 1;
            if child + 1 < self.len
                && self.heap[child + 1].unwrap().key() < self.heap[child].unwrap().key()
            {
                child += 1
            }
            let below = self.heap[child].unwrap();
            if below.key() >= entry.key() {
                break;
            }
            self.put(index, below);
            index = child;
        }
        self.put(index, entry);
    }
    pub fn insert(&mut self, owner: Owner, deadline: Deadline) -> Option<(u64, bool)> {
        self.insert_kind(owner, deadline, Kind::Sleep)
    }
    pub fn insert_kind(
        &mut self,
        owner: Owner,
        deadline: Deadline,
        kind: Kind,
    ) -> Option<(u64, bool)> {
        if self.len == N || self.positions.get(owner.slot)?.is_some() {
            return None;
        }
        self.serial = self.serial.checked_add(1)?;
        let earlier = self.first().is_none_or(|entry| deadline < entry.deadline);
        let index = self.len;
        self.len += 1;
        self.place(
            index,
            Entry {
                owner,
                deadline,
                generation: self.serial,
                kind,
            },
        );
        Some((self.serial, earlier))
    }
    pub fn remove(&mut self, owner: Owner, generation: u64) -> Option<bool> {
        let index = self.positions.get(owner.slot)?.as_ref()?.get() as usize - 1;
        let entry = self.heap[index]?;
        if entry.owner != owner || entry.generation != generation {
            return None;
        }
        self.positions[owner.slot] = None;
        self.len -= 1;
        let last = self.heap[self.len].take().unwrap();
        if index != self.len {
            self.place(index, last)
        }
        Some(index == 0)
    }
    pub fn pop_due(&mut self, now: u64) -> Option<Entry> {
        let entry = self.first()?;
        if !entry.deadline.due(now) {
            return None;
        }
        self.remove(entry.owner, entry.generation)?;
        Some(entry)
    }
}
