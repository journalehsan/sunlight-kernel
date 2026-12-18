# SUNLIGHT-TIME-HR-05F — Remaining production gates

December 18, 2026. **HR-05F: PASS. HR-05D and HR-05E production gates:
closed by HR-05F. Overall HR-05: PASS for the qualified envelope.
HR-06: READY.** This follow-up reconciles [HR-05D](sunlight-time-hr-05d.md)
and [HR-05E](sunlight-time-hr-05e.md) without changing their historical
results. See the [run ledger](sunlight-time-hr-05f-results.json) and raw
evidence under `target/time-hr-05f/`. A harness completion alone does
not count as a qualification pass: source admission, backend selection,
workload receipts, and guest shutdown are evaluated independently.

## Controls

The matched candidate tests use the same extracted kernel ELF
(`08cab2523b73ec28d1c5222f903e015c56e0087c50de8a81d4ccb3d5fae389de`),
including the same embedded Display, input services, desktop, Edit, Mina,
Recorder and audio driver byte arrays. The ISO boot entries request
`clockevent=auto` or `clockevent=periodic`. The matched tests use Q35,
OVMF 4 MiB, KVM2, and `host,migratable=off,+invtsc`. The ledger retains
the ELF, fixture and firmware hashes, each QEMU argument vector, and the
actual clock-event receipts. An admission rejection supplies fallback
credit only. The fault test separately uses the existing instrumented
HR-05D ELF because the lean image has no clock fault control.

## Desktop pointer and window lifecycle

The original Files replay reproduced the HR-05E error at exactly
(1000, 195) while targeting (1116, 72). QMP listed both pointers and
selected the relative PS/2 mouse. The guest's PS/2 service was ready; the
ring-3 xHCI probe reported no usable USB boot mouse. The first click
reached Files at client coordinates (87, 371), opened Documents, and
updated the visible contents. During the second move the cursor remained
observable and the accepted HMP moves advanced the pointer. Large inputs
of 100 counts advanced only 24 pixels at a time. The harness stopped
after 40 commands before reaching the target and never sent the minimize
button edge. This was a positioning budget error. The observed cursor,
geometry and native file event rule out a lost click at the minimize
control. A later focus retry also exposed an occluded click coordinate,
and a dock retry exposed a screenshot matcher that rejected sprites
clipped by the framebuffer edge.

The evidence harness allows more moves while progress continues, stops
on observed stagnation, and handles clipped sprites. It confirms window
ownership and state through Display's read-only LIST_WINDOWS API, and
uses Display's resize receipts for client dimensions and generation.
Rendered title-bar translation independently confirms position. No
production input, Display or app behavior changed.

On the qualified candidate, Melody Mina launched as PID 46/window 3,
lost focus to Terminal and regained it by pointer click. Pointer drag
moved its origin from (176, 50) to (119, 64). Right-edge pointer drag
changed the client area from 1040×720 to 1069×720, surface generation 3.
The title-bar minimize button changed window 3 to Minimized; its dock
button restored the same owner, dimensions and ID. Escape exercised the
app's own close and worker cleanup. PID 46 exited with code 0 and the
window disappeared. Relaunch created PID 48/window 4, which also
closed and exited with code 0. Both processes and the observer settled,
there was no timer demotion, Terminal responded, and the guest reached
ACPI S5. The successful receipt is
`window-mina-pid-auto-01-ovmf2/results.json`.

Edit and Files attempts are retained. The pointer operations in Edit
worked through dock restore, but its last-window policy requested
SIGTERM even after a client close. Code 143 is not credited as normal
termination. Mina uses the existing owner close grace. This is a
pre-existing application lifecycle difference, not a clock-event result.
The failed Alt+Tab restoration attempt reproduced in the same-ELF
qualified periodic control; the successful restore used the pointer.

## Matched multimedia and Recorder

| Workload | Qualified periodic | Qualified automatic LAPIC one-shot |
| --- | --- | --- |
| Mina WAV, Vorbis and MP3 | `codecs-periodic-11-ovmf2`: progress and EOF at 288,000 / 96,000 / 146,304 PCM frames; last sampled underruns 8 / 0 / 1 | `codecs-auto-13-ovmf2`: same progress and EOF counts; last sampled underruns 8 / 0 / 0 |
| Mina transport | `controls-periodic-01-ovmf2`: pause, resume, stop, restart and seek receipts | `controls-auto-01-ovmf2`: same traced userspace ELF and controls |
| AVI/MJPEG, 320×240 at 24 FPS | `video-periodic-01-ovmf2`: 120 ordered submissions, 5.000 s legacy time, 5.003 s TSC elapsed; lateness P99 10.0 ms | `video-auto-01-ovmf2`: 120 ordered submissions, 5.000 s legacy time, 4.995 s TSC elapsed; lateness P99 8.33 ms |
| Recorder, 431 Hz null-sink monitor | `recorder-periodic-{04,12,13}-ovmf2`: six complete captures | `recorder-auto-{04,11,12,13}-ovmf2`: eight complete captures; `recorder-auto-03-ovmf2` interrupted after one lost period |

Mina processes and workers exited normally. Three sampled ranges per
codec in the emulated WAVs correlated above 0.999999 with decoded
reference PCM in both modes. The captures, reference offsets, and
scores are retained. EOF, PCM windows and sampled underruns do not
establish uninterrupted or physical output.
MEDIA-04A verified frame ordinals and presentation replies, 120/120,
and balanced video opens/closes (3,377 each) with no outstanding frame
lease. Those replies give ownership evidence rather than physical scanout
or new MEDIA-04B pacing guarantees.

Recorded captures were non-silent and comparable in duration. Both
backends saved native WAV files and replayed them through Mina to the same
PCM frame counts reported by the save operation. Per-session frames,
peak, duration, preview EOF, Recorder worker cleanup and reopened-WAV EOF
are in the ledger. The source is a deterministic software tone through
QEMU HDA and PipeWire PulseAudio, with no physical microphone involved.
The guest saves live in disposable RAM storage; the raw logs retain the
save and re-open results. Recorder discards its partial recording when
capture loss interrupts it, so there is no completed WAV from the loss
to recover. Original failure logs and setup failures remain separate.

The HR-05E qualified periodic failure and the HR-05F qualified one-shot
failure both reported a single loss with seven queued periods after the
read, while the device was running. The service combines queue eviction
and device-reported loss in the same counter. The receipts localize the
problem to missed capture delivery before Recorder completes its read;
they do not separate a delayed HDA poll, a host audio/virtual device
delay, or a late IPC consumer. Recorder deliberately interrupts rather
than saving incomplete data. Alternating repeats of the same workload
showed successful capture, preview, save, reopen and cleanup on both
backends, with no new failure mode or reproducible material regression
attributable to one-shot. This is representative compatibility evidence,
not a statistical bound on rare loss. No audio changes were made.

## Active forward discontinuity

`detailed-forward-22-ovmf2` registered eight absolute deadlines, each
with a distinct index and TID, while qualified TSC generation 0 and
LAPIC one-shot were live. The candidate has no separate exposed backend
generation number. Its first expired countdown receipt and increasing
program count prove the active hardware owner; the last pre-fault arm
count was 773. The HR-02C forward operation (70) injected the existing
one-hour raw TSC jump. The next public monotonic value was
8,991,249,826 ns, within 1.73 ms of the pre-fault read and below the
first deadline. The PM anchor matched it. Source generation advanced
once to Degraded/ACPI PM; the periodic LVT readback succeeded.

All eight waits were still owned immediately after the source change.
Eight registrations settled as eight expirations, with zero early
returns, cancellations, duplicates, queued deadlines or live tokens.
The periodic interrupt, maintenance and logical tick counters advanced
by 12 over the next 120 ms, with no new one-shot programs, remote rearm
or re-promotion. A separate native ABI process ran after recovery,
exited 0, and the guest completed VFS settlement and ACPI S5. Three
earlier admitted replays also demoted and reached S5. The ledger
distinguishes lean-image attempts without fault controls, a source
rejection, and the diagnostic fixture's initial misuse of the F3
counter as a maintenance counter. None of those is credited for the
detailed recovery assertions.

## Acceptance reconciliation

| Original HR-05D criterion | Status | Concrete evidence |
| --- | --- | --- |
| Conservative admission and safe periodic fallback; full candidate delivery matrix | PASS | HR-05E native delivery PC KVM1/2/4 and Q35 OVMF2/4, qualified KVM8 topology reject, deadline capability masked, invalid/repeated parameters; HR-05D forced frequency/skew, masked invariant and TCG. HR-05F ordinary PC/Q35 and masked fallback. |
| Logical tick preservation and qualified-source scheduler fairness | PASS | HR-05D idle/active IRQ, maintenance accounting and paired timing; HR-05E qualified PC KVM2 fairness pair, five workers settled. HR-05F ordinary sustain public ABI logical cadence. |
| High-resolution waits and native ABI; existing deadline ownership, lifecycle and restoration | PASS | HR-05A isolated event delivery; HR-05D matched 1,300 samples per mode and lifecycle/cancellation; HR-05E explicit restore; HR-05F native waits, normal termination and S5. |
| Source retirement and pending deadline correctness | PASS | HR-05D frozen-source recovery; HR-05F active forward-discontinuity replay, indexed owners, bounded publication and periodic maintenance. |
| Wider desktop, clock and legacy timeout compatibility | PASS | HR-05E clock display and representative apps; HR-05F pointer window lifecycle; MEDIA-04A timed native event loop. |
| Matched qualified native multimedia compatibility | PASS | HR-05F matched Mina, Recorder and AVI; repeat Recorder data and existing loss classification above. |
| Candidate sustained operation and normal shutdown | PASS | HR-05D 300 s, 218,186 waits, 29,998 ticks, no demotion, guest S5. |
| Ordinary release activation and representative sustained verification | PASS | Final ordinary PC KVM2/KVM4 and Q35 OVMF2; explicit override, coarse fallback, pointer window lifecycle, native multimedia and waits; 300 s with 275,208 waits and ACPI S5. |
| Relevant host regressions and historical isolation | PASS | 721 HR-05F host passes, zero failures; HR-05E's 478 checks are preserved separately. HR-05B/05C remain isolated diagnostics, including the historical unexpected demotion. |

## Ordinary release

Ordinary `cargo build --release` now includes the same automatic
LAPIC one-shot owner and policy exercised by the candidate. Debug and
explicit clock test builds preserve their prior behavior. In ordinary
release, selection is attempted once after periodic early boot. The
existing Intel KVM, 1/2/4 CPU, invariant TSC, SMP synchronization, ACPI
PM, BSP xAPIC and 61.875–63.125 MHz divided LAPIC requirements are
unchanged. A source or device rejection stays periodic. Runtime
demotion retains pending deadlines and does not re-promote. TSC
deadline stays diagnostic-only; an isolated deadline build still
checks successfully.

With Limine, set `cmdline: clockevent=periodic` on the boot entry to
force periodic LAPIC. Omit the setting or use `clockevent=auto` for
automatic selection. Empty, invalid, and repeated parameters fail
closed. Ordinary selection needs no diagnostic syscall, trigger, or
userspace tool.

The renderer-enabled ordinary kernel used for the final runs has SHA-256
`d35147c3c4cf4418f88ba5c33cdfc3c583782fe0f11634141988acbf82e90d72`.
Both final ISO entries contain the same ELF. The relevant embedded
userspace bytes matched the candidate. A rebuild with explicit source
test isolation changed only three characters of the boot build timestamp
(`3c5dc0681de7b7df0618920590ac6cabc1e7900586f54f0965458e44bc7780df`);
runtime code and embedded apps compared byte for byte.

| Ordinary release check | Result |
| --- | --- |
| PC KVM2 and admitted PC KVM4 | Qualified TSC, LAPIC one-shot, desktop, native waits and S5. KVM4 source rejection on the first attempt correctly stayed periodic. |
| Q35 OVMF2 | Qualified TSC and LAPIC one-shot. Full pointer window lifecycle on `window-mina-pid-release-auto-03-ovmf2`, including exit 0 for both Mina processes, followed by S5. Two coarse desktop attempts are recorded separately. |
| Explicit periodic / masked invariant TSC | Qualified TSC with `compatibility-override` / coarse ticks with `monotonic-source-not-qualified`; both used periodic LAPIC, ran native waits and reached S5. |
| Representative media | Mina WAV made progress to 288,000 PCM frames, exited normally and reached S5. AVI submitted all 120 frames in order, with no outstanding frame lease, then exited normally and reached S5. AVI elapsed 5.220 s with the workload running alongside other replays; the historical pacing limits still apply. |
| Sustained operation | Q35 OVMF2 one-shot: 300.000 s, 275,208 native absolute waits, no early returns, source retirement or backend demotion; legacy 100 Hz time advanced 300,090 ms. Native process exit 0, VFS settlement and ACPI S5. |

No mandatory production blocker remains for this envelope. The
transient Recorder capture loss, existing Edit close behavior,
source rejection on some boots, and historical media pacing limits
remain documented limitations. HR-06 may proceed as a separate
milestone; no HR-06 changes were made here.

Physical hardware, other hypervisors and CPU profiles outside the
admission envelope remain unsupported for automatic one-shot. Coarse
periodic fallback is a qualified outcome. Complete BSP event loss and
the MEDIA-04B performance limitations remain outside this qualification.
