# SUNLIGHT-TIME-HR-05E — Production LAPIC one-shot decision

December 18, 2026. **HR-05E: PARTIAL. HR-05D: PARTIAL. HR-05 production
activation: OPEN. HR-06: GATED.** Keep periodic LAPIC in ordinary release
builds. No clock, scheduler, syscall, or application source changed. See the
[results ledger](sunlight-time-hr-05e-results.json) and the raw logs, inputs,
QEMU arguments and build receipts under `target/time-hr-05e/`. Earlier logs
and dispositions remain in their original evidence directories.

## Original acceptance gates

| HR-05D gate | Existing and new evidence | Remaining experiment and acceptance |
| --- | --- | --- |
| Matched qualified-source fairness | HR-05D's coarse periodic control could not establish fairness. HR-05E supplied a matched native PC KVM2 pair with one ELF, one worker binary, the same placement and qualified TSC in both modes. All workers finished; quantum and logical tick progression remained comparable. | Matched smoke evidence obtained. One fresh automatic repeat rejected the source. The fixture samples progress, previous quantum and global switch totals; it does not continuously trace the runnable queue or measure a long starvation bound. |
| Wider desktop clock and legacy consumer compatibility | An admitted Q35 KVM2 desktop run launched and closed eight ordinary apps, opened a fixture in Edit, tested its file picker and reached S5. The clock display advanced one minute over a 66-second interval in a second admitted run. MEDIA-04A exercised a real legacy timed event loop. | The Files pointer run reached the first click but stalled positioning at the minimize control. Window movement, resize, minimize/restore and Files relaunch lack completed receipts. |
| Native multimedia under both modes | Fresh Melody Mina WAV, Vorbis and MP3 EOF and process cleanup in both backends after rebuilding a wrongly linked service. One-shot transport controls, synthetic Recorder capture/preview and timed MJPEG ran. | Matched media controls remain incomplete. The qualified periodic Recorder control dropped a capture period and interrupted recording; the successful periodic Recorder fallback used the coarse source. The timed video and codec override controls also used the coarse source. Retain the existing pacing limitations. |
| Candidate delivery matrix | New lean PC KVM1, PC KVM4 and Q35 KVM4 delivery, deadline capability masked, qualified KVM8 envelope rejection, and qualified invalid/repeated parameter rejection. Prior PC KVM2/Q35 KVM2, forced rejection, masked invariant and TCG evidence still applies. | The requested candidate envelope has native wait and shutdown receipts. The initial incompatible diagnostic probe and the source-rejected attempts are retained separately. |
| Final ordinary one-shot image | Ordinary release builds and native periodic operation verified independently. | This gate follows the candidate gates. Build and exercise the actual ordinary image with automatic one-shot, including sustained operation. Nothing in this report enables a production one-shot image. |

## Admission repeatability

Host: Intel Core i7-1260P, CPU signature `906a3`, QEMU 11.1.4 and KVM
with `host,migratable=off,+invtsc`. The tested guests reported invariant TSC
and RDTSCP, with TSC deadline exposed except in the mask test. The KVM
frequency leaf reported 2,496,000,000 Hz; the guest reported no CPUID crystal
rate. Exact CPU capabilities, PIT counts, ACPI PM brackets, QEMU arguments,
firmware identities and host load/CPU pressure are in the ledger and raw
logs. QEMU uses SeaBIOS for PC and OVMF for Q35.

| Profile | Instrumented: admit / frequency reject / no receipt | Lean: admit / frequency reject / no receipt |
| --- | ---: | ---: |
| PC KVM2 | 1 / 0 / 2 | 0 / 0 / 3 |
| PC KVM4 | 0 / 1 / 2 | 0 / 0 / 3 |
| Q35 OVMF KVM2 | 2 / 1 / 0 | 1 / 2 / 0 |
| Q35 OVMF KVM4 | 2 / 1 / 0 | 1 / 2 / 0 |

The table is the bounded boot-only campaign, three attempts per profile
and image. Ten PC attempts reached the 28 s host bound without a source
receipt; they are harness timeouts, with no admission result. The longer
desktop and matrix runs supplement PC coverage, including both outcomes on
PC KVM2 and successful one-shot on PC KVM4. Counts from those workloads
are recorded separately because the host load and completion criteria differ.

The PIT guard is 5,000 ppm; measured deviations were 25–815 ppm on
completed boots in this campaign. Each of five PM samples spans about 20 ms (at least 71,600 counts)
and must satisfy a 500 ppm bound on midpoint error plus measurement
uncertainty. SMP admission still requires matching AP capabilities and
at most 500 ns measured skew. The campaign obtained 70 PM comparisons.
All 19 comparisons that exceeded 500 ppm still bracketed the KVM-reported
frequency. Some endpoint brackets were much wider than the safety budget.
This establishes reference measurement uncertainty as the immediate cause
of rejection, before automatic clock event selection or its instrumentation
runs. It does not establish actual TSC frequency jumps. A short sample
amplifies the uncertainty of its two guest I/O reads; host scheduling and
virtual I/O service can widen either interval. Both image variants show it.
The campaign does not isolate the host delay sources or establish a
calibration defect. No threshold, sampling rule, initialization order,
or qualification override changed.

## Fairness and time measurements

The PC KVM2 automatic and override runs used the same instrumented kernel
and five-worker fixture. Workers pinned to BSP0: two at nice 0, one at −5,
one at +5 and one interactive worker with 500 µs absolute waits. The workload
took five samples at approximately 800 ms intervals. All five workers
progressed and joined; no starvation was seen in this window. Cumulative
execution in worker order was **1.230 / 1.242 / 1.266 / 0.267 / 0.001 s**
with periodic and **1.304 / 1.178 / 1.272 / 0.256 / 0.014 s** with one-shot.
Nice +5 received less CPU than all other CPU-bound workers in both runs.
Prior quanta were broadly comparable; the interactive worker consumed less
than one logical tick per dispatch in the snapshots. Between the first
and fifth snapshots, both advanced 320 logical ticks. Periodic handled 320
BSP timer IRQs; one-shot handled 813 (493 additional). Global switch
counters advanced 21,884 and 28,436 respectively in that interval. The
interactive worker completed 44 versus 539 iterations overall. No wait
ownership remained and both guests exited via S5. A second qualified periodic
control reproduced the ordering; its automatic counterpart rejected TSC and
has fallback credit only.

The fresh instrumented PC KVM2 one-shot run completed **1,300** indexed
samples, with **zero early, missing or duplicate** observations. Its fresh
periodic control fell back to the coarse source. The original HR-05D
1,300 per mode pair remains the comparison with matched qualified TSC.

| Idle request | HR-05D qualified periodic median return | HR-05E one-shot median / P99 return |
| ---: | ---: | ---: |
| 100 µs | 9,757 µs | 143 / 7,798 µs |
| 500 µs | 9,356 µs | 151 / 715 µs |
| 1 ms | 8,864 µs | 115 / 586 µs |
| 2 ms | 7,828 µs | 94 / 372 µs |
| 10 ms | 9,925 µs | 90 / 120 µs |

At 1 ms idle, detection / programming medians were **13.1 / 0.92 µs** in
the historical isolated HR-05A image, **43.2 / 2.45 µs** in HR-05D, and
**21.7 / 1.55 µs** in HR-05E using the same automatic candidate ELF as
HR-05D. Median IRQ lateness fell from 32.4 to 15.7 µs between the last
two. This control identifies a substantial run-dependent component, even
with the code and instrumentation fixed. It does not isolate a residual
cost to extra hardware reads, scheduler lock hold, tracing, clock
validation, or the production programming path. Automatic selection runs
once and does not re-evaluate eligibility at each deadline.

The ledger decomposes the actual P99 rows. For HR-05D's 500 µs and 10 ms
idle waits, Ready to dispatch accounted for 11.767 and 11.420 ms of the
11.817 and 11.526 ms return overshoots; IRQ arrival was only 9 and 25 µs
late. For HR-05E the 500 µs idle P99 row was 421 µs IRQ delay, 12 µs
detection, about 0.4 µs Ready insertion, 258 µs dispatch and 24 µs return.
The 10 ms row was 14 / 9 / 0.2 / 83 / 14 µs respectively. There are ten
10 ms samples per load, so the nearest-rank P99 is the maximum. Benchmarks
do not justify changing safety checks.

## Native desktop and media

The admitted `smoke-native-ovmf2` run entered the ordinary login through
QMP, used Shell Search to launch Terminal, and ran the production ABI
wait probe. It then opened each of the following real applications from
Terminal and kept visible-window and process cleanup receipts. It completed
guest VFS settlement and ACPI S5 without a clock-event demotion. The files
and screenshots are disposable fixtures. An earlier search-driven attempt
hit harness launch/terminal focus timeouts and is retained separately.

| App | Verified behavior |
| --- | --- |
| Login, Vortex Shell, launcher, Terminal | Login, visible desktop, search-to-Terminal launch, native command input, foreground return and guest shutdown. |
| Sunlight Files | Open, visible window and cleanup. |
| Sunlight Edit | Launch with `/mnt/SAMPLE.TXT`, keyboard input, open file picker, dismiss, close and cleanup. |
| Tasks Monitor, Calendar, Reminders | Each opened visibly and closed with cleanup. |
| Calculator | Launch, key events, close and cleanup. |
| Light Lens, System Preferences | Each opened visibly and closed with cleanup. |

`windows-ovmf2` retained qualified TSC and one-shot through shutdown. Its
title-bar clock screenshots, 66.006 host seconds apart, show 7:26 PM and
7:27 PM. The same run captured pointer interaction in Files. The next
positioning step stopped at (1000, 195) while targeting (1116, 72); movement,
resize, minimize/restore and Files relaunch receive no credit from that
run. Calculator and ACPI S5 still completed.

The initial media replays failed before application execution. The embedded
`audiod` was 696,688 bytes and its ELF entry was `0xffffffff80001a20`.
The native loader rejected `SegmentOutOfRange` in the earlier HR-05D
candidate and in ordinary release. Rebuilding the existing service with
`tools/build.sh`'s userspace flags produced entry `0x401a20`; repacked
images registered `audiod` and `audiod.capture` on QEMU HDA and reported DMA
progress. The rebuilt service, original ELF and program headers are held as
separate evidence. This was a build-input correction, with no source or
timing API change.

| Fixture | Automatic candidate | Periodic control and limits |
| --- | --- | --- |
| Melody Mina WAV, Vorbis, MP3 | Admitted one-shot: EOF at 288,000 / 96,000 / 146,304 PCM frames; QEMU WAV capture and cleanup for each process. WAV reported 83 underruns at the last progress point. | Same rebuilt kernel with periodic override and coarse source: identical EOF frame counts and cleanup. WAV reported 116 underruns at the last progress point. Neither run establishes bounded DMA pacing or physical speaker output. |
| Pause, resume, stop | Existing trace-enabled Mina ELF on admitted one-shot: pause, resume, stop, restart, two seek acknowledgements and cleanup. | No fresh qualified periodic transport control. |
| Voice Recorder | Admitted one-shot: 154,624 frames, 3,221 ms, peak 3,063, preview ended and cleanup. Input was a 431 Hz software tone through a temporary host null-sink monitor. | Qualified periodic control reported a dropped capture period and interrupted recording. The successful requested-auto coarse fallback captured 159,744 frames and previewed/closed normally. |
| Native presentation, AVI demux, MEDIA-04A | Timed MJPEG submitted 120 of 120 320×240 frames, in ordinal order, 5.000 guest legacy seconds. Lateness median/P99 5.0/106.7 ms. | Periodic/coarse submitted 120 of 120 in 5.390 guest legacy seconds, median/P99 115.8/383.3 ms. Both logged zero outstanding frame leases and balanced opens/closes. These are different source-admission outcomes with variable load; they establish legacy compatibility and process cleanup, not improved pacing. Independent MEDIA-03A/03B coverage remains historical. |

MEDIA-04A frame acknowledgements provide application buffer ownership and
protocol evidence, not physical scanout. MEDIA-04B pacing limitations stay
open on their own terms.

## Delivery and runtime recovery

| Release candidate profile | Result used for qualification |
| --- | --- |
| Intel PC KVM1 | Lean candidate `pc1-abi-final1` admitted TSC, delivered native waits and reached S5. Earlier source-rejected production ABI replays passed via safe periodic fallback. |
| Intel PC KVM2 | Native one-shot and S5, including HR-05D lean; fresh qualified periodic override and fresh automatic timing/fairness. |
| Intel PC KVM4 | Fresh lean qualified one-shot, normal native waits and S5. Separate safe source rejection. |
| Q35 OVMF KVM2 | HR-05D native one-shot and S5; HR-05E admitted desktop applications and S5. |
| Q35 OVMF KVM4 | Fresh lean qualified one-shot, normal native waits and S5. |
| TSC deadline masked | Fresh lean qualified TSC and one-shot, normal native waits and S5. |
| Invariant TSC masked, forced frequency/skew rejection, TCG2 | HR-05D safe periodic, native waits and S5. Frequency and skew fault rejections are independent of the event backend. |
| Invalid or repeated `clockevent` | Qualified TSC and explicit `invalid-clockevent`, periodic, native waits and S5 for each OVMF replay. Explicit periodic override also passes. |
| Intel PC KVM8 | Source qualified, event candidate rejected topology, normal native waits and S5 under periodic. |

HR-05E explicit restoration on `timing-auto-pc2` restored periodic readback
with TSC still qualified, kept serving waits, settled ownership and reached
S5. HR-05D's unchanged runtime paths retain their qualified frozen-TSC
recovery with eight pending waits and cancellation/reap/reuse with source
retirement. The fresh fault attempts that rejected source did not inject
recovery while one-shot was active. An admitted forward-fault attempt using
the older lifecycle probe stopped waiting for its child rendezvous before
injection. Historical HR-02C forward-discontinuity evidence covers clock
publication; it does not substitute for a newly observed one-shot transition.
There is no runtime re-promotion. No independent hardware event can restore
progress after complete loss of BSP event delivery. TSC deadline and F5
supervision stay diagnostic.

HR-05D's 300-second admitted desktop soak remains valid for the unchanged
instrumented candidate: 218,186 checked waits, 29,998 logical ticks, zero
outstanding waits and runtime demotions, and S5. It is not a sustained
ordinary one-shot or mixed media qualification.

## Actual release policy and regressions

Ordinary release built with default features alone and with
`native_document_viewer`, the current renderer option. The independent
renderer-enabled PC KVM2 qualified TSC and Q35 KVM2 coarse boots with
`clockevent=auto` both ran periodic, logged
`auto-not-qualified-for-ordinary-release`, booted desktop, ran native waits,
and reached S5. The ledger distinguishes the exact ELF and ISO hashes,
including the ordinary rebuild with the corrected audio-service input.
That image booted Q35 KVM2 with high-resolution TSC and periodic delivery,
registered audiod, ran native waits and reached S5.
The ordinary dispatcher does not compile in the timing diagnostics or
the automatic owner. Boot parameters cannot bypass source or hardware
admission. In a Limine entry set `cmdline: clockevent=periodic` to select the
compatibility path. `clockevent=auto` or omission requests candidate
evaluation only in a release built with `time_hr_auto_qualification`;
empty, invalid and repeated options fail closed.

The candidate still requires Intel KVM, 1/2/4 logical CPUs, admitted TSC,
live ACPI PM, BSP xAPIC MMIO, divided LAPIC 61.875–63.125 MHz and validated
periodic vector/divider/reload with first expired countdown confirmation.
The 100 Hz logical scheduling cadence and deadline ownership are unchanged.
No qualification is extended to physical hardware, AMD, VMware, x2APIC,
live migration, suspend/resume or other topologies.

**478 host checks passed** for source recovery, clock and deadline ABI,
queue and lifecycle, event/backend/diagnostic models, scheduler quantum,
SMP, IPC, libc timing, media, VideoClock and audio. This total includes the
unchanged backend/model host executables replayed from HR-05D. The
historical 467 checks are kept separately. Native replays are counted by
actual source/backend in the ledger; isolated HR-05A/B/C evidence and
unrelated historical failures are retained without claiming complete
re-execution of every former matrix.

Production activation was withheld because the remaining desktop window
and matched media compatibility evidence does not close the original gates. The final
ordinary one-shot and sustained checks are conditional
and were not executed. **TIME-HR-06 remains gated.**
