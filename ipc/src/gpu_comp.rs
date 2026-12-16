use super::{raw_syscall, IpcMsg, SunlightSyscall};

pub const ENDPOINT: &str = "gpu.comp.v1";
pub const CALLER: u64 = 0x4743_5045;
pub const VERSION: u64 = 1;
pub const HELLO: u64 = 0x474300;
pub const CREATE: u64 = HELLO + 1;
pub const DESTROY: u64 = HELLO + 2;
pub const RESIZE: u64 = HELLO + 3;
pub const QUERY: u64 = HELLO + 4;
pub const SUBMIT: u64 = HELLO + 5;
pub const POLL: u64 = HELLO + 6;
pub const CANCEL: u64 = HELLO + 7;
pub const DISCONNECT: u64 = HELLO + 8;
pub const REPLY: u64 = HELLO + 9;
pub const COMPLETE: u64 = HELLO + 10;
pub const ERROR: u64 = HELLO + 11;
pub const BIND_CUBE: u64 = HELLO + 12;
pub const RENDER: u64 = HELLO + 13;
pub const ACQUIRE: u64 = HELLO + 14;
pub const FRAME_READY: u64 = HELLO + 15;
pub const XRGB8888: u64 = 1;
pub fn display_caller(pid: u64) -> u64 {
    unsafe {
        raw_syscall(
            SunlightSyscall::ProcessIsAlive,
            pid,
            0,
            CALLER + 1,
            0,
            0,
            0,
            0,
        )
        .0
    }
}

#[repr(u64)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Created = 1,
    Ready,
    Submitted,
    InFlight,
    Completed,
    Cancelled,
    Destroyed,
}
#[repr(u64)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fault {
    Malformed = 1,
    Version,
    Denied,
    Stale,
    Limit,
    Busy,
    Sequence,
    Transition,
    Unsupported,
}

pub fn request(op: u64, epoch: u64, handle: u64, arg: u64) -> IpcMsg {
    IpcMsg::with_label(op)
        .word(0, VERSION)
        .word(1, epoch)
        .word(2, handle)
        .word(3, arg)
}
pub const fn size(width: u32, height: u32) -> u64 {
    (width as u64) << 32 | height as u64
}
pub fn caller_incarnation(pid: u64) -> u64 {
    unsafe { raw_syscall(SunlightSyscall::ProcessIsAlive, pid, 0, CALLER, 0, 0, 0, 0).0 }
}
