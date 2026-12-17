# SUNLIGHT-GPU-COMP-05I — Cooperative rendering latency and settlement

**PARTIAL. COMP-06 remains blocked.** Raw logs, image and command provenance,
timing distributions, failed attempts and the machine-readable decision are
in `target/comp05i/`. COMP-05F/G/H evidence is retained separately.

## Measurement boundaries

In both 05F and 05H, `Demo::poll` captures `now` before size observation,
damage lookup and `Demo::render`. The successful path adds
`monotonic_millis() - now` to `draw_ms` after `render` returns, before
marking damage and calling `redraw_scene`. The clock has 10 ms guest ticks.
The failure path records a separate sample and never contributes to this
counter. The operation boundaries are equivalent in both implementations:

| Operation | Included in Display draw time |
|---|---|
| On resize/reconnect: nameserver lookup, HELLO, CREATE, QUERY, BIND, SHM map | Yes |
| Matrix write, RENDER IPC and validation, ACQUIRE IPC and validation | Yes |
| Kernel preparation, GPU submission, completion check and fenced readback | Yes |
| GPU retirement, PMM disposition and kernel pixels into shared backing | Yes |
| Display front allocation, pixel copy, on replacement old DESTROY and SHM unmap | Yes |
| Scene redraw, transfer/flush to scanout, visible screen update | No |

The synchronous service replied to RENDER before drawing inline. The
cooperative service also replies before BEGIN; it can receive ACQUIRE
while drawing and retain the original caller target. This changes where
ACQUIRE waits within the same measured interval. Its deadline is still
500 ms and armed by the caller. First-frame QUERY injection in the
diagnostic image adds work that must be excluded from steady-state
comparison. Historical aggregate draw and FPS values remain unmodified.

`[05I-FRAME]` samples one in four successful sequences using the
PIT-calibrated guest TSC. The comparable application latency is from the
same point in `Demo::render` in all instrumented variants, before matrix
write/RENDER, to the Display window front copy. On a replacement it omits
candidate creation and old stream destruction; warmup and replacement
samples are separated from steady state. It measures delivered window
pixels; it does not timestamp scanout. ACQUIRE-to-observation and the
original coarse tick are separately available. Serial cost and guest
scheduling are inside some intervals; the initial synchronous versus
05H totals do not control for diagnostic cost.

## Wait diagnosis and correction

05G polled the same control queue synchronously inside its driver request.
05H retained a single kernel ticket and separated control queue publication
and observation, but the service attempted one IPC receive on every
observation and timed the receive every 128 outer turns. Failed checks,
successful checks and new submissions all incremented the same counter.
The timed receive wakes for pending IPC or the receive deadline, with 1 ms
rounded to the 100 Hz tick. GPU completion alone cannot wake it. There
is no unconditional yield. An empty timed receive can include actual
queue park, scheduling and timer delivery; its full duration cannot be
attributed to timer hardware or to GPU execution.

The preliminary B1 320×320 samples are retained despite a harness failure
after the initial window. Ten steady samples have median application time
11.86 ms, 158 outer turns, and 5.22 ms in timed receives. In the full
geometry B2 attempt, the 320×320 sample median was 11.80 ms and median
timed receive time 5.52 ms; 72 successes sampled this size. This identifies
a material contributor with equivalent measurement boundaries. B2 also
reported three 500 ms ACQUIRE timeouts while a source snapshot was doing
I/O; those failures are retained, and the comparison does not isolate host
contention or explain every long sample.

The kernel step now distinguishes a newly submitted command, an
unchanged used index, and terminal completion. The service tries up to
four steps when completions are already available. It returns to IPC
after a single pending observation or the four-step bound, and processes
at most one incoming message before advancing again. This limits an
IPC turn to four single-command advances instead of the potential 22 in
a full successful frame. The 128-check backoff applies only to consecutive
misses, restarting on progress; idle still blocks on a 250 ms receive.
This can spend more active checks before the first timed receive when
commands repeatedly make progress. It does not change the wait duration
or add a scheduler yield. Terminal deferred replies are attempted in the
same turn; there is no receive round trip after eligibility. Recovery
uses the same bounded policy.

An already complete ACQUIRE replies in its receive turn. Deferral
requires the active epoch, owner incarnation, handle, sequence and
binding, and permits one waiter for that transaction. The kernel owns
the exclusive reply target and rechecks liveness at consumption. When
the service observes a withdrawn waiter it cancels the matching live
frame; a missing generation is drained without delivering pixels to a
replacement. The trace can time deferral to the terminal reply attempt:
in the first sustained run, 3,014 successful deferrals had median
8.41 ms, p95 14.39 ms and max 59.97 ms. This includes the dependency
wait. It does not measure dequeue-to-deferral, exact eligibility, or
publication-to-client scheduling as separate intervals.

## Completion evidence

The control queue's used-index update is the notification visible to
software. A single check of an unchanged index does not consume the
record. The active ticket validates slot, shadow advance, descriptor
head, response length, status and readback fence before proceeding.
No GPU interrupt is wired to the compositor, no separate service pumps
the completion, and the compositor cannot currently wait on both the
GPU and IPC. The existing IPC receive waker does not watch DMA memory.
Ordinary Display access can observe the one outstanding command under the
device lock; this existing serialized driver path does not hand ownership
of the result to Display. The corrected Ring 3 path does not issue a
synchronous frame call.

The settlement image records preparation, per-command publication,
last observed pending, observation, pixel copy and PMM disposition.
The readback and resource retirement can be identified by op and ordinal.
In the revised S2 capture, the sample before the last miss and the
sample after the first successful check bound the *used entry's
visibility*. They do not timestamp device or renderer execution. The
initial S capture stamped after each operation and cannot establish a
hard lower bound on visibility. For S2 commands with no pending
observation, the samples before submit and after observation give the
broader bounds. Data for notification-to-wakeup
is unavailable because there is no direct notification. The instrumented
service records totals for advance, receive, timeout and peak receive
interval and the exact number of advance calls. These wall intervals are
not compositor CPU execution time. Per-iteration runnable time, CPU
switches and a complete IPC enqueue/receive/terminal observation timeline
remain distinct evidence gaps. The S2 resize run sampled nine jobs:
readback pre-submit to observation was 6.97 ms median (17.69 ms max),
with a 5.99 ms median visibility bracket (15.63 ms max) and 99 median
checks. The corresponding submit-command wall times were 1.53 ms median
and 3.53 ms max, with a 0.033 ms median visibility bracket. These
intervals show a large remaining readback observation gap; the samples
do not resolve how much is device work, a guest timeout or scheduling.

## Settlement boundary

05H confirmed contexts and resource counts and an orphan recovery, but
did not confirm final SHM view removal and allocator disposition, reply
target removal, or command identity across a service epoch change. The
opt-in settlement feature observes those paths on existing ownership
boundaries. It tags only the GPU compositor's SHM and IPC endpoints:

| Receipt | Identity and terminal event |
|---|---|
| Contiguous DMA backing | Owner VM + transaction + base and page count; all pages returned under the PMM lock after confirmed device teardown |
| Command completion | Transaction + ordinal + wrapped used index in the sample; all issued/confirmed counts compared per retired ticket |
| SHM backing and views | Bearer token + PID/VM/VA for each view; synchronous removal, final-view reclamation and matching increase in PMM free count |
| Deferred reply | Server VM + deferred token plus endpoint, caller PID/incarnation and original call generation; consume or withdraw exactly once |
| Endpoint capabilities | Endpoint + VM + token; owner and derived tokens revoked with the endpoint; repeated lookup returns the published token |

The diagnostic reports consumption of a deferred token independently of
a successful delivery. The existing kernel reply path still enforces
the original absolute deadline. Cancellation or stale binding makes
the service omit the output pointer. A waiter that expires during a
terminal syscall cannot be granted FRAME_READY by a late reply. Logical
invalidation does not stop DMA. The old ticket is drained without
client pixels on RECOVER, and the replacement can use a restarted
transaction counter only under its own owner VM key. Uncertain transport
or failed GPU teardown is quarantine, not physical reclamation.

## Focused native results

Two runs per image used QEMU 11.1.4, KVM, SeaBIOS, two vCPUs,
4 GiB, 1280×800 VirtIO VGA, EGL/VirGL on `renderD128`, the same compiler
profiles, test features and a single 320×320 animated window. The images
ran sequentially, with B/C1/C1/B followed by the two A trials and then
the two final C trials. A uses the retained 05F synchronous service and
the same instrumented Display and kernel configuration. Host applications and build activity
were not quiesced; this comparison is controlled for guest configuration,
with no claim about host scheduling equivalence. Percentiles use nearest
rank, so p99 equals the maximum when fewer than 100 frames are sampled.

| Metric | A: synchronous, n=69 | B: 05H, n=68 | C: final, n=67 |
|---|---:|---:|---:|
| Front delivery ms, median / p95 / p99 / max | 5.81 / 8.90 / 16.61 / 16.61 | 12.13 / 39.23 / 63.56 / 63.56 | 6.61 / 10.51 / 29.54 / 29.54 |
| ACQUIRE to observation ms, median / p95 / max | 4.95 / 8.19 / 9.44 | 11.24 / 22.60 / 55.64 | 5.27 / 8.15 / 10.17 |
| Sampled draw ticks ms, median / p95 / max | 0 / 10 / 10 | 10 / 40 / 60 | 0 / 10 / 30 |
| Delivered FPS, two trials | 24.24, 24.36 | 23.32, 23.52 | 24.52, 24.23 |
| Receive-loop turns, median / p95 | Unavailable | 164 / 307 | 172 / 284 |
| Advance calls, median / p95 | Unavailable | 164 / 307 | 191 / 303 |
| Timed receive attempts / empty timed returns, median | Unavailable | 1 / 1 | 0 / 0 |
| Timed receive wall ms, median / p95 | Unavailable | 3.86 / 23.73 | 0 / 0.31 |
| Peak individual receive wall ms | Unavailable | 28.16 | 23.08 |
| QEMU drawing CPU, both runs | 209.31–209.39% | 212.07–213.04% | 208.47–209.33% |
| QEMU idle CPU, both runs | 199.97% | 199.63–199.97% | 199.63–200.31% |
| QEMU peak RSS, both runs | 1,033,196–1,034,856 KiB | 1,034,796–1,035,428 KiB | 1,034,632–1,034,780 KiB |

The median dropped 5.52 ms and p95 dropped 28.72 ms from B. The first
correction, with 10.19 ms median, still counted misses across commands
when a burst made progress and finished on a miss. The final policy
uses the step count to reset before counting that miss. It spends more
checks but reaches the timed backoff less often. Aggregate QEMU CPU
includes the whole guest and host device work; it does not establish
per-service CPU use.

C remains 0.80 ms slower at the median and 1.61 ms slower at p95 than
synchronous. At the tail, final run 1 sequence 44 spent 29.17 of 29.54 ms
before the ACQUIRE call and had no timed receive. Final run 2 sequence
108 spent 26.29 of 27.29 ms before ACQUIRE; its overlapping service trace
had a 23.08 ms timed receive. These isolate different observable
intervals. In particular the worst sample is not a GPU completion wait
on the Display ACQUIRE reply. The pre-ACQUIRE interval still combines
matrix work, RENDER IPC and Display scheduling. The device versus
scheduling share has not been isolated. No faster device or reduced
per-service CPU claim follows from these data.

B2 sampled the full geometry list but had frame timeouts. C1 lost its
480×320 geometry after pointer release and exited. C2 repeated all nine
geometries with the first correction, delivered 1,845 frames and reached
S5. Examples of B2/C2 median front delivery in ms: 160×120 11.34/7.98;
480×320 11.70/11.32; 640×480 27.89/11.29; 800×600 24.40/11.63;
960×540 14.27/11.61; 513×377 13.32/11.14. These sweeps are descriptive:
B2 had expiries and was under concurrent snapshot I/O, and neither a
full A sweep nor a full final C sweep is available.

C1 serial reports owner VM 94, transaction 1 issued at 8,574,797,585 ns,
pending at 8,577,553,878 ns, QUERY enqueues at 8,574,687,395 and
8,589,335,440 ns, and retirement at 8,593,373,931 ns. Both replies returned
success with the job active; the second enqueue occurred after pending.
The first enqueue preceded submission, but the service received and
replied after observing pending, in serial order. The third reply was
after retirement. The service's guest ticks were not subtracted from
kernel timestamps.

Final fixed run 2 independently reproduced two successful QUERY replies
after the pending observation and before retirement. One caller observed
its reply after the retirement marker, which is consistent with
publication followed by scheduling delay. Final fixed run 1 did not
interleave a first-frame QUERY before retirement.

The normal-close settlement guest delivered 144 frames and confirmed
144/144 DMA allocations reclaimed, 3,168/3,168 submitted commands
observed, 139/139 deferred reply tokens consumed, 1/1 SHM object freed and
2/2 views unmapped. The QEMU cross-check pairs each retired ticket with
its sequential cube context and resource operations: 144/144 contexts
and 576/576 resources. The boot fixture's original endpoint and two tokens
were revoked; the production-lifetime service endpoint and its two
tokens remained at S5. This is desktop quiescence with a resident service.
No outstanding frame state was inferred from the sum of contexts alone.
The opt-in fault and resize attempts retain earlier failures, including an
armed restart probe that did not enter rendering and a missed 240×240
commit. Neither counts as a completed qualification. The restart retry
did pass: VM 94 job 316 exited with its draw outstanding. Display observed
PeerClosed; replacement VM 100 reclaimed the old job's 111 pages with
all 22 command observations, then ran its own job 1. The desktop settled
353/353 contexts, 1,412/1,412 GPU resources, 353/353 DMA allocations,
285/285 reply tokens, 8/8 SHM objects and 16/16 views. Two old endpoints
and four old tokens were revoked; one endpoint with two tokens remained.
Native device-error settlement remains unverified; host rollback tests
are separate from the native resize fault probes.

The S2 resize retry passed all nine requested primary sizes, the overlap
resize to 420×265, restoration, close, reopen and S5. Its 1,113 frames
reconciled 1,113 contexts and DMA allocations, 4,452 GPU resources,
1,087 deferred replies, 107 SHM objects and 214 views. Peak live inventory
was one DMA ticket, three SHM objects and six views. As in the focused
close and restart runs, only the resident endpoint and its two tokens
remained at S5.

The final wait-policy build repeated normal close and shutdown. The
identity ledger closed 155/155 contexts and DMA tickets, 620/620 GPU
resources, 137/137 deferred replies, one SHM object and both of its
views. The only surviving authority was the resident endpoint and its
two tokens. The resize and restart captures used the same ownership and
recovery code with the earlier wait policy.

## Qualification

Results are recorded independently for performance, correctness and
settlement in `target/comp05i/summary.json`. The original 381 host checks
and nine new policy/ledger checks passed (390 total). The new tests cover progression,
short-circuit on pending/terminal, fairness budget, reset on useful work,
idle blocking and backoff on consecutive misses, identity reuse and
rejection of inconsistent resource totals. This does not establish
all device-failure or scheduling combinations on native hardware.

The final ordinary image passed the 2D desktop and shutdown checks
without the timing or settlement features. The same image with VirGL
displayed two animated windows, delivered
133 and 112 frames respectively, and reached S5. An earlier production
VirGL attempt delivered frames but did not reach the shutdown shell; its
failure remains in the evidence directory.

All five consecutive representative runs passed at SeaBIOS with two
vCPUs. They delivered 3,222, 3,098, 3,223, 3,130 and 3,140 frames across
the original 2,000-checkpoint workload, dynamic resize, overlap, close
and reopen. Each guest recorded no frame failure, reconciled the desktop
inventory and reached S5. Short focused attempts do not count. The
separate matrix runs two sequential executions at each of SeaBIOS 1/2/4
vCPUs and Q35 OVMF 1/2/4 vCPUs. COMP-06 stays blocked until performance,
exact settlement and sustained qualification all pass.

All 12 isolated executions ran sequentially; 11 passed.

| Firmware | vCPUs | Run 1 | Run 2 |
|---|---:|---|---|
| SeaBIOS | 1 | Pass | Pass |
| SeaBIOS | 2 | Pass | Pass |
| SeaBIOS | 4 | Pass | Fail: overlap resize |
| Q35 OVMF | 1 | Pass | Pass |
| Q35 OVMF | 2 | Pass | Pass |
| Q35 OVMF | 4 | Pass | Pass |

The 16 passing representative and matrix runs reconciled 49,966 frame
tickets and reached S5. Each successful run had zero frame failures.

The second SeaBIOS 4-vCPU run reached checkpoint 2,000 but stopped at
the secondary window's overlap resize. At the 420×265 target, the last
accepted geometry was 420×280; the host last observed the cursor at
(897, 525) for target (897, 526). The record contains no ACQUIRE timeout
or failed frame before the stop. This is a geometry/input gate failure;
the trace does not establish where the motion or commit was delayed. It
did not reach final settlement or orderly shutdown, and counts as a
failed matrix execution.
