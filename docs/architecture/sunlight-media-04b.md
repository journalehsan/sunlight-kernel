# SUNLIGHT-MEDIA-04B — native playback timing

December 18, 2026. **PARTIAL.** [Attempt ledger](sunlight-media-04b-results.json).
Evidence under `target/media04b/<attempt>/` includes serial, QEMU log, disposable
FAT images and the harness receipt (arguments, SHA256s, desktop, exit).
A harness PASS only means the expected protocol and exit were seen. It does
not certify rate, identity, outstanding resources, or scanout.

## Reference and scope

04A remains historical: five 320×240/24 runs, 600/600, zero drops or duplicates,
5.000 guest seconds, 4997.94–5003.33 ms by TSC. 506 positive guest offsets,
about 5 ms median, 8.33 ms P95 and 20 ms worst; commit P95 13.85–19.10 ms.
640×360/30 took 5150 ms. TCG strict 120/120 in 63510 ms, exit 143;
real-time 2/120 in 13160 ms. The previous loop export loss remains a failure.
No retiming, frame shedding, scheduler, IPC protocol, driver, GPU, audio or
codec change. Strict uses the original rational VideoClock, 4 KiB buffering,
lookahead, held pending lease, absolute end including the last interval,
generation-bound publication and synchronous Display response.

## Clock audit

* `kernel/src/arch/x86_64/interrupts.rs` calibrates TSC against PIT mode 2
  (1,193,182 Hz, reload 11932). `lapic.rs` measures the local countdown
  against calibrated TSC with fallback. LAPIC periodic interrupts target
  100 Hz per CPU, legacy PIC IRQ0 masked in these boots. This is a nominal
  interrupt rate, not a measured delivery guarantee or a context switch
  every 10 ms. The BSP samples internal now_ns and advances global ticks;
  APs don't multiply elapsed time. `kernel/src/timekeeping.rs` advances to
  elapsed whole ticks when calibrated, otherwise by interrupt. Delayed
  interrupts can skip visible ticks. monotonic_ms and monotonic_ns expose
  the same atomic epoch at **10 ms** resolution, including after migration.
* `services/timer_server/src/main.rs` takes the maximum received absolute
  tick sequence and answers GET_TICKS. Coalescing does not slow that sequence.
  The player does not use this service. `ipc/src/lib.rs` monotonic_millis
  uses syscall 86. The diagnostic reads fenced TSC and uses each boot's PIT
  calibration. That is a distinct sampling path but shares the oscillator
  with calibrated timekeeping. No independent hardware wall reference,
  verified all-core skew bound, or migration guarantee. KVM requested
  host,migratable=off,+invtsc; diagnostic CPUID 80000007:EDX[8] confirms
  invariant rate on tested KVM, absent on TCG max. Invariance alone does
  not prove equal offsets. Treat small signed errors accordingly.
* `sunlight-media/examples/native_timed.rs` ceilings positive remaining ns
  to ms (cap 50), checking absolute deadlines again on return. A 1 ms
  overload poll follows submission if 40 ms elapsed since polling.
  `sunlight-ui/app.rs` returns queued events immediately or clamps 1–200 ms,
  does synchronous EVENT_POLL, subtracts elapsed whole ms, then on an empty
  result parks on a private endpoint for any remainder. No independent
  periodic UI timer. `ipc_recv_timeout` samples monotonic again and arms
  absolute ms. `kernel/src/arch/x86_64/syscall.rs::ipc_set_deadline` ceilings
  ms × 100 / 1000; `kernel/src/ipc/mod.rs` checks the indexed generation,
  endpoint and scheduler tick at expiry and retry. Thus both reads and
  expiry quantize. With an unchanged tick, ceiling to ms then ticks gives
  the same tick as direct ceiling. A tick between samples, an over-budget
  snapshot or delayed dispatch can add latency. A partial first tick can
  also make a relative wait shorter than requested in TSC time.
* `sunlight-libc/src/time.rs` nanosleep retries an absolute ns futex
  deadline; `kernel/src/sched/mod.rs::expire_native_futex_timeouts` compares
  to tick-derived monotonic_ns. Finer representation cannot schedule an
  intermediate interrupt. No runnable transition timestamp in this trace:
  expiration, enqueue, dispatch, host descheduling and syscall return are
  not individually resolved. Tick events are not interrupt counts.

## Software Display

`sunlight-ui/app.rs` draws decoded BGRA into Window canvas. A hidden-to-visible
copy exists only for a mapping at least twice the frame size.
`services/sunlight-display/src/main.rs` creates the ordinary surface with
layout.surface_len_bytes. Do not charge an unconditional second client
copy. The visibility hook fires after the conditional copy even when skipped.
COMMIT_FRAME blocks in ipc_call. Display verifies ID/owner and can sample a
bounded preview **before** replying; unknown windows can also receive REPLY.
After reply it marks full damage on first presentation, then window chrome
bounds, and calls redraw_scene. Compositor work can delay subsequent requests
including EVENT_POLL; no refresh barrier in this handler. A client reply
does not time the redraw, certify positive ownership acceptance, fence
physical pixels, or authorize concurrent reuse by another producer. One
outstanding call, unchanged mapping lifetime. Client timing cannot separate
queue service, preview, wakeup or previous redraw. No isolated damage
comparison. A separate Display study should timestamp receive, preview,
reply, dirty area and redraw completion on the same request IDs before
considering queue changes.

## SUNLIGHT-TIME-HR-01 — High-Resolution Monotonic Clock and Deadline Audit

Justified for pacing granularity, independently of throughput. Audit
timekeeping, PIT/TSC calibration, ACPI, LAPIC, scheduler expiry, IPC, futex,
libc, Timer and UI together. Qualify invariant frequency, per-CPU offsets,
drift, suspend/resume and VM migration; reject unstable counters, test HPET
as reference/fallback where actually usable (ACPI discovery is insufficient).
Publish a monotonic ns epoch with checked scaling, coherent read/rebase and
a conservative fallback. Preserve ABI and existing coarse consumers. Add
absolute ns blocking deadlines, retaining generation, cancellation, endpoint
and owner checks. Program the earliest event using qualified TSC-deadline
or calibrated LAPIC one-shot, rearming for earlier insertions, remote wakeups
and periodic scheduler/accounting boundaries. Preserve the scheduler quantum;
avoid idle periodic high-rate interrupts. Measure wake cost, interrupt count,
power and fallback behavior. No deadline-mode capability assumed here.

Acceptance: monotone reads across 1/2/4 CPUs and migration, bounded measured
skew and rate error against a separate reference, no early expiry, sub-ms
representation and measured sub-ms idle P95 wake error on qualified machines,
separate enqueue-to-run tails under load, no spins, missed cancellation,
duplicate delivery, ABI regressions or changed scheduler policy. Test KVM,
TCG fallback and physical hardware; rerun this matrix. This is a proposal.

## Reproduction and measurement

Use the 03B MAIN and 04A WIDE/LONG fixtures, original 02B reply.iso and
ordinary Terminal launch. Each boot uses fresh snapshot FAT drives. From
a fresh evidence root (do not overwrite attempts):

```sh
python3 tools/test_media04b.py --extended --build A B C D E A-read A-prepare A-wait A-commit
python3 tools/test_media04b.py main:A:MAIN:2:normal memory:B:MAIN:2:normal file-null:C:MAIN:2:null memory-null:D:MAIN:2:null prepared:E:MAIN:2:normal
python3 tools/test_media04b.py wide:A:WIDE:2:normal four:A:WIDE:4:normal long:A:LONG:2:normal sustained:A:EXT:2:normal loop:A:MAIN:2:loop
python3 tools/test_media04b.py cycles:A:MAIN:2:cycles restart:A:MAIN:2:restart-near read:A-read:MAIN:2:injected tcg:A:MAIN:tcg:normal
python3 tools/analyze_media04b.py
```

Use new labels per repetition. Other cases: controls, active, paused,
and injected with A-prepare, A-wait or A-commit. Build the probe separately
from Mina/Recorder; a combined invocation unified incompatible global
allocators (native.log). See apps.log and release.log for successful
separate release builds. The three 04A Linux host commands passed
330 + 362 + 113 = 805 tests including VideoClock, media foundations,
demux, JPEG, scratch, sun-img, IPC, audio, Mina library, Recorder, audiod,
UI and Display. No Mina hosted binary, physical device, GPU, VFS suite,
secret_store or audio underrun requalification. The desktop boot is the
hash-matched software ISO, not a rebuild of concurrent kernel changes.

A–D use identical MAIN packets and absolute policy. B/D preload at most
512 KiB before the anchor, then meter buffered MemorySource calls instead
of NativeFile. C/D perform timed publication and release with no canvas
or commit; ordinary event snapshots remain. A hidden window may lack focus:
initial C1, tcgC and accidental D base-1-WIDE reached EOF but missed Q
and have no cleanup or complete trace. Corrected null probes exit at EOF;
no mock Display success. E reuses a single predecoded first picture with
synthetic ordinals and deadlines; no timed demux/decode. This isolates
constant content, not identical changing pixels, and deliberately retains
one lease until exit. Its synthetic timeline trusts only the generated
fixture's declared count. No general AVI policy inferred.

Bounded 1800 × 17 u64 frame rows and 4096 × 9 u64 wait rows (539712
payload bytes together), exported after playback; omitted counts fail
completeness. M4 f extends the 04A schema by the visible-copy boundary.
M4 w: generation, prior submissions, state (playing/paused/ended),
requested ms, entry TSC, snapshot return or zero, poll return TSC,
return guest ns and Tick flag. Requested diagnostic wake = entry plus
budget; actual kernel arm is not exposed. Join on generation and prior
submissions; several events or none may precede a picture. The final
hold has no successor. Stop and cleanup retain the 04A schema.
Each generation partitions expected ordinal slots into submissions,
explicit drops (zero), pending cancellations and untouched suffix.
Null publications are counted separately from replies. Manual operations
change anchors, so no uninterrupted pacing claim for controls.

Distributions: count/min/median/nearest-rank P95/P99/max, [0] if empty.
Commit entry is the submission point. Signed TSC error uses that boot's
anchor plus rational deadline delta; negative values can reflect starting
within a coarse tick. Guest offsets are separate. Expired means at least
one whole period late. Interval SD is population SD. Frame total includes
packet start through reply (or null completion), not previous admission.
Source calls include seeks/lookahead; preparation includes packet, decode
and peek. Ready-to-publication can contain waits. Snapshot is nested in
event wall; post-snapshot includes dispatch and possible park. Tick overrun
is return minus requested budget, not scheduler-only. Dispatch residual
runs from last event return to next preparation or publication. Commit
contains conditional copy and synchronous IPC. Do not sum nested intervals.
Source calls, replies, snapshots and Tick counts are observable work,
not all lower-level IPC operations, hardware wakeups or application CPU.

## TCG attribution and shutdown

Reprocessing 04A strict rows with the same TSC scale: preparation **2.937 s**
(including 1.712 source, 1.217 decode), commit **23.755 s**, playing event
calls **36.190 s** over 63.514 s TSC. Only 3.964 ms total ready-to-publish:
almost all event time was outside the frame total. 03B's 46.018 ms median
buffered extraction+decode and separate display experiment did not include
the timed owner's overload event path. The 04B tcgA run took 110.891 s:
3.987 s preparation (2.399 source, 1.574 decode), 0.178 canvas,
42.880 commit and 63.322 playing events, of which **63.316 s** was already
spent by snapshot return. These are measured client intervals, not server
CPU. Even replacing every park with instantaneous dispatch would leave
most of this workload. Export cost 241 ms **after** playback. Host load
differed, and TCG exposed no invariant TSC; don't interpret the difference
between boots as a code regression.

04A tcg serial explicitly records detach → last window → SIGTERM → 143 →
reap. Display's app_lifecycle.rs defers termination when the owner successfully
sets nonzero grace. Window::set_close_grace uses a 500 ms bounded call and
04A discarded its result. A timeout or refusal is plausible, not proven.
04B logs the result; tcgA reported grace=true and cleanup/exit zero.
No change to termination policy. Keep export before Window drop; retain
the historical failure as unresolved rather than treating a reap as cleanup.

TCG file-null tcgC3 completed in 39.440 s, memory-null tcgD in 12.656 s,
both 120 publications and clean exits. Snapshot totals alone were 35.013
and 10.569 s. Thus the delta is not a VFS estimate. Their packet/decode
intervals and 03B extraction-only data are the available controls, not
new standalone codec throughput tests.

## Native qualification

Original ELF SHA256 f62241f5… archived as original.elf with original.rs.
Use base-2-MAIN, base-2-WIDE, base-1-MAIN, orig4, orig1w, orig4w.
The rolling initial harness picked up rebuilt examples for base-4-MAIN,
base-1-WIDE and base-4-WIDE; retained but **excluded** as baselines.
Use fixture and ELF hashes, not directory names. Matching original 1/4
CPU MAIN elapsed 4986.68/4994.75 ms; WIDE 14925.66/8906.75 ms.
These are diagnostic samples under differing contention, not CPU scaling.

The stress series overlapped other guests and some builds. Host runnable
delay was not instrumented. The serial solo series excludes overlap with
other matrix guests. Same KVM CPU model, two vCPUs, 2 GiB, media,
timing policy, ISO and harness. Do not pool load regimes as identical.

| Stress sample | Strict frames | Elapsed TSC ms | Interval P95 ms | MAE ms | Expired |
|---|---:|---:|---:|---:|---:|
| A1 | 120 | 4997.60 | 50.39 | 3.42 | 0 |
| A2 | 120 | 4992.69 | 50.26 | 3.18 | 0 |
| wide1 | 150 | 5397.02 | 65.68 | 12.66 | 89 |
| wide2 | 150 | 8111.77 | 147.48 | 29.57 | 121 |
| wide3 | 150 | 8088.53 | 144.78 | 30.33 | 149 |
| wide4 | 150 | 5458.53 | 74.17 | 14.53 | 131 |
| wide5 | 150 | 8488.95 | 161.28 | 32.81 | 136 |
| LONG | 1440 | 60823.68 | 77.88 | 14.44 | 991 |
| MAIN × 12 | 1440 | 59992.84 | 58.71 | 6.33 | 213 |
| sustained WIDE | 1800 | 63580.77 | 78.80 | 15.44 | 1774 |

All rows reconcile, zero drops, duplicates or observed stale publications,
all replies and clean EOF/exit. 750/750 short wide but 0/5 met one-frame
duration tolerance under stress. four1/four2 150 each at 8736/8238 ms.
On wide2 commit and snapshot alone took 3.247 and 2.526 s; source calls
1.285 s, decode 0.730 s, canvas 0.077 s. Across wide1–5 commit P95
30.84–69.33 ms, snapshot 41.68–91.24 ms, source 25.57–48.99 ms,
decode 6.00–10.08 ms. Decoder work is real but smaller than either
Display path. Even E1/E2 without timed extraction or decode had commit
P95 78.93/43.34 ms and elapsed 5737/4998 ms. Memory B1/B2 removed
file reads but still showed 46.34/24.24 ms commit P95; C3/C2 retained
file reads and no commit, finishing 5001/4995 ms. D1/D2 finished
5000/4988 ms with snapshot P95 36.55/5.73 ms. These are not additive
counterfactuals. No fixed refresh phase follows from these samples.

## Controls, memory and closure

* cycles: three pause/resumes held at 11, 23 and 37, then 120 replies.
  Paused close: 23 polls, 21 Tick in ~1.05 s. controls: paused step,
  Home/R during playback, post-EOF restart, generations 4 and 5 reached
  EOF. restart at 4.6 host seconds replaced generation after 92 frames
  under load (near intended end, not actual last frame). Active Q
  stopped at 18 and cancelled one. Paused/ended wait counters and
  stable submission counts support blocking, not a CPU utilization claim.
* Diagnostic request_close injections inside the metered read after
  native return, after decode before peek, after snapshot before wait
  return, and at visible transfer before commit IPC. read, prepare and
  wait-final submitted 9/12/32 then cancelled one; commit completed its
  13th synchronous reply before shutdown. No post-cancellation rows.
  Cooperative boundary tests, not proof of interrupting a syscall, codec
  or in-flight Display operation. First wait cleaned up but omitted the
  closing event; moved recording before close check. wait2 selected a
  mismatched injection name, timed out after EOF; wait-final corrected it.
* Twelve EOFs: 4 FDs, zero leases, 7 live allocations, 548173 requested
  bytes, 907544 peak backing each. Guest end error +80, +160, 0 ms
  through loop three; +10 at six, zero at twelve. No monotonic growth.
  LONG/sustained peaks 907832/1570712 bytes, live 548461/547664 at EOF,
  36953/44966 balanced allocations/frees, 1223/1256 source reads and
  six seeks each. Final three FDs, zero leases, live bytes and failures.
  External SHM excluded. Two 921600-byte maximum slots, one held in
  sequential playback. Scratch host suite measured 100048 peak vs
  131072 cap, zero retained; not a native allocator breakdown. One
  reusable compressed packet capped at 1 MiB. Observed long-run lateness
  is real even though absolute arithmetic avoids cumulative rounding.

## Decisions

No production pacing optimization. The owner already prepares immediately
unless servicing input; removing the overload poll would starve controls
under continuous backlog. Shortening waits cannot remove synchronous
snapshot service. Keep rational absolute deadlines, the current allocation
strategy, two decoded slots and synchronous acknowledgements. No evidence
for a safe redundant copy or repeated submission to eliminate. Before and
after below compare diagnostics only, not an optimization speedup.

VFS tails consume meaningful slack under contention but removing file I/O
did not consistently improve pacing. Maximum packet payloads MAIN/WIDE/EXT:
3933/3250/3424 bytes (ffprobe); keep 4 KiB buffering. A second synchronous
read simply moves work. Defer asynchronous prefetch. Reopen MEDIA-04C
only after matched wide traces show source-bound missed deadlines with
Display under control. A single producer would own the descriptor, buffered
cursor and borrowed packet. Transfer one owned compressed slot (≤1 MiB
additional, no third decoded frame), block on a full slot, never race
seeks or share the demux cursor. Tag with generation, ordinal and PTS;
on cancellation wake both ends, finish in-flight I/O, discard stale
results and join before rewind/close. Recheck publication and measure
peak backing, stalls and release before adoption.

MEDIA-05 synchronized playback is blocked: uncertain presentation time,
tick-limited wakeups and repeated wide overruns. No audio clock or
physical presentation evidence was collected.

## Serial comparison (KVM 2, milliseconds)

| Run | TSC duration | Interval P95 | Interval MAE | Source P95 | Decode P95 | Commit P95 | Snapshot P95 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Original MAIN | 4995.45 | 50.09 | 2.69 | 10.16 | 1.14 | 9.02 | — |
| soloA FAT | 4987.73 | 50.13 | 3.07 | 15.16 | 1.68 | 15.45 | 12.34 |
| soloB memory | 5001.72 | 50.15 | 2.92 | 0.002 | 1.01 | 14.00 | 12.98 |
| soloC FAT null | 5002.03 | 50.15 | 2.70 | 7.60 | 1.54 | — | 0.54 |
| soloD memory null | 5000.45 | 50.11 | 2.78 | 0.002 | 1.09 | — | 0.50 |
| soloE prepared | 5003.14 | 50.24 | 2.84 | — | — | 14.21 | 14.87 |
| Original WIDE | 4999.84 | 40.22 | 4.79 | 18.82 | 3.63 | 18.27 | — |
| soloWide | 5001.00 | 40.36 | 4.84 | 19.65 | 4.03 | 20.28 | 15.04 |

All serial A–E runs ended at 5000 guest ms, 120 ordered publications,
zero expired, guest lateness P95 8.33 ms even without decode, Display
commit or file reads in D. Tick return minus request P95 ranged 5.50–7.77
ms. soloA measured 40 positive and 80 negative relative TSC offsets,
no guest-early frames; the coarse anchor is not a calibrated tick edge.
The visibility boundary P95 was 0.0001 ms vs 15.4456 ms from there to
reply. Commits ≥10 ms apart in cost occurred at gaps of 1–39 frames
(median 2); no fixed cadence established. soloWide passed duration but
had one expired interval. The isolated results qualify short operation
only. 51 boot receipts retained: 46 with complete reconciled traces and
settlement, four harness failures plus the first wait trace omission.
The extended output-name collision occurred before boot; sustained used
a fresh directory.
