# SUNLIGHT-GPU-COMP-05B — ACQUIRE deadline attribution

**PARTIAL. COMP-06 remains closed.** Evidence in target/comp05b. The new
native failures include a request still queued during GPU setup and others
queued after GPU work had already returned. Increasing a timeout or changing
buffer allocation would not establish progress. No production correction.

## COMP-05A reconstruction

Read both prior reports and summaries; independently re-counted cube blocks,
ordered markers, close totals and serial events using analyze.py. All twelve
commands use the same retained gpu-comp-test image A, SHA-256
20763291e100c56eb85fabad78e55c3e73ddf445b2cd079302e40d840c7f0ad0.
This identifies bytes, not a source commit. B = SeaBIOS, O = Q35 OVMF;
number before dash is vCPUs. Identity is window:generation/handle/sequence,
epoch 94. For closed runs the final delivery is inferred from uninterrupted
window 4 totals starting at 1. For interrupted runs **?** means last delivery
unknown; + gives a confirmed commit or successful first acquisition, not an
inferred last delivery. GPU = contexts/destroys (single count if equal);
slots = last sampled bound, not census. S = final empty service sample and S5,
X = interrupted, IPC outstanding unknown. No historical kernel queue snapshots.

|Run/build|Last checkpoint|Last delivery or evidence|GPU|Slots/end|Operation, IPC and classification|
|---|---:|---|---:|---|---|
|B1-1 A|none|? +2:107/108/822|822|1 X|960×540 missed, pointer +1 x; no logged frame failure|
|B1-2 A|2000|? +3:1/133/1|3373|2 X|420×265 missed, pointer at target, no secondary commit; no IPC fault seen|
|B2-1 A|2000|? +3:1/120/1|3774|2 X|420×265 missed, y +42, no secondary commit; no IPC fault seen|
|B2-2 A|2000|? +3:17/133/224|3561|2 X|420×253 committed, y −12; no IPC fault seen|
|B4-1 A|2000|4:1/122/69|3893|0 S|PASS|
|B4-2 A|2000|4:1/126/63|3487|0 S|PASS|
|O1-1 A|2000|4:1/116/39|3266|0 S|only one 640×480; strict trace gate, no IPC fault|
|O1-2 A|2000|4:1/120/54|3141|0 S|PASS|
|O2-1 A|2000|? +3:1/100/1|3481/3480|2 X|RENDER timeout 2:97/98/1511 before ACQUIRE; recovered 99/1512; secondary target missed|
|O2-2 A|2000|4:1/128/63|3325|0 S|PASS|
|O4-1 A|2000|4:1/139/67|3580|0 S|ACQUIRE timeouts 2:128/129/1455 and 2:128/130/1460; recovered 130/1456 and 131/1461|
|O4-2 A|2000|4:1/113/59|3273|0 S|PASS|

B1-2, B2-1 and B2-2 end without the last 2D transfer in the cube
block. O2-1 ends before unref 7. Neither truncation proves a leak.
O4-1 delivered 3578; zero-based block 1454 lacks a subsequent scanout
transfer within the block. Do not assign a second missing flush by arithmetic.
The two client intervals were 101660–102160 and 108210–109280 ms. Neither
has an exact receive sample; drawing adjacent frames for >500 ms does not
date either failure. O2-1 RENDER took 106160–106670 ms. Historical screenshots
(historical.png contact sheet) include an initially black secondary in B2-1;
a saved RFB frame need not coincide with expiry. Smallest observed misses:
B1 for targeting, O1 for trace count, O2 for RENDER and O4 for ACQUIRE in
05A. No repeatability inferred from one observation. Original COMP-05
bios4b reopen 94/104/31 and COMP-04B run 05 remain independently unresolved.

## Live path and dependencies

1. services/sunlight-display/src/cube.rs:300 observes geometry, prepares any
   candidate, writes its transform, serializes deliver (:95) RENDER then
   ACQUIRE. Stream::call (:112) uses ipc/src/gpu_comp.rs:64 four words
   version/epoch/handle/sequence, no caps attached. Each call has 500 ms.
   ipc/src/lib.rs:5165 checks addition, arms once then retries WouldBlock
   with process_yield. It does not rearm. Other errors map directly (including
   QueueFull, Timeout, Cancelled, PeerClosed). No implicit frame replay.
2. kernel/src/arch/x86_64/syscall.rs:3075 rounds absolute ms up to ticks;
   :1806 validates and first consumes any terminal result. Otherwise scheduler
   → capability broker → endpoint shard protects resolution and enqueue
   (kernel/src/ipc/mod.rs:1319, :538). Pre-expired calls fail before enqueue.
   PID/incarnation/generation identifies one pending request. FIFO capacity 64;
   enqueue also registers a reply waiter. Caller leaves ready queues; matching
   blocked receiver wakes and rescheduling is requested. No lock spans the RPC.
3. services/sunlight-gpu-comp/src/main.rs:22 receives with 250 ms idle
   deadline (kernel/src/ipc/mod.rs:1749 pop, set exclusive reply target or
   block). Reap checks live incarnations, display_caller checks badge and
   identity. services/sunlight-gpu-comp/src/lib.rs:60 checks envelope, epoch,
   owner and handle. RENDER requires bound, nonbusy and increasing sequence.
   After Submitted reply the same thread runs render (:205) InFlight →
   snapshot → draw_sized (ipc/src/gpu_3d/cube.rs) → Completed or Cancelled.
4. kernel/src/arch/x86_64/syscall.rs:16288 checks layout, copies constants,
   encodes, takes PMM for contiguous pages, releases it, clears backing,
   takes GPU_DEVICE. sunlight-virtio/src/gpu/probe.rs:190 synchronously
   creates context and four objects, attaches backing, submits, waits for
   fenced TRANSFER_FROM_HOST_3D, validates response (:26), reverses attachments,
   unrefs and destroys. gpu.rs:961 polls used ring up to 10 million iterations
   per control operation. No scheduler yield in that loop. Device lock drops
   before user copy and PMM release. Unsettled DMA is withheld; timeout
   retires device. GPU success alone does not mean server receipt.
5. ACQUIRE (:155) is an immediate predicate on bound Completed and exact
   sequence. No buffer wait, lock or independent progress worker. FRAME_READY
   or ERROR returns via ipc_reply_result. Kernel ipc/mod.rs:923 checks matching
   live identity and deadline before publishing. finish_call clears pending
   and deadline and wake_terminal (:1253) makes caller eligible. Expiry
   (:2281) removes queue and waiter and terminates that generation. Late reply
   may return server Ok without publication. Client consumes once (:1076),
   validates fault before success handle, label, epoch and sequence (:63),
   then copies and replaces front only on success. Failure retains the old
   front; existing reconnect uses a fresh handle after 250 ms. Drop (:165)
   requests DESTROY and unmaps. CANCEL, DISCONNECT, reap and resize cannot
   interrupt synchronous draw. Display serializes both windows.

Dependency: Display → exact IPC terminal outcome → server dequeue → same
server returning from RENDER → device commands → fenced readback → teardown
→ copy/free → receive. Timer expiry is independent of successful dequeue.
No release by another window is required. No circular wait identified.

## Timing experiment and causal limits

target/comp05b/probes.patch is the exact qualification overlay (git apply
--check verified against the restored tree); test.iso includes it. Source
locations in the IPC section refer to that build. Build with cargo build
--locked -p sunlight-kernel --features gpu-comp-test, then tools/make_hybrid_iso.sh
target/x86_64-unknown-none/debug/sunlight-kernel and a fresh output path.
The default production build omits these probes. hold.patch is an additional
apply_patch fixture only for hold.iso. Both overlays were removed after capture.

Single outstanding Display sample, matched on PID/incarnation/call generation,
wire key and op recorded. GPU marks rely on the sole synchronous renderer;
reset at RENDER enqueue. One fixed snapshot at consumption, no per-frame
printing: every 64th sequence starting at 1, slow (≥35 ticks enqueued) or
terminal error. Serial extraction itself can perturb subsequent progress,
especially under scheduler lock. samples.json gives raw ticks. snapshots.json
per run includes failure context. T0 directly available on ACQ05A records,
otherwise deadline minus 50 ticks estimates arm time. T1/T2 enqueue under
lock (not exact unlock), T3 pop, T4/T5 dispatch and observation not individually
timed; bounded by pop and reply on success. T6 publication check, T7 terminal
wake path, T8 kernel consumption (user return can be later). Server state
only at consumption. Zero marks are absent. GPU array = selector entry,
device acquired, before submit, before fenced transfer, transfer returned,
cleanup returned, after copy/free path. No independent host fence interrupt
time. No inferences about order within one tick. kernel/src/timekeeping.rs
uses BSP calibrated elapsed time at 100 Hz; delayed updates can jump more
than one tick. QEMU trace has ordering but no shared timestamps. Host
monotonic observation times are separate.

|Run / call generation|Key (epoch 94)|Queue / deadline / wake / consume ticks|Last progress by consumption|
|---|---|---|---|
|diag 6421|107/15|14008 / 14058 / 14059 / 14076|fenced transfer returned 14021, cleanup 14041, copy/free end 14075; deadline inside final interval|
|diag 6423 RENDER|106/2846|14121 / 14171 / 14176 / 14176|no receive, no draw, server Ready at consumption|
|diag 6434|108/2847|14358 / 14408 / 14537 / 14537|GPU marks all 14358; no receive, server BlockedOnIpc at consumption|
|diag 6442|109/16|14560 / 14610 / 14630 / 14630|39 ticks before submit, final mark 14599, server Ready|
|bios1-1 715|17/298|5744 / 5794 / 5846 / 5848|GPU end 5388 even before arm; server BlockedOnIpc at consumption|
|ovmf4-1 5434|106/2375|10985 / 11035 / 11069 / 11070|device acquired 10985, submit not reached, server Running; recovered 107/2376|
|hold 276|2/129|2585 / 2635 / 2635 / 2635|completed GPU path 2584, deliberate service hold|

All these calls enqueued at depth one, with no pop or publication observed
before expiry. Thus there was no pending successful reply and the entire
budget elapsed before dequeue. Timeout woke the client; a later wake sample
does not extend the contract. No intervening destruction or cancellation
identified. Successful RENDER acceptance establishes binding and owner at
submission, not a second ACQUIRE validation. No free-buffer predicate or
resource release could service these requests. The receiver must execute
receive again. For diag 6421 and O4 5434 it was still within the draw path
at the nominal deadline. For completed GPU marks the gap can include
service dispatch, scheduling and interrupt delays. No evidence identifies
a specific scheduler bug or CPU time spent continuously executing a command.
diag also had a bind Mapping error. Candidate failures must be keyed from
ACQ05A, not the retained front in the outer error line.

**Controlled contrast.** SeaBIOS 1 vCPU, fixed 320², one Display window,
PYTHONPATH=tools python3 target/comp05b/experiment.py hold (fresh output
required). Only the service's post-render availability was varied by yielding
until 100 ms at sequence 65 and 600 ms at 129. Both completed GPU work.
At 65 generation 146 queued 2204, popped and delivered 2218. At 129 the
request expired exactly at 50 ticks. New handle 3 committed 130, 146/147
delivered, empty slots and S5. This is a positive reproduction test, not a
clean rendering PASS. It proves delayed receipt suffices even with settled
GPU work. It does not explain why native progress stalls for seconds.
Display host regression failed_acquire_does_not_replay_submitted_frame
checks the real delivery function for Timeout, Cancelled, PeerClosed and
QueueFull. No pre-fix failing host assertion: these paths already propagate
errors. The native fixture, not a host scheduler mock, exercises expiry.

|Hypothesis|Verdict for measured cases|Basis|
|---|---|---|
|A IPC head-of-line|CONFIRMED|single handler unavailable during preceding draw; no FIFO backlog needed|
|B fence completion|REJECTED as common cause|one expired before submission, others after transfer|
|C readback/teardown|INCONCLUSIVE as sole cause|6421 includes 12 transfer and 20 teardown ticks, then 34 copy/free ticks; no isolated device latency|
|D exhaustion|REJECTED|depth one, no allocator in ACQUIRE|
|E missing release|REJECTED as prerequisite|no slot release needed for dispatch|
|F lost wakeup|INCONCLUSIVE|no scheduler transition history across the full wait|
|G dispatch latency|INCONCLUSIVE|Ready at observation does not measure runnable duration|
|H stale generation|REJECTED for queued failures|never reached lookup|
|I reply correlation|REJECTED for queued failures|no dequeue, no reply to correlate|
|J harness interference|INCONCLUSIVE|isolated replay passed, concurrent guests and builds confounded, no paired host scheduling trace|
|K clock error|INCONCLUSIVE|50 ticks budget intact; delayed sampling versus vCPU pauses not isolated|

No production change, no post-fix series or five-pass claim. Preserve
the original deadline and use a subsequent synchronized host vCPU run-state
trace plus guest scheduler and interrupt transitions to split the remaining
unobserved intervals.

## Qualification

All attempts under target/comp05b; matrix.py recreated the original plan
with three workers, unchanged guest deadlines and original harness. Other
runs and builds overlapped, including diag during its secondary stage;
this is not a controlled host load comparison. replay used retained A
on O4 and passed 3154 deliveries. diag on O4 reached 2000, then failed
as above (3260 delivered / 3263 contexts, S5). No failed run was replaced.

|FW/CPU|Attempt 1|Attempt 2|
|---|---|---|
|B1|2000, ACQUIRE 298, S5 FAIL|2000, pointer missed 898,526 FAIL|
|B2|no checkpoint, missed 160×120 FAIL|2000, pointer missed 898,526 FAIL|
|B4|no checkpoint, missed 640×480 FAIL|2000, missed 420×265 FAIL|
|O1|session switch timeout FAIL|PASS 3177|
|O2|PASS 3258|PASS 3495|
|O4|2000, ACQUIRE 2375, S5 FAIL|PASS 3387|

9/12 reached 2000, **4/12 PASS**. Passing runs: 13,317 deliveries,
matching destroys, fenced transfers, detaches, 53,268 unrefs and empty
slots. B2-2 and B4-1 cut off with one unmatched context each. See
summary.json for counts and terminal reasons. Legacy Calculator overlap
passed both firmware paths (2553 and 2493 deliveries). focus passed
101 secondary windows / 100 reopen transitions, 3328 deliveries and
destroyed contexts, 13312 unrefs, empty slots, S5. lifecycle passed
isolation, cancellation and supervisor restart. faults passed allocation
refusal, disconnect, supervised exit after draw, pending close. The latter
two harnesses stop at markers. No proof of physical interruption of DMA,
or of independent simultaneous processing by the two windows.

352 host checks including the new regression: Display 115, IPC 190,
VirtIO 33, service 2, visual 12. Additional doctests excluded. See
display.log, core.log, service.log, visual.log and overlap.log.

## Successful periodic matrix samples

514 ACQUIRE successes (sequence mod 64 = 1), guest ms, nearest-rank tails.
Failures and threshold-only samples excluded. Not an unbiased full population.
Zero means no observed tick change. Delivery includes client scheduling.

|Interval|Median|p95|p99|max|
|---|---:|---:|---:|---:|
|Arm estimate → consumption|0|20|80|170|
|Enqueue → pop|0|20|40|100|
|Pop → publish check|0|0|0|10|
|Publish check → consume|0|10|50|70|
|Submit command|0|0|10|10|
|Fenced readback|0|10|10|20|
|Device teardown|0|10|10|10|
|Copy and release path|0|0|0|10|

No separate fence-only latency or exact retired-generation lifetime.
One synchronous renderer, four transient objects per normal draw. Slot
samples exclude persistent scanout and registration probes. Final 32/0/0
means no remaining service record, binding or busy frame at that sample.
Trace detach does not prove allocator return. No global census of SHM
mappings, physical backing, pending IPC/replies, retired generations or
residency. No guest-wide settlement claim.

Maximum reported window estimate across available matrix close totals:
10,649,600 bytes (page-rounded model, not measured peak residency).
Default-feature production build and packaging passed. prod2d reached the
desktop and S5; prodgl passed resize, overlap, close/reopen and S5 with
1111 deliveries. This separate production run did not use --sustained.
close_states on the retained COMP-05A Normal-decoration fixture passed.
controls3 restored three maximizations then stopped at 715 fences when
minimized. Alt+Tab did not restore motion. This fixture is distinct from
stock CompactClose; unminimize remains unqualified. All runs retained.
