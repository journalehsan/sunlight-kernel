# SUNLIGHT-TIME-HR-05D — Production LAPIC one-shot qualification

Follow-up: [HR-05E](sunlight-time-hr-05e.md) retained periodic LAPIC in
ordinary release. The automatic LAPIC one-shot candidate still requires
`time_hr_auto_qualification`; HR-05 production activation is open and
HR-06 remains gated. The HR-05D observations below remain historical.

December 18, 2026. **Qualification incomplete.** The automatic candidate is available in release builds with `time_hr_auto_qualification`. Ordinary release builds still use periodic LAPIC on every CPU. HR-05A and HR-05B retain isolated qualification; HR-05C retains diagnostic SMP recovery and its unresolved unexpected demotion. Production HR-05 remains open. **HR-06 is not ready.** See the [results ledger](sunlight-time-hr-05d-results.json) and raw evidence under `target/time-hr-05d/`.

## Policy and boot

Boot establishes the historical PIT-to-TSC calibration and divided LAPIC periodic timer on vector 0x20. APs install their existing periodic timers. Shadow-clock admission already requires Intel KVM, invariant TSC, agreement with PIT and five ACPI PM samples, and SMP qualification including the existing skew bound. The first BSP periodic maintenance handler after SMP and scheduler setup consumes the candidate's one activation attempt. Its execution proves that the BSP handler is live. It holds the scheduler lock with local IF clear, which protects the current heap minimum and BSP hardware target.

The candidate requires an enabled BSP xAPIC in MMIO mode, the expected live periodic vector/divider/reload, a qualified TSC and an accessible PM reference. It accepts a divided calibrated rate of 61.875–63.125 MHz (the measured 62.5 MHz virtual profile ±1%) and 1, 2 or 4 logical CPUs. This is the **candidate** envelope, with no ordinary-release one-shot eligibility yet. Eight CPUs are out of this envelope even if the source qualifies. TCG, x2APIC, physical hardware and VMware are not admitted. Masking TSC-deadline capability alone does not affect the policy.

The BSP chooses the earlier of the next logical 10 ms boundary and the heap minimum. It converts the relative interval with ceiling rounding, a 50 µs floor and a checked nonzero 32-bit count. The initial write switches LVT to countdown and requires readback of LVT, divider and reload. A vector received with the initial countdown still running does not confirm selection; the first expired countdown does. HR-05A's bounded F3 path tells the BSP to recalculate from the live heap. An earlier cancellation can leave a harmless earlier arm. The live expiry check, 32-expiration budget, 512 deadlines and native syscalls 194/195 stay unchanged.

Set `cmdline: clockevent=periodic` in the Limine boot entry to force periodic. `clockevent=auto` (or omission) attempts selection in the qualification build; both stay periodic in ordinary release. Empty, unsupported and repeated settings fail closed. This policy is separate from the original isolated diagnostic images. A combined candidate and TSC-deadline diagnostic feature build will admit neither automatic selection nor its TSC-deadline requests. The original diagnostic builds remain available. Ordinary releases contain no F5 supervisor, HR-05D accounting probes or enabled one-shot owner.

## Demotion and logical time

An invalid first target/count leaves periodic in place. Failed readback, source retirement, invalid conversion, explicit diagnostic stop, loss of the PM reference, and the existing HR-05A stalled legacy boundary check restore periodic with a bounded reason receipt. The BSP invalidates pending F3 rearm state and stops before any new request can program another count. There is no re-promotion. Pending waits retain their original epoch and identities through the transition. The queue is neither drained nor rebased.

Early interrupts do only idle accounting, bounded absolute expiry, programming and existing reschedule handling. Logical boundaries still run shadow validation, scheduler quantum accounting, legacy timeout checks and BSP maintenance. The AP path and nice policy are unchanged. PM can supply elapsed evidence but cannot deliver an independent interrupt. No recovery is claimed from complete BSP timer loss, a non-executing BSP, corrupt PM, hidden wraps, suspend/resume, live migration or common host failure.

## Qualification evidence

- The matched KVM2 timing probes completed 1,300 index-checked samples per mode, with no early or duplicate result. Both used a qualified TSC. Periodic was selected through the compatibility override on the same kernel ELF. The candidate improved all six sub-10 ms idle medians, with variable contention tails. The isolated HR-05A reference remains historical: at 1 ms, 13.1 µs median detection, 108 µs return, and 0.92 µs programming. A fresh HR-05A release boot that rejected source admission receives periodic credit only.
- On `recovery-solo2`, a software freeze with eight waits pending retired TSC to PM and restored periodic readback. Across the control and injected batches: 16 registrations, 16 expirations, zero outstanding or live tokens. Explicit restoration was also verified separately with TSC still selected. The BSP continued normal waits afterward.
- Admitted KVM2 and KVM4 lifecycle probes exercised cancellation, reaping and slot reuse, including injected source retirement. For example, `lifecycle-solo2` settled 46 registrations as 24 expirations and 22 cancellations, with zero outstanding or live tokens. A source rejection in a lifecycle boot receives periodic credit only.
- The candidate ran 150 BSP interrupts in 1.496 s with no active absolute deadlines: 150 logical ticks, 150 programmed counts, zero F3 rearm IPIs. The periodic control ran 150 interrupts over 1.495 s with no programming. At 500 µs, 1 ms and 60 FPS cadence, the candidate ran 1,446, 889 and 160 BSP interrupts over approximately one second per phase, with 100, 100 and 101 maintenance callbacks. Handler brackets represent roughly 3.64%, 2.35% and 0.97% of one CPU for these phases and include instrument and guest-stall effects. Absolute 24/30/60 FPS cadence ran, but separate interrupt cost for 24/30 FPS and redundant write attribution were not established.
- Native probes cover already-expired, relative and absolute waits, legacy sleep and private IPC timed receive on the regular desktop. Logical ticks expose uptime progression. Host regressions cover UTC/timezone, clock recovery, quantum, queue ownership, IPC, process lifecycle, native clock ABI/SDK, libc time, Media VideoClock and audio timing. Desktop clock display, live UTC steps, network timing and native audio worker behavior are not established by boot receipts or host tests.
- Some original attempts classified shutdown incorrectly: the VFS-aware production path logs settlement and the ACPI S5 write in place of the legacy syscall receipt. Original statuses remain in the ledger alongside separate raw ACPI and VFS receipts. Host process termination alone does not receive shutdown credit.

Idle userspace overshoot in µs; longer waits have ten samples:

| Requested | Periodic median | Candidate median | Candidate P99 |
| ---: | ---: | ---: | ---: |
| 100 µs | 9,757 | 268 | 845 |
| 250 µs | 9,599 | 160 | 479 |
| 500 µs | 9,356 | 229 | 11,817 |
| 1 ms | 8,864 | 148 | 785 |
| 2 ms | 7,828 | 170 | 737 |
| 5 ms | 4,924 | 205 | 803 |
| 10 ms | 9,925 | 220 | 11,526 |
| 16.667 ms | 3,288 | 201 | 742 |
| 33.333 ms | 6,560 | 239 | 506 |
| 41.667 ms | 8,292 | 214 | 340 |
| 100 ms | 10,050 | 174 | 352 |

The ledger records median, P95, P99 and maximum by request and load, plus program cost, IRQ-to-target, detection and runnable-to-running observations. An IRQ can arrive before a requested deadline; it cannot grant completion before the absolute check.

The same instrumented source ran five competing workers pinned to BSP0: two at nice 0, one at −5, one at +5, and an interactive worker at nice 0 with 500 µs waits. All progressed in both modes; the +5 worker received less CPU than each of the other CPU-bound workers. Over the sample window, cumulative task execution (in worker order) was about 1.40/1.27/1.29/0.26/0.037 seconds in the automatic candidate and 1.29/1.16/1.25/0.28/0.003 seconds in the periodic control. Sampled prior quanta of CPU-bound workers were comparable, and the interactive worker usually used less than one logical tick. The ledger retains the per-sample quantum, progress and aggregate switch counters. The initial native fixture failed when the libc wrapper interpreted a successful negative nice value as an errno; the retry used the existing native ABI directly. The passing periodic control used the coarse source after frequency rejection. The observed progress and accounting do not establish a matched qualified-source fairness result across repeated boots.

The admitted KVM2 desktop soak alternated 500 µs and 30 FPS waits for 300 seconds. It checked 218,186 waits, including 217,957 registered expirations. There were no early successes, outstanding waits, live tokens or backend demotions. The BSP recorded 245,166 interrupts, 29,978 maintenance callbacks and 29,998 elapsed logical ticks during this interval. The native process exited normally and the guest reached ACPI S5. This is instrumented candidate evidence. It does not cover an ordinary one-shot release, repeated application launch mixed with multimedia for 300 seconds, or physical timing.

| Profile | Isolated candidate | Ordinary release |
| --- | --- | --- |
| PC / KVM1 | Frequency rejection, periodic | Not replayed |
| PC / KVM2 | One-shot on admitted boots, including a build without diagnostic features; timing, accounting and recovery evidence | Exact ordinary release: qualified TSC, periodic backend, desktop, native waits and S5 |
| PC / KVM4 | One-shot in lifecycle run; repeated frequency rejection in other boots | Exact ordinary release: qualified TSC, periodic backend, desktop, native waits and S5 |
| PC / KVM8 | Frequency rejection and periodic; topology is outside the candidate envelope | Not replayed |
| Q35 OVMF / KVM2 | One-shot in an admitted native wait run | Periodic; native desktop, waits and S5 |
| Q35 OVMF / KVM4 | Frequency rejection, periodic | Not replayed |
| TSC deadline masked | Periodic after frequency rejection; capability is not an admission requirement | Not replayed |
| Invariant TSC masked | Periodic after capability rejection | Not replayed |
| Forced frequency / forced skew | Both rejected at the expected source gates; periodic, native waits and S5 | Fault injection not compiled |
| TCG2 | Source rejection, periodic | Not replayed |
| `clockevent=periodic` | Periodic with either a qualified TSC or coarse source | Periodic regardless of override |

## Release decision

The per-run ledger records firmware, accelerator and CPU flags, build hashes, admission/rejection, native execution, shutdown and ownership receipts. An ordinary release build needs representative accounting, compatibility and sustained coverage before activation. Instrumented and fallback runs do not close those gates. The ordinary configuration therefore remains periodic; TSC deadline remains diagnostic-only.

Open gates are a qualified-source, matched scheduler fairness replay, representative native application compatibility (desktop clock, native audio/video under sustained load and additional legacy timeout consumers), the full candidate delivery matrix, and corresponding representative verification in an ordinary image if these gates pass. Source-rejected runs are useful evidence that the software fails closed. They provide no credit for high-resolution behavior on that profile.
