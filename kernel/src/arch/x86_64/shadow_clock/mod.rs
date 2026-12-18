mod math;
#[cfg(all(feature = "time_hr_test", not(feature = "time_hr_smp_test")))]
mod probe;
#[cfg(feature = "time_hr_smp_test")]
#[path = "smp_probe.rs"]
mod probe;

static ANCHOR: Once<math::Reference> = Once::new();
static REFERENCE_PORT: Once<Option<u16>> = Once::new();

pub(super) fn sample_pm() -> Option<u32> {
    REFERENCE_PORT.get().copied().flatten().map(pm)
}
#[cfg(feature = "time_hr_smp_test")]
pub(super) fn reference() -> u64 {
    sample_pm().map_or(u64::MAX, u64::from)
}
use super::{acpi, cpu_topology::MAX_CPUS, interrupts};
use crate::serial_println;
use core::{
    arch::x86_64::__cpuid,
    sync::atomic::{
        AtomicU64,
        Ordering::{Acquire, Relaxed, Release},
    },
};
use math::{Epoch, Skew, Timeline};
use spin::Once;

static EPOCH: Once<Option<Epoch>> = Once::new();
static TIME: Timeline = Timeline::new();

fn ordered() -> u64 {
    let (low, high): (u32, u32);
    unsafe {
        core::arch::asm!("lfence","rdtsc","lfence",out("eax")low,out("edx")high,options(nostack,preserves_flags))
    }
    (high as u64) << 32 | low as u64
}

#[cfg(feature = "time_hr_tsc_deadline")]
pub(super) fn event_epoch() -> Option<Epoch> {
    EPOCH.get().copied().flatten().filter(|_| !TIME.failed())
}

#[cfg(feature = "time_hr_tsc_deadline")]
pub(super) fn event_counter() -> u64 {
    ordered()
}

pub fn monotonic_now_ns() -> u64 {
    read_with(primary)
}
fn read_with(cycles: impl FnOnce() -> u64) -> u64 {
    match EPOCH.get() {
        Some(Some(epoch)) => TIME.guarded(*epoch, ANCHOR.get().unwrap(), cycles, sample_pm),
        Some(None) => TIME.coarse(crate::timekeeping::monotonic_ns),
        None => TIME.watermark(),
    }
}

pub(super) fn periodic() {
    if let Some(Some(epoch)) = EPOCH.get() {
        TIME.validate(*epoch, ANCHOR.get().unwrap(), primary, sample_pm);
    }
}
#[cfg(any(time_hr_production, feature = "time_hr_oneshot"))]
pub(super) fn qualified() -> bool {
    matches!(EPOCH.get(), Some(Some(_))) && !TIME.failed()
}
fn primary() -> u64 {
    #[cfg(feature = "time_hr_smp_test")]
    match INJECT.load(Acquire) {
        0 => (),
        1 => return ordered().saturating_add(EPOCH.get().unwrap().unwrap().hz * 3600),
        frozen => return frozen,
    }
    ordered()
}
#[cfg(feature = "time_hr_smp_test")]
static INJECT: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "time_hr_smp_test")]
pub(crate) fn diagnostic(op: u64) -> u64 {
    if !matches!(EPOCH.get(), Some(Some(_))) {
        return u64::MAX;
    }
    match op {
        66 => TIME.failed() as u64,
        67 => ANCHOR.get().unwrap().cached(),
        68 => primary(),
        69 | 70 => {
            let raw = if op == 69 { ordered() } else { 1 };
            let _ = INJECT.compare_exchange(0, raw, Release, Relaxed);
            primary()
        }
        _ => u64::MAX,
    }
}
#[allow(dead_code)]
pub fn monotonic_now_us() -> u64 {
    monotonic_now_ns() / 1000
}

pub(super) fn info_v1() -> u64 {
    use ::sunlight_ipc::monotonic::ClockMode;
    let (mode, resolution) = snapshot();
    mode.encode_v1(resolution as u32)
}

fn snapshot() -> (::sunlight_ipc::monotonic::ClockMode, u64) {
    use ::sunlight_ipc::monotonic::ClockMode::*;
    match EPOCH.get().copied().flatten() {
        Some(epoch) if !TIME.failed() => (HighResolution, 1_000_000_000u64.div_ceil(epoch.hz)),
        Some(_) => (Degraded, crate::timekeeping::NS_PER_TICK),
        _ => (Coarse, crate::timekeeping::NS_PER_TICK),
    }
}

pub fn source() -> (&'static str, u64) {
    use ::sunlight_ipc::monotonic::ClockMode::*;
    let (mode, resolution) = snapshot();
    let name = match mode {
        HighResolution => "tsc",
        Degraded => "acpi-pm",
        Coarse => "ticks",
    };
    (name, resolution)
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Caps {
    tsc: bool,
    invariant: bool,
    rdtscp: bool,
    deadline: bool,
    intel: bool,
    hypervisor: bool,
    kvm: bool,
    hz: u64,
    crystal: Option<u64>,
    base_mhz: u32,
}
fn discover(id: usize) -> Caps {
    let vendor = __cpuid(0);
    let basic = __cpuid(1);
    let ext = __cpuid(0x80000000).eax;
    let hypervisor = basic.ecx >> 31 != 0;
    let hv = hypervisor.then(|| __cpuid(0x40000000));
    let kvm = hv.is_some_and(|v| [v.ebx, v.ecx, v.edx] == [0x4b4d564b, 0x564b4d56, 0x4d]);
    let hz = if kvm && hv.unwrap().eax >= 0x40000010 {
        __cpuid(0x40000010).eax as u64 * 1000
    } else {
        0
    };
    let crystal = (vendor.eax >= 0x15).then(|| __cpuid(0x15)).and_then(|v| {
        if v.ecx == 0 || v.ebx == 0 {
            return None;
        }
        (v.ecx as u64 * v.ebx as u64).checked_div(v.eax as u64)
    });
    let caps = Caps {
        tsc: basic.edx & 16 != 0,
        invariant: ext >= 0x80000007 && __cpuid(0x80000007).edx & 256 != 0,
        rdtscp: ext >= 0x80000001 && __cpuid(0x80000001).edx & (1 << 27) != 0,
        deadline: basic.ecx & (1 << 24) != 0,
        intel: [vendor.ebx, vendor.edx, vendor.ecx] == [0x756e6547, 0x49656e69, 0x6c65746e],
        hypervisor,
        kvm,
        hz,
        crystal,
        base_mhz: if vendor.eax >= 0x16 {
            __cpuid(0x16).eax & 65535
        } else {
            0
        },
    };
    serial_println!("[HR2] cpu={} signature={:x} {:?}", id, basic.eax, caps);
    caps
}

pub(super) fn pm_port() -> Option<u16> {
    let addr = acpi::get_state().fadt_phys;
    if addr == 0 {
        return None;
    }
    let table = unsafe { &*(addr as *const acpi::ACPIFADT) };
    let port = u16::try_from(table.pm_tmr_blk).ok()?;
    (table.pm_tmr_len == 4 && port != 0 && port <= 65532 && port % 4 == 0).then_some(port)
}
fn pm(port: u16) -> u32 {
    (unsafe { x86_64::instructions::port::Port::<u32>::new(port).read() }) & 0xffffff
}
fn sample(port: u16) -> Option<(u64, u64)> {
    let start = ordered();
    let first = pm(port);
    let left = ordered();
    for _ in 0..500_000 {
        let right = ordered();
        let ticks = (pm(port).wrapping_sub(first) & 0xffffff) as u64;
        if ticks >= 71600 {
            let end = ordered();
            let lower = right.checked_sub(left)?.checked_mul(3579545)? / (ticks + 1);
            let upper = end
                .checked_sub(start)?
                .checked_mul(3579545)?
                .div_ceil(ticks - 1);
            let rate = lower.checked_add(upper)? / 2;
            serial_println!(
                "[HR2] pm={} counts={} cycles={}..{} hz={}..{}",
                port,
                ticks,
                right - left,
                end - start,
                lower,
                upper
            );
            return Some((rate, math::ppm(upper, rate)?));
        }
    }
    None
}

#[repr(align(64))]
struct Slot {
    caps: Once<Caps>,
    request: AtomicU64,
    reply: AtomicU64,
    stamp: AtomicU64,
}
static SLOTS: [Slot; MAX_CPUS] = [const {
    Slot {
        caps: Once::new(),
        request: AtomicU64::new(0),
        reply: AtomicU64::new(0),
        stamp: AtomicU64::new(0),
    }
}; MAX_CPUS];
const DONE: u64 = u64::MAX;
pub(super) fn ap(id: usize) {
    let slot = &SLOTS[id];
    let caps = slot.caps.call_once(|| discover(id));
    let mut last = 0;
    for _ in 0..50_000_000 {
        let seq = slot.request.load(Acquire);
        if seq == DONE {
            #[cfg(feature = "time_hr_test")]
            probe::worker(id, caps.tsc);
            return;
        }
        if seq != last && caps.tsc {
            slot.stamp.store(ordered(), Relaxed);
            slot.reply.store(seq, Release);
            last = seq;
        }
        core::hint::spin_loop()
    }
}

fn synchronize(id: usize, hz: u64) -> Option<u64> {
    let slot = &SLOTS[id];
    let mut skew = Skew::default();
    for seq in 1..=64 {
        let before = ordered();
        slot.request.store(seq, Release);
        if !(0..1_000_000).any(|_| {
            core::hint::spin_loop();
            slot.reply.load(Acquire) == seq
        }) {
            return None;
        }
        let after = ordered();
        if !skew.observe(before, slot.stamp.load(Relaxed), after) {
            return None;
        }
    }
    #[cfg(feature = "time_hr_smp_test")]
    if option_env!("HR02A_REJECT") == Some("skew") {
        skew.observe(0, hz, 1);
    }
    let bound = skew.bound(hz);
    serial_println!(
        "[HR2] ap={} cycles={:?} bound_ns={:?}",
        id,
        skew.interval(),
        bound
    );
    bound
}

fn qualify(count: usize, bsp: Caps) -> Result<Epoch, &'static str> {
    if cfg!(feature = "time_hr_force_coarse") {
        return Err("forced");
    }
    if !math::capable(bsp.tsc, bsp.invariant) {
        return Err("capability");
    }
    if !bsp.intel || !bsp.kvm || !math::plausible(bsp.hz) {
        return Err("platform");
    }
    if !math::ppm(interrupts::tsc_hz(), bsp.hz).is_some_and(|p| p <= 5000) {
        return Err("pit");
    }
    let port = REFERENCE_PORT.get().copied().flatten().ok_or("no-pm")?;
    let mut samples = [(0, 0); 5];
    for value in &mut samples {
        *value = sample(port).ok_or("pm-sample")?
    }
    #[cfg(feature = "time_hr_smp_test")]
    if option_env!("HR02A_REJECT") == Some("frequency") {
        samples[0].0 = bsp.hz + bsp.hz / 100;
    }
    if !math::validate(bsp.hz, bsp.crystal, &samples) {
        return Err("frequency");
    }
    for id in 1..count {
        let caps = SLOTS[id].caps.get().ok_or("ap-timeout")?;
        if !caps.intel
            || !math::capable(caps.tsc, caps.invariant)
            || !caps.kvm
            || caps.hz != bsp.hz
            || caps.crystal != bsp.crystal
        {
            return Err("ap-capability");
        }
        synchronize(id, bsp.hz).ok_or("skew")?;
    }
    Ok(Epoch {
        cycles: interrupts::tsc_origin(),
        ns: 0,
        hz: bsp.hz,
    })
}

pub(super) fn init(count: usize) {
    let bsp = discover(0);
    for slot in &SLOTS[1..count] {
        for _ in 0..1_000_000 {
            if slot.caps.get().is_some() {
                break;
            }
            core::hint::spin_loop()
        }
    }
    REFERENCE_PORT.call_once(pm_port);
    let result = qualify(count, bsp).and_then(|epoch| {
        let base = epoch.at(ordered()).ok_or("origin")?;
        let raw = sample_pm().ok_or("no-pm")?;
        if !epoch
            .at(ordered())
            .and_then(|end| end.checked_sub(base))
            .is_some_and(|span| span <= 100_000)
        {
            return Err("anchor");
        }
        ANCHOR.call_once(|| math::Reference::new(raw, base));
        Ok(epoch)
    });
    EPOCH.call_once(|| result.ok());
    serial_println!(
        "[HR2] online={} result={:?} source={:?} now={}",
        count,
        result,
        source(),
        monotonic_now_ns()
    );
    #[cfg(feature = "time_hr_test")]
    probe::solo(bsp.tsc);
    for slot in &SLOTS[1..count] {
        slot.request.store(DONE, Release)
    }
    #[cfg(feature = "time_hr_test")]
    probe::worker(0, bsp.tsc);
}
