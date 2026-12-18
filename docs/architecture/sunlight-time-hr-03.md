# SUNLIGHT-TIME-HR-03 — native monotonic reads

2026-12-18. **PASS** for HR-02C qualified virtual guests and separately for coarse access. HR-04 ready for design. [Results and all attempts](sunlight-time-hr-03-results.json); D = target/time-hr-03. Release 0.3.10566-alpha.3, db9f02fb0 plus working tree. Use recorded ELF/ISO/application SHA-256, not HEAD alone.

## Native ABI v1

SunlightSyscall::MonotonicClock = 194 (after BlockPeer 193). Native RAX number, RDI selector, other arguments ignored. RAX response:

* 0: elapsed ns in 0..=2^63−1, saturated (~292 years). Top bit reserved for errors. The kernel tag never escapes.
* 1: info v1, bits 0–31 nonzero nominal resolution ns, 32–39 mode (0 boot coarse, 1 high resolution, 2 degraded), 40–47 version 1, 48–63 zero. Success means available. Generation 0 for modes 0/1, 1 for 2. One immutable epoch plus one acquire observation of retirement determines the entire word. No user structure, padding or pointers. Unknown selectors, including future versions, return u64::MAX. Native probes passed invalid unused addresses and rejected selector 2.
* Denial or old kernel unknown operation: u64::MAX. SDK rejects negative timestamps and invalid snapshots as ClockUnavailable. No automatic substitution. The existing restricted manager and tagged Helios allowlists stay closed. Like 86 this requires no new service token; the service capability name MonotonicTime is not a gate on 86. Existing Linux clock routing stays separate.

Use sunlight_ipc::monotonic or sunlight_libc::time. The four reads are also at the IPC root. ClockInfo is a Rust value, not wire layout. Query monotonic_resolution_ns() or monotonic_clock_info() for planning only; either can become stale immediately. monotonic_now_us() truncates locally.

```rust
use sunlight_ipc::monotonic::*;
use core::time::Duration;
fn measure(work: impl FnOnce()) -> Result<Option<Duration>, ClockUnavailable> {
    let start = monotonic_now_ns()?;
    work();
    Ok(monotonic_now_ns()?.checked_sub(start).map(Duration::from_nanos))
}
```

Duration::from_micros/from_millis and checked_duration_ns handle upscaling; as_micros/as_millis truncate into u128, use try_into for narrowing. No floating point. Compare only within one boot and API. Qualified TSC and calibrated legacy ticks share the boot calibration origin (interrupts::tsc_origin), not an interchangeable scale: independent frequency calibration, rounding, tick delivery and later PM substitution can separate them. Boot fallback samples legacy ns. Historical 100 Hz BSP ticks, syscall 86 ms, 88 CLOCK_MONOTONIC, accounting, sleep and timeout semantics remain coarse. UTC and timezone conversion are independent. Media PTS are stream-relative; VideoClock retains its legacy anchor.

Ordered reads (including synchronized handoffs and CPU moves) never decrease. Ties and overlapping completions in either order are legal. The existing tagged floor, exact wide conversion, 500 ns BSP/AP admission, bounded CAS and 20 ms PM horizon apply unchanged. Stale publishers lose even on equal-time retirement. A stalled/jumping primary retires permanently; cached PM may plateau until catch-up. Both fallback modes advertise 10 ms nominal service, not a maximum latency. Progress requires functioning ticks or truthful PM and recurring BSP sampling less than one 24-bit wrap (~4.687 s) apart. Simultaneous failure gives ordering only. Hidden wraps, suspend/resume, live VM migration, physical accuracy and arbitrary reference corruption remain unqualified.

## Release measurements

All boots reached desktop. PC BIOS KVM unless noted. Three initial 1/2/4 CPU pilots failed allocating 8 MB in the 256 KiB diagnostic heap. Retained separately; switched only the probe to libc's 16 MiB feature. Fourteen successful guests including playback and lifecycle. Ordinary2 rejected frequency and ran on ticks; stable2 admitted TSC without diagnostic features. No qualification threshold changes.

| Run | Source / transition | Readers | Aggregate reads/s | Slowest/fastest | Minimum positive ns |
|---|---|---:|---:|---:|---:|
| test1 | TSC → PM freeze |1|194531|1|4082|
| test2 | TSC → PM freeze |2|239575|.860|3823|
| testjump4 | TSC → PM +1 h |4|156917|.948|4385|
| testjump8 | TSC → PM +1 h |8|201874|.432|3656|
| testjump_ovmf2 Q35 | TSC → PM +1 h |2|303862|.958|2989|
| forced2 | forced ticks |2|209388|.955|10000000|
| masked2 | no invariant TSC |2|339558|.998|10000000|
| tcg2 | TCG ticks |2|296628|.262|10000000|

jump8 and jump_ovmf2 also passed. Eight TSC runs × 1,000,000 adjacent comparisons, all positive. Ordinary stable2: 1,000,001 reads, min/median/max 2963/6280/15543974 ns; 17202 cycles/read including recording. At 2496 MHz the counter step is ~0.401 ns; conversion advertises 1 ns, not accuracy. Four coarse runs × 20000 comparisons, 57 positive, remainder ties. No backwards observations. TCG throughput uses approximate PIT scale. Cross-CPU spans on rejected guests are indicative only.

Each pinned worker recorded 32768 dense reads with local ordering/tie counters then 4096 separate fenced latency samples. Aggregate uses first start to last finish; JSON gives all CPU endpoints, rates and tails. All completed. Host jobs and guests overlapped; scheduling gaps and long tails prevent isolated scaling claims. Recovery uses a separate concurrent monitor with ordered atomic handoff, foreground placement checks and repeated metadata and PM bounds. Seven transitions, 960 verified moves, 113622 monitor observations. First observed retirement including placement: freeze 29–37 ms, jump 6–20 ms. All advanced on PM. No detected regression, mixed resolution/generation or future escape against subsequently sampled PM. Exact stale CAS races covered by HR-02C deterministic tests; sampling cannot observe every interleaving. Only the existing privileged diagnostic build injects faults.

## Cost and dispatch

Ordinary stable2 SDK: min/median/P95/P99/P99.9/max 10284/19205/29290/30895/59008/2101507 cycles (median 7.69 µs); 127461 dense reads/s. Separate 8192 fenced samples and 32768 dense calls. Same-boot diagnostic test1 medians: empty 113, raw 225, getpid 16343, legacy 16406, direct 194 17596, SDK 16644 cycles. Internal HR-02C boot brackets: empty 71, raw 130, conversion 152, guarded publication 195 cycles (~78 ns). Internal and desktop conditions differ. SDK sign checking and result conversion are included; changing load swamps direct versus wrapper differences.

syscall_dispatch validates stack/return PC, takes scheduler access for identity, personality and manager admission, again for forced exit (getpid folds this into identity), and again for exiting state and pending signals. Reclaim checks, abandoned VFS cleanup and notification flushing also remain. Native callers avoid Linux translation. The new arm adds no scheduling locks, allocation, IPC, recalibration, timer programming or logging. Scalar controls implicate common syscall work; entry/exit, dispatch and individual lock waits were not separately timed. Profile these in a focused follow-up before changing dispatch.

The cost gap warrants a separate shared-page feasibility experiment for native and potentially Helios. A read-only NX mapping cannot advance the global floor. Require an ordering proof before extrapolation, validated hardware access, ordered sequence and generation reads around sampling, freshness and migration checks, bounded retry then syscall, no writable aliases, fork/exec/unmap retirement and safe PM transition. Never use an old mapping as expiry authority.

## Wait baseline and integration

Ordinary stable2, five samples per cell. Median elapsed ms. Sleep encodes the exact microsecond request in a timespec then uses a coarse-clock absolute futex deadline. Poll and private receive ceil to integer ms; receive arms an absolute legacy ms deadline. JSON includes all samples, legacy deltas and signed min/median/max overshoot relative to request. Tick phase can give negative overshoot.

| Requested ms | Poll/receive encoded ms | Sleep | Poll | Receive |
|---:|---:|---:|---:|---:|
|1|1|9.550|9.816|9.761|
|2|2|9.680|9.565|9.749|
|5|5|9.695|9.708|9.858|
|10|10|9.806|10.025|9.675|
|16.667|17|19.689|19.546|19.730|
|33.333|34|39.747|39.677|39.841|
|41.667|42|49.752|49.644|49.627|
|100|100|99.710|99.701|99.809|

1440 completed waits. stable2 CPU loop 5703 ns, 64-byte file read 987996 ns, VFS nameserver lookup 251092 ns. play2: existing native_timed 120 frames, legacy 5 s vs 5.001741943 s observed, EOF and cleanup. life2: child sent timestamp through pipe, parent read 256 times, killed child during reader workload, waited for 137 and continued reading. No claim of interruption at a particular instruction.

## Verification and replay

408 host passes: 28 HR-01, 11 HR-02/A/B, 12 recovery, 2 detector, 7 topology, 33 compatibility, 193 IPC including three ABI tests, 38 media, 59 timezone, 5 VideoClock, 12 libc time, 4 signal and 4 extracted syscall tests. Source harness D/syscall.rs covers capability and poll helpers; signal.rs requires --extern alloc. Embedded applications built with release kernel and ordinary desktop reached terminal. All recorded LAPIC arms ~100 Hz. No live RTC step or new full-libc claim; historical secret_store stalls and earlier qualification failures remain recorded.

Build sunlight-kernel --release with no features, time_hr_smp_test, or time_hr_smp_test,time_hr_force_coarse. Use HR-02C pack.py with D as root. Build tools/time_hr03/Cargo.toml --release --target-dir target/time-hr-03/app with HR-02 absolute user-space linker flags. Copy clock as clock or build with HR_JUMP=1 as jump; life with and without HR_CHILD=1 as child and life. Use PYTHONPATH=tools python3 target/time-hr-03/run.py diag FRESH_NAME2 (last digit CPU count, jump/ovmf/masked/life substrings, tcg prefix). Playback uses HR03_INSPECT=1 and test_media04a.py. Use fresh directories and retain hashes. tools/time_hr03/analyze.py validates receipts and produces D/parsed.json; published JSON adds the scope and verdict.
