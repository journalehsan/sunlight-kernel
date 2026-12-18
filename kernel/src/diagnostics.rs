use crate::arch::x86_64::{clock_event, cpu_identity, serial::Emergency, shadow_clock};
use crate::crash_record::{Build, Features, Frame, Kind, Line, Report, Value};
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use x86_64::structures::idt::{InterruptStackFrame, PageFaultErrorCode};

unsafe extern "C" {
    static __kernel_build_id: [u8; 20];
}

pub const PROFILE: &str = env!("KERNEL_PROFILE");

pub fn build() -> Build<'static> {
    Build(unsafe { &__kernel_build_id })
}

#[repr(align(64))]
struct Progress {
    last_timer: AtomicU64,
    switches: AtomicU64,
    pid: AtomicUsize,
}

static CPU: [Progress; crate::sched::MAX_CORES] = [const {
    Progress {
        last_timer: AtomicU64::new(u64::MAX),
        switches: AtomicU64::new(0),
        pid: AtomicUsize::new(usize::MAX),
    }
}; crate::sched::MAX_CORES];

pub fn timer(cpu: usize) {
    CPU[cpu]
        .last_timer
        .store(crate::timekeeping::global_ticks(), Relaxed);
}

pub fn task(cpu: usize, pid: Option<usize>) {
    CPU[cpu].pid.store(pid.unwrap_or(usize::MAX), Relaxed);
}

pub fn switches(cpu: usize, total: u64) {
    CPU[cpu].switches.store(total, Relaxed);
}

fn current() -> (Option<usize>, Option<usize>) {
    let cpu = cpu_identity::observed_cpu();
    let pid = cpu
        .and_then(|id| CPU.get(id))
        .map(|row| row.pid.load(Relaxed))
        .filter(|&pid| pid != usize::MAX);
    (cpu, pid)
}

fn health(port: &mut Emergency, line: &mut Line, phase: &str, online: u64) {
    for (id, row) in CPU.iter().enumerate() {
        if online & (1u64 << id) != 0 {
            let last = row.last_timer.load(Relaxed);
            port.send(line.render(format_args!(
                "[KHEALTH] v=1 phase={} cpu={} tick={} last_timer={} switches={} source={} event={}",
                phase, id, crate::timekeeping::global_ticks(),
                Value((last != u64::MAX).then_some(last)), row.switches.load(Relaxed),
                Value(source()), Value(clock_event::backend())
            )));
        }
    }
}

fn source() -> Option<&'static str> {
    clock_event::boot_policy().map(|_| shadow_clock::source().0)
}

pub fn shutdown() {
    if let Some(mut port) = Emergency::acquire() {
        health(
            &mut port,
            &mut Line::new(),
            "shutdown",
            cpu_identity::online_mask(),
        );
    }
}

pub fn fatal(kind: Kind) {
    if let Some(mut port) = Emergency::acquire() {
        supplement(&mut port, &mut Line::new(), kind, current(), None);
    }
}

pub fn exception(
    kind: Kind,
    stack: &InterruptStackFrame,
    error: Option<u64>,
    address: Option<u64>,
) {
    let Some(mut port) = Emergency::acquire() else {
        return;
    };
    let mut line = Line::new();
    let identity = current();
    let frame = Frame {
        rip: stack.instruction_pointer.as_u64(),
        rsp: stack.stack_pointer.as_u64(),
        cs: stack.code_segment.0,
        ss: stack.stack_segment.0,
        flags: stack.cpu_flags.bits(),
        error,
    };
    if let Some(address) = address {
        let code = PageFaultErrorCode::from_bits_retain(error.unwrap_or(0));
        port.send(line.render(format_args!(
            "[FAULT] Page Fault at {address:#x}: code={code:?}"
        )));
    } else {
        port.send(line.render(format_args!(
            "[FAULT] #{} pid={} rip={:#x} rsp={:#x} err={:#x}",
            Value(kind.fields().1),
            Value(identity.1),
            frame.rip,
            frame.rsp,
            error.unwrap_or(0)
        )));
        let name = match kind {
            Kind::Divide => "Divide Error",
            Kind::InvalidOpcode => "Invalid Opcode",
            Kind::DoubleFault => "Double Fault",
            Kind::Protection => "General Protection Fault",
            _ => "Exception",
        };
        if matches!(kind, Kind::Protection) {
            port.send(line.render(format_args!(
                "[INT] {name}: {stack:?} code={}",
                error.unwrap_or(0)
            )));
        } else {
            port.send(line.render(format_args!("[INT] {name}: {stack:?}")));
        }
    }
    supplement(&mut port, &mut line, kind, identity, Some(frame));
}

fn supplement(
    port: &mut Emergency,
    line: &mut Line,
    kind: Kind,
    (cpu, pid): (Option<usize>, Option<usize>),
    frame: Option<Frame>,
) {
    let online = cpu_identity::online_mask();
    let fatal = frame.as_ref().is_none_or(|saved| saved.cs & 3 == 0);
    let report = Report {
        kind,
        build: build(),
        profile: PROFILE,
        features: Features(env!("KERNEL_FEATURES")),
        cpu,
        pid,
        ticks: crate::timekeeping::global_ticks(),
        online,
        source: source(),
        event: clock_event::backend(),
        boot: clock_event::boot_policy(),
        frame,
    };
    port.send(line.render(format_args!("{report}")));
    if fatal {
        health(port, line, "fault", online);
    }
}
