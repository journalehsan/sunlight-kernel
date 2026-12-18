# SUNLIGHT-TIME-HR-01 — Timekeeping and deadlines

Current release disposition: ordinary builds use periodic LAPIC. Automatic one-shot selection remains an opt-in qualification build, and TSC deadline remains diagnostic-only. See [HR-05D](sunlight-time-hr-05d.md) for the evidence and Limine override.

Audit and design, 2026-12-18. Source: db9f02fb00c9f5a8be29ecf311a8b506a6306848 plus existing working changes (including syscall.rs and MEDIA). Native baseline: retained MEDIA image, not a rebuild of this tree. Results: [machine-readable distributions](sunlight-time-hr-01-results.json). Local evidence: target/time-hr-01/. No production changes.

**Decision:** qualify a read-only boot clock first. Keep the legacy tick domain intact. Later multiplex the BSP scheduler boundary and earliest approved deadline on one local event device. Other cores can stay periodic initially. No evidence justifies raising the global rate. Even exact expiration cannot guarantee dispatch or Display completion. MEDIA-04B's isolated 4.03 ms decode P95 is input context, not a pacing bound; see sunlight-media-04b.md:64–80 for the synchronous presentation path.

## Live architecture (source findings)

Paths below use X = kernel/src/arch/x86_64, S = kernel/src/sched, K = kernel/src, U = X/syscall.rs, I = ipc/src/lib.rs. Line numbers refer to this working snapshot.

```mermaid
flowchart TD
 PIT[Channel 0 mode 2] --> T[BSP TSC frequency and origin]
 T --> A[Internal now_ns / quantum elapsed]
 T --> L[Calibrate local countdown once]
 L --> B[BSP periodic vector 32]
 L --> P[AP periodic vector 32]
 B --> G[BSP global tick max / callback fallback]
 A --> G
 G --> M[Public ns / ms / uptime]
 G --> R[Realtime base plus tick delta]
 RTC[CMOS UTC] --> R
 timed[timed UTC step] --> R
 G --> F[BSP expiry under scheduler lock]
 G --> V[timer_server absolute sequence]
 F --> Q[Ready FIFO / remote request]
 B --> D[Local accounting and dispatch]
 P --> D
 A --> D
 Q --> D
 R --> Z[Timezone / desktop / calendar]
```

| Owner and location | Active contract, synchronization and limits |
|---|---|
| X/pit.rs:3–27; X/interrupts.rs:184–233,389–484 | BSP programs 1,193,182 Hz channel 0 mode 2, reload 11,932 (~838 ns/count); latches downcounter, handles one wrap only. Poll ≥4,000 counts (~3.35 ms), spin cap 10 million; invalid counts, delta <1,000, checked multiply failure or <100 MHz reject. Integer Hz = Δcycles × input / Δcounts. Multiple wraps, VM pauses, I/O and asymmetric samples can bias a single window. PIC IRQ0 masked after setup; PIT is not the runtime tick. |
| X/interrupts.rs:486–497,925–934; X/measurement_clock.rs:46–109,219–267; I:6052 | BSP publishes Hz, Q32 floor multiplier and origin via separate atomics. Internal relaxed reads use bare RDTSC, saturating subtraction, u128 product >>32 narrowed to u64; tick fallback. Shared parameters, no per-AP offset correction, invariant gate or ongoing validation on ordinary path. Debug FastLane has feature/invariant gating, epochs, per-CPU origins and recalibration; subtract only within CPU/epoch. Neither path qualifies migrated timestamps. |
| X/lapic.rs:45–55,302–383; X/smp.rs:120,324–353 | BSP masks one-shot, loads u32 max, divide 16, spins for Hz/100 TSC cycles (no independent stall cap), multiplies elapsed counts by 100; Release/Acquire shared reload (62,500 fallback, not guaranteed 100 Hz). Each CPU arms periodic LVT bit 17 vector 0x20. Counter reloads, no independent AP calibration. X/ioapic.rs:58–117 routes input, not this timer. X/acpi.rs:72–78,179,307–398 exposes FADT PM fields, not a running PM clock; no active HPET comparator, pvclock or deadline MSR path found. |
| X/interrupts.rs:940,1154–1350; K/timekeeping.rs:10–138 | Early LAPIC EOI, CPU identity, accounting, thermal work, AP readiness guard. CPU 0 alone advances relaxed atomic u64 max(previous, floor(now_ns/10⁷)), catching up skipped callbacks, ignoring duplicates; without calibration increments to saturation. Drift warning compares related estimates, not independent accuracy. APs read global time. Stalled BSP can freeze exported time despite local scheduling. BSP telemetry, timer IPC, TTY and scheduler work share interrupt path. |
| K/timekeeping.rs:27–52; U:14852–14965; I:6028–6051 | Uptime seconds = ticks/100; ms = saturating(ticks×1000)/100; ns = saturating(ticks×10⁷). Public units differ, step 10 ms; scales saturate at different horizons. Atomic shared count avoids independent CPU epochs. No interpolation. |
| K/main.rs:1126,1824; X/interrupts.rs:1307–1337; services/timer_server/src/main.rs:14–40 | init-launched ring 3 receiver takes max of absolute u64 TICK sequence, GET_TICKS replies in ticks. Can lag or coalesce, no wrap recovery or sorted alarm queue. Not the owner of kernel sleep. |
| X/rtc.rs:45–176,194–246,300; X/rtc_codec.rs:89–218 | Boot CMOS index/data access, bounded update wait and stable snapshots, BCD/binary, AM/PM, optional century, Gregorian validation and Unix seconds. Sequence-protected UTC base + elapsed global ticks; whole seconds or tick fraction, checked timespec addition, invalid sentinel/None. CMOS is not read per call. A step rebases UTC only. |

### Scheduling and wait ownership

S/mod.rs:125–167,233–256,328–399,819–982,1320–1420,1437,1871: active RoundRobin, per-core locked FIFO/current state under global scheduler coordination, affinity-aware stealing, nice visit credit/debt and bounded bypass. RR budget is 1 + burst_score × 7 / maximum in ticks; do not substitute the alternative BORE nice quantum. S/quantum.rs:6,51–124 uses elapsed ns when calibrated, delivered callbacks otherwise, preserving remaining credit over interruption. Calling tick on every new event would inflate fallback charges, housekeeping and watchdog activity.

BSP tick updates scheduler time, runs IPC expiry then poll and native futex scans. S/mod.rs:2155–2194 keeps sorted **slot indices**, not deadlines; binary search and vector shifts, linear scans over active calls/receives, potentially quadratic batch removal. S/mod.rs:2308–2319,2518–2564,2720–2758 scans task fields separately for BlockedOnIo absolute ns and BlockedOnTimer wake ticks. Completion stores outcome, clears wait state, enqueues via existing wake paths (2265,2377–2475,2738); signal and unmap paths at 2800,2283. Readiness and registration must share producer synchronization. Doorbell snapshot/notify/close/cancel (S/doorbell_native.rs:31–155) is a separate wait protocol.

S/mod.rs:4475–4490,4565–4592; S/requests.rs:14–31: coalesced remote intent, notification mask and bounded fixed IPI with requeue on failure. Local reschedule is distinct. Idle enters enable-and-halt (S/accounting.rs:103–120). A ready task need not immediately displace a running one. Ideal periodic observation delay after a true deadline is 0–10 ms before interference; coarse start, phase and catch-up invalidate that as an elapsed-time bound. IRQ delivery → scheduler lock → expiry → ready → selection → switch → user return are distinct. X/interrupts.rs:1210–1255, S/mod.rs:4494, S/perf.rs:67–111 and K/scheduler_timer_trace.rs:54–102 offer gated samples; no matched IRQ duration, lock, dispatch or switch distributions from this image. Require paired operation IDs and qualified per-CPU clocks before subtracting them.

## Existing API contracts

* I:5165–5190,5238–5279,5318–5336,5443–5475,5517: relative u64 ms → checked coarse now + timeout → syscall 8 absolute ms → U:3075–3085 saturating (ms×100+999)/1000. Call overflow maps Timeout, checked receive InvalidArgument, Option receive collapses errors to None. One arm survives WouldBlock/yield retries; reply-and-receive first replies, then starts a new interval. Plain call/receive/notify have no finite budget by default. Try-receive is distinct. Zero at the current scheduler tick can expire before delivery; not a universal readiness probe. MAX is not IPC infinity. Clock publication and scheduler snapshot can briefly differ.
* K/ipc/mod.rs:1220–1244,1389–1441,1758–1818,2263–2375: pending arm excludes overlapping calls/outcomes. Check expiration against scheduler tick; bind call generation, receive generation and endpoint. Expiration removes pending/reply waiter under broker/shard protection and finalizes once; preserve cancellation, peer close, late replies, incarnation checks, endpoint ownership, capability return and deferred completion. Timeout does not undo service side effects. VFS control wake is also invoked here; see K/ipc/vfs_registration/transport_tests.rs:337,402 for no replay and wrapping-clock coverage in source, not tests run here.
* Relative 10 ms requested 9 ms into a tick may take ~1 ms; 10.1 ms encoded as 11 ms targets two ticks. Aligned ceiling through ms then ticks alone equals direct ceiling, but floors, resampled origins, nested service waits and retry budgets can shorten or extend it. A loop starting a new relative wait after each callback accumulates work and rounding. Saturating multiply before division can truncate extreme IPC horizons. Keep these legacy semantics; new operations carry one typed absolute deadline through replay, never reuse the pending ms arm.
* sunlight-libc/src/time.rs:20–40,152–215; sunlight-libc/src/sys.rs:105–117; U:3799–3887: signed timespec → checked ns, zero returns, reject invalid/overflow/MAX, recheck original target. Native futex 155 compares shared address-space word and absolute monotonic ns under lock; MAX indefinite, 1 mismatch, 2 timeout, op 2 consumes result after park. No native nanosleep EINTR/remainder. Native std overlay tools/native-std/overlay/thread/sunlightos.rs:52 uses Instant. I:6117, U:9111–9194,9869–9891 and sunlight-libc/src/multiplex.rs:134–370,418–490: native poll/epoll and C poll/select use remaining budgets; zero samples, negative poll indefinite, positive ceiling ticks, cancellation separate. C network bridge may need multiple observations.
* sunlight-ui/app.rs:168–175,535–560,767,1022–1039: local ticks and private endpoint parking are distinct from Display EVENT_POLL. A timeout after destructive dequeue can discard input. Keep reliable snapshot/commit calls; an empty native poll benchmark does not exercise Display.

### Helios x86-64

Dispatch: compat-linux/src/abi.rs:95–185 and compat-linux/src/lib.rs:404–474 → U:737–829,1451–1507. Source classification, not runtime Linux conformance.

| Operation | Status and gap versus expected Linux behavior |
|---|---|
| clock_gettime, clock_getres | U:9542–9578 supports UTC 0 and boot-relative monotonic 1 at 10 ms, other IDs EINVAL. No getres route found. RAW requires uncorrected rate, BOOTTIME suspend inclusion, process/thread CPU clocks charged execution. None established; do not alias them. Report actual source granularity independently of timer delivery. |
| gettimeofday | U:8534–8564 UTC seconds, zero usec and timezone; lacks fractional wall time. |
| nanosleep / clock_nanosleep | U:11197–11269 validates relative timespec, wide ceiling ticks, zero remainder on completion, shared poll parking. 0/1 relative only, absolute flag returns 95, bad flags 22. Need signal interruption, remainder/restart and true absolute clock-specific waits. |
| poll / ppoll / pselect6 | U:9216–9350,9408–9540: readiness and registration, saved absolute ns, remaining rounded ticks, optional mask handling with restrictions; pselect6 ≤1024. Negative poll or null timespec indefinite; zero immediate. Test signal-mask atomicity, timeout writeback, EINTR and spurious replay. No plain select (23) route identified; native C select is separate. |
| epoll_wait / pwait | U:9720,9821–9920 uses signed ms, immediate ready path, indefinite replay. Positive Linux waits park then return zero without native replay branch: test producer wake before timeout and mask behavior; do not infer events returned on that wake. |
| futex | U:4150–4248 basic wait/wake, non-null WAIT timeout ENOSYS; no qualified WAIT_BITSET absolute/realtime path. Keep native 155 distinct. |
| timerfd / POSIX timer_create, settime, gettime, getoverrun, delete | No active routes identified in translation table. Need independent FD readiness, accumulated expirations, close/disarm, realtime discontinuity rules and signal delivery/overrun ownership. |

Prioritize honest getres, fractional clocks, signal-safe poll and timed futex for Qt event loops; test actual Qt timer firing and socket wake, not just launch. Benchmarking requires named clock domains. Multimedia needs drift-free absolute sequences.

### Calendar safety

U:14860–14882 checks process name timed before UTC rebase; not evidence of a stronger identity check. services/timed/src/main.rs:74–100,344–396 already has NTP sampling/step and monotonic backoff. Keep synchronization policy there. services/timezone_service/src/main.rs:73–88,130–148 and sunlight-tz/src/offset.rs:341,400 apply local conversion to Unix seconds **once**. Preserve corrected 1970 arithmetic; no extra 2000 offset. Future wall steps/slew publish a separate sequence and offset/rate anchored to continuous monotonic time. Re-evaluate civil alarms on forward/backward steps, timezone changes and resume, deduplicate occurrences, specify missed-alarm policy. Never shift interval waits, CPU time, or IPC budgets.

## Hardware choices (engineering assessment, not measured device limits)

X/cpu_identity.rs:61 reads legacy APIC ID; X/cpu.rs:10 probes NX, X/smp.rs:120 uses Limine topology. No general production time feature selector found. Check leaf ranges before decoding 1.EDX[4] TSC, 1.ECX[24,31] deadline/hypervisor, 80000001.EDX[27] RDTSCP, 80000007.EDX[8] invariant, 15h crystal × EBX/EAX only with valid values, 16h base MHz as hint only, 1Fh/Bh topology and hypervisor vendor/max/features. Do not infer core frequency from TSC. KVM here explicitly exposes invtsc with migration restriction; TCG max basic leaf Dh invalidates its apparent 15h/16h data. No VM migration or bare-metal qualification.

| Source | Resolution, accuracy and cost | SMP, guest, power and fallback |
|---|---|---|
| Invariant TSC | ~0.4 ns/cycle at 2.496 GHz, cheap ordered instruction; scale error follows calibration. Invariance does not bound offsets. | First candidate only after every CPU passes skew/rate tests. VM scaling, suspend, hotplug or migration require revalidation; demote on discontinuity. |
| Variable TSC | Similar cheap reads, frequency/power changes invalidate fixed conversion even locally. | Reject as global source; bounded diagnostics only. |
| HPET | Discover period in fs and width, e.g. 10 MHz = 100 ns. Shared MMIO slower, potentially trapped; verify drift and counter progress. | Platform optional, extend 32-bit wraps before half range, coherent split reads, rebase after stop/resume. Reference or fallback if validated. |
| ACPI PM | ~3.58 MHz, 279 ns; shared port/MMIO with read latency, repeated samples and width check; 24/32 bits wrap ~4.69/1200 s. | Good short reference if FADT address usable. Virtual traps, ambiguous long gaps and sleep require rejection/rebase. |
| PIT | ~838 ns input, short modulo window, expensive I/O; oscillator and sampling errors. | Shared legacy channel, serialized boot reference only; reject uncertain wraps, recheck after resume. |
| BSP ticks | Cheap atomic in kernel, 10 ms; follows TSC scale or IRQ loss. | Common across migration, works on existing guests; conservative fallback, cannot establish suspended duration. |
| PV clock | Potential ns representation via versioned shared scale/offset; cost of retries. Host accuracy and contract matter. | Probe KVM stable clock or vendor-specific equivalent separately, check per-vCPU versions and migration generation. No operational reader found. Reject stale/unstable data, use qualified alternate or ticks. |

Conversion proposal: periodically rebase (cycle_base, ns_base, multiplier, shift, max_delta, generation). Reference floor Δ×10⁹/Hz in checked u128, convert to us/ms/ticks by floor; invert deadlines with ceiling and checked range, split long intervals. Q32 avoids division but loses <Δ/2³² ns per segment; retain fractional carry, never repeatedly sum rounded periods. Re-read after firing before expiring. Reject backward samples before subtraction; u64 ns spans ~585 years, cycles at 4 GHz ~146 years. Use compiler ordering and vendor-qualified LFENCE/RDTSC/LFENCE or RDTSCP plus trailing fence and initialized AUX; stronger ordering where stores must be visible. A fence does not prevent migration. Check CPU/generation across reads and retry or fall back.

## Native evidence

Seven guest exits verified via foreground PID and code 0. Five timing guests: QEMU pc/default BIOS KVM host with migratable=off,+invtsc at 1/2/4 CPUs, Q35 OVMF KVM2 and pc TCG max 2. Two additional lifecycle guests. No physical run. Disk snapshots, no NIC, desktop and normal services active. Idle means no added worker; spin means one native busy thread, not equal CPU saturation. Host not isolated; lifecycle guests overlapped portions of the campaign. No causal comparison of firmware.

Each mode: 100,000 syscall 86 reads compared to preceding value, APIC ID every 64 iterations; first 4,096 fenced cycle brackets include syscall, fences and preemption. Across 1,000,000 comparisons zero regressions, **10 ms minimum positive increment in all ten blocks**, one sampled ID transition inside read loops. 1,510 of 3,960 waits changed endpoint APIC ID. No observed coarse delta below nominal tick target. This is weak evidence for migrated reads, not a cross-core skew bound. KVM exposed TSC, RDTSCP, invariant and deadline; leaf 15h/16h zero, KVM 40000010h = 2,496,000 kHz. PIT estimates 2495.337–2496.054 MHz. TCG exposed TSC/RDTSCP but neither invariant nor deadline, PIT 2475.571 MHz.

**1 ms request, elapsed median / P95 in ms** (12 samples each; nearest-rank P95 and P99 both maximum). Read cost is median bracket cycles, not instructions or resolution.

| Guest | Read | libc sleep | Empty native poll | Checked IPC receive |
|---|---:|---:|---:|---:|
| kvm1 idle | 7306 | 10.13 / 10.28 | 10.07 / 10.17 | 9.87 / 10.29 |
| kvm1 spin | 9646 | 99.27 / 101.37 | 99.80 / 109.31 | 95.36 / 114.06 |
| kvm2 idle | 10575 | 10.02 / 10.34 | 10.03 / 10.27 | 10.11 / 10.35 |
| kvm2 spin | 11538 | 10.15 / 86.17 | 9.93 / 84.51 | 9.80 / 87.44 |
| kvm4 idle | 39993 | 9.48 / 12.09 | 9.89 / 10.81 | 10.05 / 10.73 |
| kvm4 spin | 31584 | 10.02 / 10.36 | 9.97 / 10.35 | 10.04 / 20.21 |
| ovmf2 idle | 11624 | 9.83 / 13.64 | 9.99 / 10.62 | 10.16 / 11.08 |
| ovmf2 spin | 17694 | 44.14 / 90.11 | 10.01 / 89.90 | 29.13 / 87.99 |
| tcg2 idle | 4516 | 10.17 / 81.42 | 10.24 / 82.24 | 10.18 / 80.96 |
| tcg2 spin | 4627 | 54.12 / 152.76 | 25.62 / 141.90 | 70.50 / 112.35 |

Each of 330 cells has 12 successful calls. Fixed sequence in µs: 100, 250, 500, 1000, 2000, 5000, 10000, 16667, 33333, 41667, 100000. Sleep encodes exact ns, poll 159 and empty private endpoint receive round up to 1,1,1,1,2,5,10,17,34,42,100 ms. Effective nominal ticks 1,1,1,1,1,1,1,2,4,5,10. Poll is the kernel event timeout proxy, not UI latency; receive requires DeadlineExpired. Back-to-back fixed order biases tick phase. JSON includes min/median/P95/P99/max, signed overshoot relative to request, early/late vs request and encoding, APIC changes, raw group receipts and calibration. 265 apparent early returns vs original request by scaled cycles; not 265 proven contract failures.

**Uncertainty:** LFENCE/RDTSC brackets around each operation, KVM advertised scale, TCG boot PIT estimate. No independently qualified per-wait clock. Host monotonic arrival deltas of serial mark/end pairs give a separate aggregate sanity check, not independent oscillators. KVM usable pairs near 2.496 GHz; TCG ~2.496–2.520 GHz implies ~0.8–1.8% disagreement with PIT. Missing partial-line host pairs omitted. Serial polling (~0.5 ms nominal), buffering, VM descheduling, unbounded skew and preemption prevent absolute error bars. Migrated samples included and flagged. No definitive sub-ms or tail guarantees.

**Stress and regressions:** 16 worker returns per guest (eight common targets, eight 10 ms offsets, relative conversion at entry). Maximum coarse lateness 30/20/60/30/80 ms respectively in table order by guest. Start/target timestamps are not registration receipts. Two KVM2 series of 120 × 16.667 ms: 2,410 ms relative vs 2,010 ms absolute native futex (ideal 2,000.04 ms); no early coarse completions. Zero receive expired. life2 missed wake (0 matched, timeout 2); sync2 bounded retry after start matched one waiter, result 0, later wake count zero. This tests removing a pending timeout by wake, not IPC cancel or proving arbitrary kill safety. Normal borrower returns and process exits observed. Forced exit while blocked, teardown races, verified HLT residency, forced migration and long physical soak unavailable. No inference about stale ownership from exit alone.

Local reproduction: target/time-hr-01 contains isolated Cargo manifest, src/main.rs, src/bin/{lifecycle,life_sync}.rs, run.py, life.py, sync.py, marks, raw serial, QEMU commands and hashes per directory. Initial relative linker path failed; build from repo with RUSTFLAGS="-C link-arg=-T$PWD/services/user-space.ld -C relocation-model=static -C target-cpu=x86-64-v2 -C no-redzone" cargo build --release --offline --manifest-path target/time-hr-01/Cargo.toml --bins. Use PYTHONPATH=tools python3 target/time-hr-01/run.py with fresh names ending in CPU count (tcg or ovmf prefix selects platform); original image target/media02b/reply.iso. analyze.py produces local summary; published JSON adds scope limits. tests.rs includes actual source modules with serial macro shim, rustc --edition 2021 --test, --test-threads=1: 28/28 PIT, RTC, timekeeping, quantum and request tests. synthetic.py checked 15 Q32 uptime vectors and 21 inverse ceilings using arbitrary precision, including u64 edge and narrowing hazards. Model, not centuries of execution. No full rebuilt boot gate or application regression suite claimed.

## Proposed event and deadline design

One local LVT timer per CPU: periodic, count one-shot and TSC deadline are mutually exclusive modes. A calibrated read clock does not provide an extra comparator. Device limits below are representational, not measured minimum reliable lead times.

| Strategy | Interval, programming and IRQ load | Placement, compatibility and failure |
|---|---|---|
| Existing periodic | Fixed nominal 10 ms, no normal rearm, ~100 IRQ/s/core busy or idle. | Current guests, no remote rearm, BSP bottleneck, retain as recovery; verify actual rate especially fixed fallback. |
| LAPIC one-shot | 1..2³²−1 divided counts (~16 ns..69 s at 62.5 MHz); MMIO writes, VM exits possible. Split long spans. | Existing masked calibration proves register access only. Validate per CPU, deep idle continuity and lost IRQs on physical and virtual machines. Owner reprograms after earlier remote insert. Restore periodic if unreliable. |
| TSC deadline | Absolute 64-bit cycle target, zero disarms; at 2.496 GHz ~0.4 ns unit, ~234 years full counter, limited by current epoch. LVT transition ordering plus MSR write; virtualization may trap. | Preferred when separately advertised, calibrated and delivery-tested. Use owner CPU transform; rearm on scale change/migration. KVM candidate, unavailable here on TCG. Revert to count or periodic. |
| HPET comparator | One period to width horizon in theory; obey hardware minimum, race/readback and wrap limits. Shared MMIO, IRQ routing, potential exits. | Could coexist with periodic LAPIC but scarce global channels, BSP serialization and routing/firmware constraints; no current driver. Validate routing and power behavior or disable. |
| Hybrid (recommended) | On BSP arm min(next scheduler boundary, queue minimum, maintenance); other cores retain periodic. Baseline ~100/s/core plus distinct intervening expiries and retries. High load can exceed periodic cost; no idle savings assumed. | Either qualified local one-shot backend. Owner stays fixed across task migration. Remote earlier inserts need reliable kick. No independent second LAPIC channel. Keep verified periodic restore. |

Measure minimum safe lead from program→delivery sweeps including host stalls. Under lock publish desired minimum and version; only owner writes hardware. After unlock send coalesced rearm IPI if earlier, with release/acquire, acknowledgement and bounded retry independent of scheduling intent. Recheck sequence and now after programming and before halt. If past, dispatch due work or program a safe minimum and recheck; never expire early. Later/cancelled root may leave harmless early IRQ. On lost kick use next scheduler boundary as backstop; independent AP/reference watchdog for lost BSP event, explicit UP limitation if no independent watchdog. Disable experimental mode where recovery cannot be established. Restore periodic under owner serialization, invalidate old event generation, drain due work and keep pending deadlines in same domain.

Separate event-only EOI, bounded expiry and reschedule requests from logical scheduler ticks. Anchor next tick to prior phase, advance over missed boundaries arithmetically, preserve elapsed charging and original callback fallback (disable hybrid without calibrated accounting). Run telemetry, tick publication, watchdogs and housekeeping only on proper boundaries. No tickless scheduler or new priority class.

| Queue | Insert / cancel / expire k | Operational cost |
|---|---|---|
| Existing active slots or task scans | O(n) vector shifts or O(1) fields; O(n) search, batch shifts | Good legacy fallback, poor next-min selection. |
| Ordered fixed vector | O(n) / O(n) / O(k) from minimum end | Simple small bounds, moving entries under IRQ lock. |
| Indexed min heap | O(log n) / O(log n) / O(k log n) | O(1) peek, preallocated dense slots and reverse handles. Per-CPU variants reduce contention but need migration, lock ordering and remote minima. |
| Ordered tree | O(log n) updates and each removal | Intrusive nodes or allocation, larger pointer footprint; range queries unnecessary. |
| Wheel / wheel plus heap | Often O(1) bucket updates, cascades/bursts proportional to populated buckets | Coarse rounding or second queue, wrap and cancellation complexity. Defer until measured scale warrants. |

Start with one **bounded indexed heap for new waits only** under existing scheduler serialization, BSP-owned event. Size at admission, one record per active wait plus reverse index, no IRQ allocation, deterministic tie sequence. Keep legacy scans and VFS control checks (K/ipc/vfs_registration/wakeup.rs:83–111). Compare active depth and lock tails before sharding. Reject exhaustion before parking. Use task incarnation, wait generation, kind and endpoint/address-space identity, never PID/slot alone. Serialize compare/register/park with producer. Pop only due records; atomically choose first completion among signal, timeout, close, exit and ready. Detach immediately on cancellation, exec, unmap, process/thread retirement or slot reuse. Preserve lock order scheduler → broker → endpoint where applicable. Cap removals and total work by time and count, defer expensive cleanup with retained identity, promptly continue due backlog without starving ticks. Enqueue once through existing CPU policy. No service callback inside IRQ.

```mermaid
flowchart LR
 H[Validated source] --> C[Versioned conversion and boot epoch]
 C --> R[Independent UTC anchor]
 C --> N[New reads]
 C --> E[Due comparison]
 W[Typed waits] --> Q[Indexed heap]
 Q --> E
 Q --> M[Owner minimum]
 T[Scheduler phase] --> M
 M --> D[One BSP comparator]
 D --> E
 D --> B[Boundary check only]
 E --> S[Existing completion and ready queues]
 B --> P[Existing tick accounting]
```

Boot conservatively: initialize current PIT, BSP accounting and periodic recovery first. Collect CPUID on every online CPU, validate reference width/progress, repeat windows across different lengths, reject outliers and inconsistent vendor ratios. Rendezvous via ordered BSP→AP→BSP pairs, bound offset by round-trip intervals, repeat under load and after hotplug. Publish only after convergence. A bounded skew alone still permits a backward read: use a global atomic max for initial kernel reads after rejecting implausible jumps, measure contention, never mask faults with a permanent clamp. Anchor replacement source at last published time and preserve rate continuity; if stuck, select independent reference or anchored coarse progression, report degraded mode. A fallback derived from a failing TSC is not independent: detect loss of BSP tick progress and require validated callback-count recovery before claiming failover. Periodically compare independent windows and monitor per-CPU drift. On resume/migration quiesce arms, invalidate mappings/generation, requalify before use, exclude suspended time from monotonic, track suspend separately for future BOOTTIME, refresh wall anchor and re-evaluate events.

### Additive native interface (sketch only)

```rust
struct MonoNs(u64);
enum Until { At(MonoNs), Forever }
fn monotonic_ns() -> Result<MonoNs, ClockError>;
fn monotonic_us() -> Result<u64, ClockError>;
fn sleep_until_ns(at: MonoNs) -> Result<(), WaitError>;
fn sleep_for_ns(duration: u64) -> Result<(), WaitError>;
fn event_wait_until(set: &mut EventSet, end: Until) -> Result<Ready, WaitError>;
fn ipc_receive_until(ep: EndpointId, end: Until) -> Result<IpcMsg, IpcError>;
```

Same boot-relative domain across eligible CPUs, unrelated to UTC, no persistence. Floor us; publish precision, uncertainty, source status and generation separately. Checked duration addition once; reject overflow, malformed tags, invalid pointers and reserved values before side effects. Explicit infinity only. Zero or elapsed sleep succeeds; for new readiness waits validate authority then perform one atomic readiness check before timeout. Distinct interrupted, cancelled, peer-closed and timeout results; restart only with original absolute value. New atomic IPC entry avoids pending-arm ambiguity; negotiate support and retain old interfaces. If precise waits unavailable, expose coarse mode explicitly or return unsupported; do not silently promise precision.

Optional time page only after syscall qualification: kernel writable alias, user read-only NX fixed-layout versioned mapping per address space, no writable aliases through fork, SHM, remap or protection changes; refresh exec and revoke on retirement. Publish odd/even sequence with ordered field access, generation, mode, bounded conversion and CPU metadata, no kernel pointers. Reader checks sequence and CPU before/after, bounded retries then syscall on inconsistency, unsupported instruction, stale epoch or suspend. A read-only page cannot implement global atomic max: disable direct extrapolation unless migration-safe ordering is independently proved. Never use user page results as authorization or kernel expiry evidence.

## Consumer readiness

T = 10 ms source step, W = whole UTC seconds. Sensitivity and effort are design estimates; benefits are hypotheses. Service paths below abbreviate services/<name>/src/main.rs.

| Consumer / anchor | Today | Sensitivity / effort | Potential value; compatibility and regression gate |
|---|---|---|---|
| Scheduler S/mod.rs:1320 | T plus internal TSC | high/high | Separate expiry; unchanged RR shares, watchdog, idle, affinity and IPI recovery |
| Kernel IPC K/ipc/mod.rs:2291 | T absolute | high/high | Tighter opt-in bounds; generation, cancel, authority, late-drop and close races |
| timer_server:23 | T sequence | low/low | Keep protocol; delayed/coalesced ticks and restart |
| Native SDK I:6047, libc time.rs:152 | T | high/medium | Better elapsed measurement; old binaries, overflow, TLS and futex replay |
| Native UI app.rs:556 | T and IPC | high/medium | Stable animation phase; key retention, focus, close and zero poll |
| sunlight-display:4488,9303 | T and queue load | high/high | Earlier maintenance; measure commit contention and lost input separately |
| sunlight-gpu-comp:76 | 1/250 ms receive on T | high/medium | Finer pending cadence; frame ordering, idle IRQ and throughput |
| sunlight-media/src/video_clock.rs:72 | PTS vs caller clock, native T | high/medium | Finer pacing; 24/30/60 fps, pause, drop, seek and loop generation |
| sunlight-audiod:34,639 | 8 ms receive on T plus device | high/high | Service margin; HDA/ES1371 underrun, capture loss and idle cost |
| melody-mina/src/main.rs:1491,1772 | T UI/player | medium/medium | Progress accuracy; playback, seek, close under load |
| sunlight-voice-recorder/src/main.rs:135,229 | W filename, UI polling | high/medium | Capture servicing; sample counts, WAV finalization and gaps |
| Helios U:9542 | T / W | high/high | ABI precision; Linux errno, signal, clock and restart differential tests |
| Qt via Helios U:9408,9720 | backend dependent T | high/high | Timer cadence; actual event-loop traces, sockets, repaint and shutdown |
| net_server:52,219 | 10 ms maintenance | medium/medium | Retransmit precision; smoltcp progression, deferred replies, DNS and idle |
| vfs_server:291,322 | T maintenance | medium/high | Better observability; leases, late completion, no mutation replay |
| sunlight-vortex-shell:2098,4741 | timezone W | low/low | Little direct gain; midnight, zone and UTC step |
| sunlight-calendar/src/main.rs:368,2108 | W and T metadata | low/medium | Separate civil vs boot values; reboot, leap day, local date |
| sunlight-reminders/src/main.rs:198,352 | W and T | medium/medium | Re-evaluation; skipped/repeated civil occurrence and reboot |
| sunlight-niced:93–121 | W checks, 1000 ms receive | medium/medium | Consider monotonic sampling separately; preserve nice policy across UTC steps |
| Benchmarks X/measurement_clock.rs:231 | same-CPU cycles or T | high/medium | Short intervals; reject mixed epochs, quantify overhead and drift |

## Proposed milestones and release gates

Each stage is separately switchable. Repeat KVM 1/2/4, TCG2 and Q35 OVMF2 with retained failures and image hashes. Physical claims require actual hardware. Regression gates apply before default enablement.

| Stage / dependency | Native acceptance and regressions | Fallback / exclusion |
|---|---|---|
| HR-02 / this audit | Shadow kernel clock and diagnostic native reads; gates below. Keep current scheduler, RTC and published ticks byte-compatible in ABI and identical in semantics. | Coarse status on any failed qualification; no event or public ABI change. |
| HR-03 / 02 | Add clock reads, status and SDK wrappers. Old/new native binaries, invalid pointers, limits, concurrent reads and migration; compare cost distributions. | Explicit coarse or unsupported; no time page requirement or sleep change. |
| HR-04 / 03 | Absolute wait state and queue on periodic backend. Native due/past/zero, 1/16/maximum sleepers, periodic phase, cancellation, kill, slot reuse, remote inserts and lost-wake races. Exactly one terminal result, no early expiry or leaked nodes. | Existing waits intact; label coarse delivery. No hardware change. |
| HR-05 / 04 | Isolated BSP one-shot and deadline backends. Sweep lead, overload, halt, forced lost IRQ, earlier remote arm and rollback. Require verified delivery or recovery, unchanged accounting and no extra scheduler charges; compare IRQ rate and latency to baseline. | Restore periodic, disable failing device. No policy or global Hz change. |
| HR-06 / 04, 05 for precise delivery | Opt-in IPC and UI; run legacy clients, ownership/cancel/late-reply tests and real input/animation with concurrent Display load. | Negotiate old ABI, preserve destructive event retrieval. No compositor redesign. |
| HR-07 / 03 for reads, 04–05 for waits | Linux differential probes for clock IDs, getres, absolute sleeps, poll family, signals, futex and actual Qt. Separate timerfd/overrun gates. | Keep explicit unsupported errors. No false clock aliases or blanket POSIX claim. |
| HR-08 / 06, 07 for Linux apps | Paired native media/desktop workloads: decoder, queue delay, ready→running, commit→visible, frame intervals, audio gaps, CPU/IRQ and power proxies. Require reproducible distributions and no lifecycle regression. | Revert consumers independently. No A/V sync or codec changes. |

### HR-02 acceptance contract (proposed thresholds)

1. Record every CPU's capabilities, source, scale, reference identity, epoch, rejected samples and uncertainty. At least ten independent windows ≥100 ms where reference width permits (otherwise accumulate validated shorter samples); repeat over ≥60 s and under load. Require ≤500 ppm disagreement including uncertainty or mark unqualified. No self-validation against TSC-derived ticks.
2. Demonstrate ≤1 µs minimum observable positive step on eligible machines and report read cost separately. At least one million ordered reads per CPU and 10,000 acknowledged handoffs per online pair under idle/load, zero backward public candidates, measured offset bound ≤1 µs including round-trip uncertainty or decline SMP fast path. Exercise forced migration, not just APIC changes.
3. Check exact wide arithmetic, fixed-point error bound, long uptime, epoch rollover, frequency change, stale generation, backward and forward injection, stuck counters and forced demotion. No backward transition or indefinite stall. Verify coarse-only boots including TCG and masked features. Gate resume and live migration independently.
4. Repeat boot, RTC epoch/step, timer service, quantum, nice fairness, IPC timeout/cancellation and native sleep baselines. Require unchanged legacy semantics, no added periodic interrupts or production deadline changes. Publish raw evidence, including failed boots. Physical qualification requires multiple CPUs and power states; absent evidence keeps that platform disabled.

First useful result: credible interval measurement and attribution before changing delivery. No claim of improved playback or dispatch follows from this audit.
