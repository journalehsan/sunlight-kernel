# SUNLIGHT-TIME-HR-02 — shadow monotonic clock

**PARTIAL** · 2026-12-18 · release, QEMU. See [results](sunlight-time-hr-02-results.json) and local target/time-hr-02/ for raw attempts. Native high resolution demonstrated; do not promote to HR-03 yet. The system clock exposed by existing calls still advances in 10 ms units. No event hardware, deadlines, accounting, UTC or user contracts migrated.

## Selection and epoch

Paths relative to kernel/src/arch/x86_64. interrupts.rs:420 retains the legacy single PIT mode 2 window (1,193,182 Hz, ≥4,000 counts, ~3.35 ms, modulo 11,932, one wrap); skip RDTSC if absent. Its start cycle now also defines shadow zero. Fail closed if this rough sanity check differs by >0.5% (~17 µs endpoint budget, not a precision claim). No guessed frequency or change to the LAPIC reload. No repeated PIT variance estimate: the independent rate check uses the wider ACPI counter instead.

smp.rs:165,375; shadow_clock/mod.rs:59,155,202,243. Each AP after online publication but before STI discovers its own signature, TSC, invariant, RDTSCP, local deadline, hypervisor and rates; BSP waits boundedly for reports. Only Intel KVM with matching invariant TSC and valid KVM 40000010h kHz is admitted in this first implementation. 15h crystal ratio, when usable, must agree within 500 ppm; 16h base MHz is a hint. Neither RDTSCP nor deadline is required. Other platforms including physical hardware stay coarse. Missing MP response leaves the initial coarse state. No HPET owner was available.

shadow_clock/mod.rs:97,109 uses the existing FADT legacy 4-byte PM I/O address and low 24 bits at 3,579,545 Hz (~279 ns, 4.69 s wrap). Five fresh ≥71,600-count windows, bounded polling. Bracket each endpoint with ordered cycles; divide inner cycles by counts+1 and outer by counts−1 with outward rounding. Reject if midpoint disagreement plus estimated half-width exceeds 500 ppm in any window. This budgets ~10 µs per 20 ms; trapped I/O can exceed it. See raw endpoints, individually logged, in JSON. Virtual PM, PIT and TSC may share host infrastructure; these are separate interfaces, not independent oscillators. No long pause or multi-wrap assurance.

shadow_clock/mod.rs:175; math.rs:44. Per AP, intersect 64 intervals [remote−after, remote−before] in cycles using release request/acquire observation and release reply/acquire observation. Assumes stable offset during sampling. Reject disjoint, timed out or >500 ns absolute bound, conservatively rounded; pairwise bound ≤1 µs at qualification. A rejection stops further skew testing. Static slots, bounded polling, no scheduler lock. spin::Once publishes one complete immutable epoch or rejection. APs leave on completion or bounded timeout. No hotplug, suspend or VM migration support.

## Read contract

shadow_clock/mod.rs:19,27,35,39 and math.rs:18,91. LFENCE/RDTSC/LFENCE on admitted Intel guests with compiler memory effects; orders earlier loads and later execution, not global visibility of prior stores. Not a store-draining benchmark barrier. Absolute floor((cycles−origin) × 10⁹ / Hz) + base ns, checked subtraction, u128 product, checked narrowing and addition. Floor ns/1000 for µs. Exact against split quotient/remainder at all tested frequencies and durations, 0 integer error, <1 ns truncation. Q32 has secular error; retain exact division until a proven equivalent is measured. Rate sanity range 100 MHz–10 GHz. source() reports nominal quantization, not precision.

One shared atomic floor orders successful returns across migration. A failed CAS resamples; a fresh reading ≤1 µs behind can return the previous value. Larger regression, pre-origin or overflow permanently selects max(coarse ns, floor), potentially pausing until ticks catch up. Reads overlapping demotion can still publish an in-flight value; the floor never decreases. No allocation, blocking, log, device writes or scheduler locks. Lock-free, not wait-free: the common cache line and retry loop have severe tails under contention. No forward-jump/stuck-counter watchdog, periodic drift requalification or correction counter. This is unsuitable for general rollout yet.

## Release observations

| Guest | Source | AP bound | Solo median bracket |
|---|---|---:|---:|
| pc KVM1 | TSC | single CPU | 214 cycles |
| pc KVM2 diagnostic | ticks, PM uncertainty | — | 302 cycles |
| pc KVM4 | TSC | 187–212 ns | 310 cycles |
| pc KVM8 | ticks, frequency gate | — | see JSON |
| Q35 OVMF KVM2 | TSC | 87 ns; repeat 156 ns | 141; repeat 223 cycles |
| pc KVM2 masked | ticks, invariant absent | — | see JSON |
| pc TCG max 2 | ticks, invariant absent | — | 254 cycles |
| pc KVM2 ordinary | TSC | 164 ns | no probe |

Boot outcomes are per attempt. Ordinary release reached Vortex. The selected rate was 2,496,000,000 Hz. KVM2 diagnostic PM bounds included e.g. 2,493,915,997–2,497,883,424 Hz: too wide despite a plausible center. Masking invtsc exercised explicit fallback; the separate time_hr_force_coarse switch was not run.

shadow_clock/probe.rs:7,52; syscall.rs:1232 only with time_hr_test. One million comparisons per block, 1,024 sampled fenced cycle brackets including instrumentation, lower median and nearest-rank tails. Ring uses release/acquire handoffs, 10,000 per CPU, not all pairs. Before BSP interrupts, fallback blocks are entirely equal; null step means no positive sample. Desktop wait endpoints separately demonstrate coarse progression. Minimum positive TSC step 34 ns; OVMF median 141 cycles (~56 ns) solo vs 485–486 (~195 ns) concurrent. KVM4 concurrent medians 784–26,095 cycles; worst P99 586,838 cycles. Includes host scheduling; no isolated atomic-only attribution. Treat SMP throughput as an open gate.

HR-01-derived foreground probe uses exact sleep ns, poll 159 and checked private receive ceiling ms (1,5,10,17,34), six repetitions each. OVMF first sleep medians 9.28, 9.46, 9.36, 19.30, 39.55 ms. Expected phases remain visible, including early elapsed returns; no improved delivery claimed. APIC IDs sample migration, not forced affinity. Login, wallpaper, terminal, timer_server creation, audiod launch, process exit and reap are service/lifecycle evidence, not audio output or Display latency verification.

Host monotonic serial arrival pairs use ~0.5 ms polling plus unbounded buffering, scheduling and logging errors. Only identifiable pairs are retained; first runner could split lines, repeat waits for newline. KVM4 60 s guest minus host −5.714 ms (~−95 ppm apparent); TCG coarse +1.505 s on ~58.565 s host. No oscillator drift claim. See JSON reference fields in ns by requested ms.

## Reproduction and limits

From repository root, D=target/time-hr-02. Local harnesses and logs remain there. Do not overwrite existing run directories.

```sh
rustc --edition=2021 --test tools/time_hr02.rs -o "$D/unit"
"$D/unit"
rustc --edition=2021 --test target/time-hr-01/tests.rs -o "$D/legacy"
"$D/legacy" --test-threads=1
cargo test --target x86_64-unknown-linux-gnu --target-dir "$D/host" --lib -p sunlight-compat-linux -p sunlight-ipc
cargo test --target x86_64-unknown-linux-gnu --target-dir "$D/host" --lib -p sunlight-media -p sunlight-tz
cargo test --target x86_64-unknown-linux-gnu --target-dir "$D/host" --lib -p sunlight-libc -- time::
RUSTFLAGS="-C link-arg=-T$PWD/services/user-space.ld -C relocation-model=static -C no-redzone" cargo build --manifest-path "$D/Cargo.toml" --release
cargo build --release -p sunlight-kernel --features time_hr_test
python3 "$D/pack.py" diag
cargo build --release -p sunlight-kernel
python3 "$D/pack.py" ordinary
PYTHONPATH=tools python3 "$D/run.py" kvm1 kvm2 kvm4 kvm8 ovmf2 masked2 tcg2 ordinary2 ovmf_repeat2
python3 "$D/analyze.py"
```

366 focused host passes: 6 new, 28 legacy (PIT, RTC codec, BSP, quantum, requests), 33 Helios compatibility, 190 IPC, 12 libc timing, 38 media, 59 timezone. Legacy parallel run 27/28: tests reset the same global counters (timekeeping.rs:147); serial rerun passed. Full libc interrupted with two secret_store tests stalled >60 s; unresolved. Initial relative probe linker script failed, absolute path worked. No full scheduler fairness, cancellation, RTC step, Helios guest timing, physical audio, forced migration or IRQ-rate census. Existing periodic setup and live progress verified; no all-pair load qualification, ten 100 ms reference windows or long-term per-CPU skew monitoring. These gaps and contention preclude HR-03 sign-off.
