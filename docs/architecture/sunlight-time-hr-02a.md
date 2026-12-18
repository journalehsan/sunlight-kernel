# SUNLIGHT-TIME-HR-02A — SMP shadow clock qualification

2026-12-18 · **PARTIAL**. HR-02 remains PARTIAL; HR-03 blocked. See [machine results](sunlight-time-hr-02a-results.json). The working tree already contained HR-01/02 and concurrent media work. Historical documents, boots and local evidence remain separate. No public time interface, event programming, scheduler policy, civil clock, Helios or consumer change.

## Contract and attribution

The contract for any future monotonic interface is nondecreasing completed observations: if A returns before a causally subsequent B begins, B ≥ A. This covers interrupt nesting where ordered, a pinned reader, a thread across any migration, and different readers synchronized by messages or memory. Equality is legal. Overlapping independent calls have no prescribed return order. Raw cycles and independently clamped local timestamps do not meet that contract merely because estimated skew is small.

Source paths below are relative to kernel/src/arch/x86_64/shadow_clock. In mod.rs, init publishes one complete optional Epoch via spin::Once after BSP qualification. AP slots are 64-byte aligned; capabilities, request, stamp and reply are outside ordinary reads. In monotonic_now_ns, Once::get performs one Acquire status load (spin once.rs), then ordinary immutable tag/epoch reads. Timeline::read in math.rs loads the global floor Acquire and, only with an epoch, the failure flag Acquire. LFENCE/RDTSC/LFENCE includes compiler memory effects; no store-draining fence. Epoch::at uses the unchanged checked epoch subtraction, exact u128 multiply/divide, checked narrowing/addition. Quantization <1 ns; nominal 1 ns at 2.496 GHz is distinct from measured read steps. No per-CPU metadata, scheduler, IPI, allocation, hardware programming, log or statistics on the ordinary path.

The old path attempted strong AcqRel/Acquire CAS even on equality. Losing readers reused the returned floor but repeated failure check, fenced sample, division and locked publication without limit. Negative skew ≤1000 ns returned the observed floor. Invalid conversion or larger regression sets a permanent Release failure flag; coarse uses the existing Relaxed tick load and saturating conversion. Old fetch_max could itself loop or write equal ticks. Diagnostic pc2 addresses: TIME ...b9a0 (16 bytes including failed), EPOCH payload ...b9b0, slots ...ba00. On 64-byte lines writable floor shares with failure state and part of immutable metadata. Layout is build-specific. No optional diagnostic accounting to strip: E is D. No clock correction writer beyond floor/demotion. No claim that changing alignment alone fixes contention.

Retained diagnostic ISO replay base4: solo median 140 cycles, concurrent P99 up to 214574, max 652054, minimum solo step 34 ns. base2 was also unfavorable (concurrent medians 38094/44423). In attrib_repeat4, 131072 fully bracketed four-reader calls made 262046 extra samples, up to 24 per call; 1265 samples over 10000 cycles had retries. A retry-free sample also reached 29466 cycles. A failed CAS directly establishes competing publication; this distinguishes algorithmic amplification from timing outliers in the empty/raw controls. Repeated locked writes also transfer ownership, but no hardware coherence counters were collected. Boot workers run before normal dispatch/STI on their own logical CPUs, so ordinary task migration and maskable guest timer preemption cannot explain these tails. Host scheduling, exits, caches, firmware and nonmaskable events remain mixed. Desktop tests include interrupts and dispatch. No per-outlier host attribution or hard wall-time bound.

**Change.** Strictly advancing candidates try one strong CAS. Success publishes the candidate; failure returns the value observed by that CAS. A nonadvancing value returns the initial floor after the same regression check. Coarse follows the same single-attempt publication rule. The only writes strictly increase the floor, so no ABA. A loser observes a publication newer than its initial floor; the returned value was present at an atomic observation during its call. By coherence, a later ordered read cannot observe an earlier floor. This also holds during demotion, including a preexisting in-flight TSC publisher. No waiting on a preempted reader. A loser may return less than its own private sample, including a newer coarse tick; no freshness bound under arbitrary suspension. No general-purpose accuracy or liveness guarantee for stuck, jumping, paused or externally retimed counters. The prior 1 µs check still applies to the initial floor; a losing call no longer resamples for a second check. There is no runtime drift monitor or automatic requalification. Out-of-contract behavior blocks promotion; no live source replacement.

## Experiment design

Local directory target/time-hr-02a contains baseline.py (retained ISO/probe), pipeline.py, pack.py, run.py, variants.py, host.py, analyze.py, probe sources, build logs, per-attempt serial.log, QEMU command, image/probe hashes and marks. Reproduction requires fresh output names. Use cargo build --release -p sunlight-kernel --features time_hr_smp_test; omit features for ordinary, add time_hr_force_coarse or set HR02A_REJECT=frequency or skew for negative controls. Build probes with the absolute services/user-space.ld flags from HR-02. The diagnostic subcommands are root-only native fixture operations (self affinity, count, validated PM port read). No general affinity or clock ABI. The ordinary branch still uses the periodic 100 Hz LAPIC.

smp_probe.rs: stages use a shared rendezvous outside measurement; each core exclusively holds its own aligned static scratch buffer. Empty, ordered raw, cached epoch conversion, metadata plus ordered read, old complete, old with local attempt tally, new complete. Dense stages bracket one in 32 calls. Initial attrib/pilot images predate the replacement: full there means original. Fixed work, simultaneous starts, no requirement for simultaneous finishes. 32768 brackets per reader per stage; cycles include mode dispatch and instrumentation. Values are distribution summaries, not retained individual samples. Rates use total calls divided by earliest start to latest finish; per-reader rates use local span. Includes loop checks, excludes sorting and serial output by that reader; early finishers can log during a peer's tail. KVM rate conversions on rejected guests are descriptive only. No frequency assumed on TCG. Stage order fixed; not randomized. Diagnostic dense historical path caps TSC attempts at 65536 with a sentinel on exhaustion; ordinary reads have no loop.

Handoffs: one all-core ring then involutive pairings partner=(stage−id) mod N, skipping self. Separate aligned channels for simultaneous independent pairs. Relaxed timestamp store before Release turn, matching Acquire before relaxed payload load and next clock call. First round discarded, 25000 comparisons per reported destination per stage. No sorting of independent samples. Payload is not fed to the clock. Per-reader elapsed cycles include waiting, clock and synchronization; elapsed/(25001 × ring width or pair size) estimates combined cost per transfer, not isolated primitive latency. Witness is the maximum delta. Static logical IDs from SMP entry; migration probe independently checks CPUID APIC IDs on contiguous QEMU layouts.

Foreground VIDEO.ELF executes legacy sleep, poll and deadline receive before forced placement. Natural migration counts are APIC endpoint changes only. The placement fixture follows existing self-mask and request_park_after_sysret, never modifies queue ownership. Each alternating transition checks source, requests placement, verifies destination, reads and checks APIC again. Failed placements stop that block. Samples retain counts and worst pair, not a complete trace. Early pilots use 32 yield attempts; stress adds bounded sleep opportunities, a second pass with a CPU1 reader issuing bursts of 256 calls and sleeping, and load markers. Desktop distributions include syscall overhead; distinct CPU labels measure the first read after placement, not migration time. Migration delta includes checking, scheduling and probe work.

## Reference and failure interpretation

Five PM windows remain ≥71600 counts each with the original 500 ppm rejection budget; PIT is one ≥4000-count sanity window at 1193182 Hz with 5000 ppm limit. JSON retains counts, bracketing cycles, rate bounds, midpoint population SD and conservative per-window budgets. Diagnostic work begins after qualification; AP discovery, I/O exits, scheduling and serial logs can still vary. No randomized initialization-order comparison. Longer windows might amortize endpoint cost but change startup time. No calibration change. No HPET driver or second independent physical oscillator. No bare metal, live VM migration, hotplug or suspend claim.

Soak: pinned BSP/AP threads exchange 128 release/acquire round trips per epoch; intersect [remote−after, remote−before] in cycles. Alternating five-second blocks request sleeping or bursts of clock reads between samples. A load flag is a requested condition, not a CPU utilization measurement. Stable evidence requires nonempty intervals compatible with a constant offset, and the entire interval inside ±500 ns per AP as at boot. Wider windows are inconclusive, not proof of movement. Offset estimates are midpoints with half-width uncertainty. Endpoint difference divided by elapsed seconds estimates relative rate only within endpoint uncertainty. Runtime skew sampling is diagnostic only.

PM reads are inside shadow brackets. Subtract the first bracket from each subsequent one, use inner/outer endpoints and accumulated modulo-2^24 differences at 3579545 Hz ±1 count (279.4 ns), requiring each gap below 4.69 s and no hidden multiwrap pause. PM error is shadow minus PM, conditional on nominal PM rate; no physical frequency tolerance assumed. Host monotonic arrival uses complete serial lines, nominal 0.5 ms polling, unbounded scheduling and transport latency. Historical OVMF −5.13 ms at 60 s is retained as arrival discrepancy. PIT, PM, host and virtual TSC are not independent physical standards.

The first soak faulted at 0x7ffe2294 on the first runtime reference operation, consistent with revisiting boot-only physical FADT data in a process address space. The cached image retains only the validated port at boot. The first desktop allocation probe exited 1 before any latency row; fixed storage replaces the large allocation in the follow-up. Neither failed attempt counts as completed qualification.

Host: 19/20 pre-fix parallel legacy runs failed. Four timekeeping unit cases reset and exercise the same global tick and warning atomics; reset during another case violates its setup. A cfg(test) mutex now spans each complete fixture. 20/20 concurrent suite runs passed, no production synchronization change. Distinct focused passes: 28 legacy including quantum/requests, 9 clock including nested publication, demotion and fractional boundary, 7 topology, 33 compatibility, 190 IPC, 38 media plus 5 VideoClock integration, 59 timezone, 12 libc time = 381. Historical full-libc secret_store stalls remain separate and unresolved.

## Matched results and decision

Dense4: simultaneous fixed-work stages, 1048576 calls per reader. Range of per-core medians, worst reader percentiles in cycles, aggregate million calls/s. Eight-reader row is fully bracketed dense8 original/full, not a dense comparison.

| Readers | Median old → new | P99 old → new | P99.9 old → new | M/s old → new |
|---|---|---|---|---|
| 1 | 345 → 346 | 364 → 478 | 485 → 813 | 12.354 → 11.651 |
| 2 | 421–737 → 828–871 | 1294 → 1101 | 176428 → 2036 | 6.790 → 8.997 |
| 4 | 509–3764 → 843–1133 | 75041 → 2316 | 156825 → 3559 | 2.171 → 10.581 |
| 8 bracketed | 2366–5105 → 1850–2220 | 35709 → 7751 | see JSON | 1.924 → 6.787 |

Four-reader new rates 3.234, 3.377, 3.353, 2.645 M/s by CPU (overlapping spans differ). Up to 861 retries on sampled historical calls. Maximum still 4184729 cycles new vs 5574351 old; only algorithmic work is bounded. Dense4 CPU0 medians empty/raw/convert/metadata 195/349/398/402. No uniform solo or median win. Dense8 lost four participants to barrier timeout; discard incomplete dense comparison. Repeat8 completed all pairs but could not establish initial migration placement. No qualification based on runner exit alone.

Completed post-change runner receipts only: TSC 2900000 handoffs (95–2272043 ns), 80178 verified moves with two failed transitions and one failed initial placement, no backward observations. stress2 and stress_repeat4 separately completed 20000 and 20016 including load and all ordered pairs. Worst verified interval 70.908 ms. Ticks 5000000 handoffs (all equal before STI), 130108 moves. TSC and ticks respectively completed 900/900 and 1530/1530 legacy waits, 513 and 917 natural CPU changes, all positive legacy progress. Ordinary release reached Vortex. Cross-CPU thread activity and timed waits demonstrate progress; no independent remote wake dispatch trace, exact IRQ census or guaranteed startup latency. Host load and parallel guest boots confound boot timing.

OVMF2 TSC: 301 windows over 300 s. At 0/1/10/60/300 s intervals in cycles were [−242,468], [−377,809], [−515,509], [−552,594], [−192,344]. Midpoint +45.27 → +30.45 ns, change −14.82 ±249.6 ns; rate difference unresolved. Common intersection [−150,276] cycles. Half-widths 86.1–507.8 ns. All 150 load windows within 500 ns, one idle window at 173 s reached 548.1 ns absolute. Thus a constant offset fits but the strict sustained bound was not demonstrated throughout. Separate coarse soak retained. PM discrepancies at 100 ms, 1, 10, 60, 300 s respectively [−44.5,+23.8] µs, [−102.3,+2.0] µs, [−511,−197] µs, [−2.740,−2.648] ms and [−13.001,−12.931] ms (~−43 ppm). Host arrival discrepancy at 60 s ~−4.76 ms; unbounded transport uncertainty. Conditional PM comparison cannot establish absolute physical accuracy.

Calibration: pilot2 maximum budget 708 ppm vs pc2 373; pc8 519 vs repeat8 409. Wide trapped I/O brackets can reject without a bad midpoint. Both injected frequency boots also had natural outliers; deterministic tests isolate disagreement. skew2 rejected earlier at frequency; skew_ovmf2 reached disjoint interval rejection. No weakened admission. Q35 four-core trials remained coarse. The sustained bound miss, residual scheduling tails, incomplete eight-reader dense/placement evidence and lack of failure detection for forward/stuck TSC keep HR-03 blocked.

## Attempts

Runner PASS means requested lifecycle completed. Zero means no corresponding rows, not universal success. Replay and attribution precede the new tests. Peak ppm is from raw PM windows before injection. Failure column includes initial pin failures separately from transition failures.

| Attempt | Source/rejection | Desktop / runner | Peak ppm | New handoffs | Verified / failed moves | Exception |
|---|---|---|---:|---:|---:|---|
| attrib2 | tsc  | yes / PASS | 367 | 0 | 0 / 0 | — |
| attrib4 | ticks frequency | yes / PASS | 674 | 0 | 0 / 0 | — |
| attrib_repeat4 | tsc  | yes / PASS | 333 | 0 | 0 / 0 | — |
| base2 | tsc  | yes / PASS | 294 | 0 | 0 / 0 | — |
| base4 | tsc  | yes / PASS | 203 | 0 | 0 / 0 | — |
| dense2 | ticks frequency | yes / PASS | 957 | 100000 | 10000 / 0 | — |
| dense4 | tsc  | yes / PASS | 323 | 400000 | 11 / 1 | — |
| dense8 | tsc  | yes / PASS | 449 | 0 | 151 / 1 | [HA] timeout |
| dense_ovmf2 | ticks frequency | yes / PASS | 560 | 100000 | 10000 / 0 | — |
| dense_ovmf4 | ticks frequency | yes / PASS | 24449 | 400000 | 0 / 0 | HA pinfail 0 1 |
| desk4 | ticks frequency | yes / PASS | 578 | 400000 | 20016 / 0 | — |
| desk_ovmf2 | tsc  | yes / PASS | 374 | 100000 | 20000 / 0 | — |
| desk_ovmf4 | ticks frequency | yes / FAIL | 1613 | 400000 | 0 / 0 | HR FAIL |
| forced2 | ticks forced | yes / PASS | — | 100000 | 10000 / 0 | — |
| frequency2 | ticks frequency | yes / PASS | 708 | 100000 | 10000 / 0 | — |
| frequency_ovmf2 | ticks frequency | yes / PASS | 520 | 100000 | 10000 / 0 | — |
| masked2 | ticks capability | yes / PASS | — | 100000 | 0 / 0 | — |
| ordinary2 | tsc  | yes / PASS | 280 | 0 | 0 / 0 | — |
| ovmf2 | tsc  | yes / PASS | 335 | 100000 | 10000 / 0 | — |
| ovmf4 | ticks frequency | yes / PASS | 20002 | 400000 | 3 / 1 | — |
| pc1 | tsc  | yes / PASS | 279 | 0 | 0 / 0 | — |
| pc2 | tsc  | yes / PASS | 373 | 100000 | 10000 / 0 | — |
| pc4 | ticks frequency | yes / PASS | 1002 | 400000 | 57 / 1 | — |
| pc8 | ticks frequency | yes / PASS | 519 | 1600000 | 0 / 0 | HA pinfail 0 6 |
| pilot2 | ticks frequency | yes / PASS | 708 | 0 | 10000 / 0 | — |
| pilot4 | tsc  | yes / PASS | 219 | 0 | 1 / 1 | — |
| repeat8 | tsc  | yes / PASS | 409 | 1600000 | 0 / 0 | HA pinfail 0 7 |
| skew2 | ticks frequency | yes / PASS | 684 | 100000 | 10000 / 0 | — |
| skew_ovmf2 | ticks skew | yes / PASS | 410 | 100000 | 10000 / 0 | — |
| soak2 | tsc  | yes / FAIL | 371 | 100000 | 0 / 0 | [FAULT] Page Fault at 0x7ffe2294: code=PageFaultErrorCode(0x0) |
| soak_b2 | ticks frequency | yes / PASS | 1449 | 100000 | 0 / 0 | — |
| soak_ovmf2 | tsc  | yes / PASS | 396 | 100000 | 0 / 0 | — |
| stress2 | tsc  | yes / PASS | 263 | 100000 | 20000 / 0 | — |
| stress4 | ticks frequency | yes / PASS | 594 | 400000 | 20016 / 0 | — |
| stress_ovmf4 | ticks frequency | yes / PASS | 724 | 400000 | 20016 / 0 | — |
| stress_repeat4 | tsc  | yes / PASS | 490 | 400000 | 20016 / 0 | — |
| tcg2 | ticks capability | yes / PASS | — | 100000 | 0 / 0 | — |
