//! Bounded pointer trace storage and the opt-in viewer ABI.

pub struct Line {
    bytes: [u8; 256],
    len: usize,
}

impl Line {
    pub const fn new() -> Self {
        Self {
            bytes: [0; 256],
            len: 0,
        }
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }
}

impl core::fmt::Write for Line {
    fn write_str(&mut self, value: &str) -> core::fmt::Result {
        let end = self.len + value.len();
        self.bytes
            .get_mut(self.len..end)
            .ok_or(core::fmt::Error)?
            .copy_from_slice(value.as_bytes());
        self.len = end;
        Ok(())
    }
}

pub const SYSCALL: u64 = super::SunlightSyscall::InputDiagnostic as u64;
pub const STATUS: u64 = 0;
pub const START: u64 = 1;
pub const MARK: u64 = 2;
pub const FREEZE: u64 = 3;
pub const READ: u64 = 4;
pub const EMIT: u64 = 5;

#[repr(u64)]
#[derive(Clone, Copy)]
pub enum Source {
    Usb = 0,
    Aux = 1,
    Route = 2,
    Display = 3,
    Shell = 4,
    Marker = 5,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Status {
    pub session: u64,
    pub records: u64,
    pub dropped: u64,
    pub flags: u64,
}

impl Status {
    pub fn recording(self) -> bool {
        self.flags & 1 != 0
    }
    pub fn automatic(self) -> bool {
        self.flags & 2 != 0
    }
}

#[derive(Clone, Copy)]
pub struct Record {
    pub sequence: u64,
    pub millis: u64,
    text: [u8; 216],
    length: u8,
}

impl Record {
    const EMPTY: Self = Self {
        sequence: 0,
        millis: 0,
        text: [0; 216],
        length: 0,
    };

    pub fn text(&self) -> &str {
        core::str::from_utf8(&self.text[..usize::from(self.length)]).unwrap_or("")
    }
}

pub struct Capture<const N: usize> {
    records: [Record; N],
    next: u64,
    session: u64,
    first: u64,
    count: u64,
    dropped: u64,
    second: u64,
    budget: [u16; 5],
    recording: bool,
}

impl<const N: usize> Capture<N> {
    pub const fn new() -> Self {
        Self {
            records: [Record::EMPTY; N],
            next: 0,
            session: 0,
            first: 0,
            count: 0,
            dropped: 0,
            second: 0,
            budget: [0; 5],
            recording: false,
        }
    }

    pub fn start(&mut self, millis: u64) {
        self.session += 1;
        self.first = self.next;
        self.count = 0;
        self.dropped = 0;
        self.second = millis / 1000;
        self.budget.fill(0);
        self.recording = true;
        self.push(millis, Source::Marker, "CAPTURE START");
    }

    pub fn freeze(&mut self, millis: u64) {
        self.push(millis, Source::Marker, "CAPTURE FREEZE");
        self.recording = false;
    }

    pub fn push(&mut self, millis: u64, source: Source, text: &str) -> bool {
        if !self.recording || N == 0 {
            return false;
        }
        if self.second != millis / 1000 {
            self.second = millis / 1000;
            self.budget.fill(0);
        }
        if !matches!(source, Source::Marker) {
            let count = &mut self.budget[source as usize];
            if *count >= 96 {
                self.dropped += 1;
                return false;
            }
            *count += 1;
        }
        let record = &mut self.records[(self.next % N as u64) as usize];
        record.sequence = self.next + 1;
        record.millis = millis;
        let mut length = 0;
        for byte in text.trim_end().bytes().take(record.text.len()) {
            record.text[length] = if byte.is_ascii_graphic() || byte == b' ' {
                byte
            } else {
                b'?'
            };
            length += 1;
        }
        record.length = length as u8;
        self.next += 1;
        if self.count == N as u64 {
            self.first += 1;
            self.dropped += 1;
        } else {
            self.count += 1;
        }
        true
    }

    pub fn status(&self, auto: bool) -> Status {
        Status {
            session: self.session,
            records: self.count,
            dropped: self.dropped,
            flags: u64::from(self.recording) | (u64::from(auto) << 1),
        }
    }

    pub fn frozen_record(&self, index: u64) -> Option<&Record> {
        if self.recording || index >= self.count {
            return None;
        }
        self.records.get(((self.first + index) % N as u64) as usize)
    }
}

#[cfg(target_arch = "x86_64")]
fn call(operation: u64, pointer: u64, length: u64, arg: u64) -> u64 {
    let result;
    unsafe {
        core::arch::asm!(
            "syscall",
            inlateout("rax") super::native_syscall_number(super::SunlightSyscall::InputDiagnostic) => result,
            in("rdi") operation, in("rsi") pointer, in("rdx") length, in("r10") arg,
            lateout("rcx") _, lateout("r11") _,
            options(nostack),
        );
    }
    result
}

#[cfg(target_arch = "x86_64")]
pub fn emit(source: Source, text: &str) {
    call(EMIT, text.as_ptr() as u64, text.len() as u64, source as u64);
}

#[cfg(target_arch = "x86_64")]
pub fn control(operation: u64) -> Option<Status> {
    let mut status = Status::default();
    (call(
        operation,
        &mut status as *mut Status as u64,
        core::mem::size_of::<Status>() as u64,
        0,
    ) == 0)
        .then_some(status)
}

#[cfg(target_arch = "x86_64")]
pub fn read(index: u64, buffer: &mut [u8]) -> Option<&str> {
    let length = call(READ, buffer.as_mut_ptr() as u64, buffer.len() as u64, index);
    core::str::from_utf8(buffer.get(..usize::try_from(length).ok()?)?).ok()
}

#[cfg(test)]
mod capture_tests {
    use super::*;

    #[test]
    fn bounded_sessions_freeze_and_reject_invalid_reads() {
        let mut capture = Capture::<3>::new();
        capture.start(10);
        capture.push(20, Source::Usb, "old");
        capture.push(30, Source::Usb, "retained\x1b");
        assert!(capture.frozen_record(0).is_none());
        capture.freeze(40);
        assert_eq!(capture.status(false).dropped, 1);
        assert_eq!(capture.frozen_record(1).unwrap().text(), "retained?");
        assert!(capture.frozen_record(3).is_none());
        let seq = capture.frozen_record(2).unwrap().sequence;
        assert!(!capture.push(45, Source::Usb, "after freeze"));
        capture.start(50);
        capture.freeze(60);
        assert_eq!(capture.status(false).session, 2);
        assert_eq!(capture.status(false).dropped, 0);
        assert_eq!(capture.frozen_record(0).unwrap().sequence, seq + 1);
    }

    #[test]
    fn sampling_drops_count_and_does_not_block_markers() {
        let mut capture = Capture::<128>::new();
        capture.start(1);
        for _ in 0..96 {
            assert!(capture.push(1, Source::Aux, "packet"));
        }
        assert!(!capture.push(2, Source::Aux, "dropped"));
        assert!(capture.push(2, Source::Marker, "MARK"));
        assert!(capture.push(1000, Source::Aux, "new bucket"));
        assert_eq!(capture.status(false).dropped, 1);
    }
}
