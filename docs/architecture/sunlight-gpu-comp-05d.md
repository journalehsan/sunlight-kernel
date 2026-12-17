# SUNLIGHT-GPU-COMP-05D — natural progress and settlement

**PARTIAL. COMP-06 blocked.** No production change. The original 500 ms
ACQUIRE deadline and the 2,000-checkpoint native gate remain in force.

## Protocol and historical boundary

Evidence lives under `target/comp05d/`. See plan.json, supplement.json,
matrix.log, extra.log and summary.json. O4, B1 and B4 were selected for
05B O4 (including diag), 05B B1 and original 05 bios4b respectively.
05A O2 RENDER is not ACQUIRE. Of seven 05B expiries reconstructed in
05C, one was deliberately held and one was RENDER. Neither 05C control
identifies the spontaneous cause. 05B used up to three guests concurrently;
05C matrix1 ran alone. No matched historical host run-queue or graphics
measurements exist. Retained historical diagnostics are separate from 05D.

The first three guest launches were aborted before workload entry. The
collector intercepted its own QEMU version query recursively, causing
extra host load and competing file opens. Their logs, empty/partial
streams and invalid version-process provenance are retained. Use their
command.json for requested topology; actual acceleration and rendering
are unverified on those attempts. The corrected collector requires
`-cdrom`. Three supplemental starts were declared separately. Never count
the aborted attempts as passes. Up to three guests ran concurrently;
builds and host checks also overlapped some runs. No deliberate VM stop,
yield loop, deadline edit or fault probe in sustained runs.

## Reproduction and provenance

Base 4c3440bfa plus the existing dirty COMP work. The normal tree includes
the 05A test feature, bounded client/service logging, lifecycle peer and
explicitly armed failure paths. It has no 05C rings. Apply only
`git apply target/comp05d/trace.patch` to that tree, build
`cargo build --locked -p sunlight-kernel --features gpu-comp-test`,
then package with `tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel target/comp05d/test.iso`
in a fresh evidence location. Reverse the patch and omit the feature
for production. The working tree was restored before the production
build. Do not apply hold.patch. See test.sha256 and production.sha256
for ISO, kernel and both embedded ELF identities. Kernel dev opt 1,
embedded services release opt 3. run.py uses the existing resize gate,
physical pointer events, overlap, motion, close/reopen and S5 checks.
Use a fresh directory with the scripts and manifests to avoid overwrites.

Per guest: command.json, provenance.json, serial.log, qemu.log, gpu.trace
where enabled, screenshots, result and host.jsonl. CPU n/KVM thread names
verify actual acceleration. EGL renderD128 + changing i915 DRM render
engine counters in QEMU fdinfo corroborate hardware activity, not GPU
time for individual commands. Host affinity and ancestor cpu.max are
recorded; empty means unavailable. CPU stat, PSI memory, load and engine
samples every tenth poll. Process utime/stime are clock ticks, thread
schedstat runtime and run-queue delay are ns. Sampling targets 10 ms;
use measured sample_interval and host-summary.json. A stalled observer
can miss activity. Guest serial logs give calibrated TSC and periodic
100 Hz LAPIC (10 ms deadline ticks). alignment.jsonl associates CPU,
published head, guest ns and tick with host poll start/end; publication
precedes observation, possibly by an idle interval. This is not a
simultaneous clock read. No attribution from a guest gap alone.

## Trace semantics

Four 8,192-row overwrite rings, 64 bytes/record plus aligned header:
2,097,408 bytes plus 8-byte server selector. Sequence reserved by atomic
increment, published last. cpuN.bin contains eight little-endian u64s
as in 05C. analyze.py checks continuity including prefixes; unobserved
exit tails remain possible. Each event adds clock/tick reads, CPU
selection, atomic reservation and stores; syscall entry takes an extra
timestamp. Host polling, file writes, GPU tracing and serial logging
also cost time. No paired calibration of incremental execution cost;
do not subtract guessed overhead or infer production latency.

Kinds 1/2/12/43 identify Display calls through the whole protocol
(generation, absolute deadline, FIFO depth, operation, handle, sequence,
PID/incarnation, endpoint and epoch). Enqueue stamp immediately follows
successful insertion under lock. 4 is the receive check, 5 the dequeue,
6 blocking, 8 expiry, 9 terminal consumption, 41/42 reply attempt and
waiter removal, 44 timeout withdrawal. 13–18 track wake, insertion,
selection, switch path and syscall boundaries. 20–22 bracket timer work.
30–40 bracket drawing including DMA base/page count at 38 and release
path plus settled/result flags at 36. 50–53 identify published owner
mapping, peer mapping, verified unmap and final reclaim return by token,
PID and size. No capability data copied into the report.

dispatch.jsonl records CPU, [selection ns, server, last popped generation,
progress ordinal, last known depth, observed syscall], departure ns,
operation, ordinal, depth, preserve-turn and running flags. Ordinal
advances on pop, reply and GPU marks. Depth is last observed, not a
fresh locked census. Selection to switch-out is elapsed residency, not
actual thread CPU time. A receive block, yield entry or draw stage is
direct evidence; syscall return, uninterrupted user execution, immediate
preemption and exact deschedule reason cannot all be recovered. Inter-
receive includes idle blocking. No assertion that dispatch proves work.
Per-run analysis.json arrays are [n, median, p95, p99, maximum] ns,
nearest rank; small samples do not establish stable tails.

## Ownership and quiescence

Display creates an SHM front, replaces it on dimension change, advances
the window generation and releases the old token. Stream drop sends
DESTROY and unmaps staging. The service owns the other staging mapping,
handle and synchronous draw. Exit cleanup uses the same checked unmap
path. Last-view reclaim frees frames and drops the quota receipt. The
kernel separately frees contiguous DMA pages only after the driver
settles. Each serialized context reuses ID 1 and resources 4–7. Match
within each draw, including attachments, fenced readback, unrefs and
context destruction. Device command completion plus guest release is
observable; host allocator internals are not.

resources.json gives event snapshots, reconciliation.json gives
[start, created, released, end] and per-token histories. Check terminal
IPC consumption, queue and waiter withdrawal, empty handles and DMA,
matched fences, unchanged desktop mapping identities and zero transient
backing after final close. S5 is independent. Never infer cleanup from
a killed VM. Initial state is before the first tracked Display operation;
logical close can precede last unmap. Creation, active draw, replacement,
concurrent replacement, close, reopen and final state are event boundaries.
Restart belongs to the separate fault workload. No added settling sleep.
A token's owner and size are measured; assignment of Display allocations
to window generations uses serialized commit order and is not an explicit
token-to-window field. Probe 1 rejects before front allocation, not an
allocator-internal partial failure. Global failed reservations, direct
quota totals and every process-exit IPC waiter are not covered by the
published-object ledger.

## Results and decision

21 native launches: 15 sustained attempts and six separate controls.
Original matrix 8/12 end-to-end, three incomplete collector aborts,
one unresolved geometry failure. Supplements 3/3. Across all sustained
starts: 11 complete, zero confirmed guest defects, zero independently
established environmental failures, one unresolved and three incomplete.
No replacement of failed rows. All 12 workload traces have contiguous
observed sequences. No natural expiry in 37,680 ACQUIREs, including
17,483 in the priority configurations. Historical cause remains unknown.

|Topology|Original 1|Original 2|Supplement|ACQUIRE counts in workload order|
|---|---|---|---|---|
|SeaBIOS 1|abort|geometry|PASS|816, 3206|
|SeaBIOS 2|PASS|PASS|—|3619, 3426|
|SeaBIOS 4|abort|PASS|PASS|3333, 3465|
|Q35 OVMF 1|PASS|PASS|—|3168, 3158|
|Q35 OVMF 2|PASS|PASS|—|3468, 3358|
|Q35 OVMF 4|abort|PASS|PASS|3273, 3390|

B1-2 last committed 955×541, pointer (1068,652) versus (1073,651)
at the 960×540 gate. Its queue median/p95/p99/max in ms were
0.652/11.606/59.084/86.825 versus B1-3 0.390/10.120/49.393/88.957.
The failed run ended with an open window and seven versus five SHM
objects. No evidence of an ACQUIRE defect or a persistent leak there.
No natural timeout pair exists for earliest-divergence attribution.
B4-2's 1039.353 ms receive-check gap (150435426436–151474779638 ns)
contained no new tracked enqueue. A long receive interval alone does
not identify starvation. A–F unproven for historical events; G retained.

The 11 successful workloads reconciled 36,864 draws and 1,360 handles.
For example O4-2: 5 + 409 − 409 = 5 SHM objects with original mapping
identities, 115/115 handles, 7,121/7,121 calls, 3,273 contexts and
13,092 resources created and retired. No generation or DMA remainder
in the scoped ledger. All six control harnesses passed: lifecycle,
faults, production 2D/GL and both legacy overlap gates. The two legacy
ledgers flag additional mapping histories outside the simple front
model despite balanced totals. The controls do not replace sustained runs.

Faults: 31/31 SHM objects reclaimed above baseline, eight staging tokens
released, 344 draws, 725 consumed calls. Generation 651 (22/69, endpoint
33, epoch 94, handle 7, sequence u64::MAX) ended PeerClosed before
deadline, without pop. PID 38 cleanup and epoch 100 recovery support
retirement of 94/6 and 94/7. Scheduler endpoint removal drops the FIFO
and takes waiters before finish_peer_closed_calls. Thus the missing
queue/waiter pair and two handles are explained by exit, but their
individual retirement was not directly recorded. The raw reconciliation
retains those differences. Next capture remove_endpoint's exact call
IDs and retired epoch handles, plus generation-to-front identity and
reservation rollback; do not infer a leak from these differences.

352/352 established host checks and nine additional integration tests
passed. No demonstrated production defect or justified semantic fix.

|Gate|Decision|
|---|---|
|Dynamic surfaces|PARTIAL — one target missed|
|GPU rendering|PASS for completed native visual and trace gates|
|IPC progress|PASS for observed sustained calls|
|Scheduler progress|PARTIAL — no exact user CPU attribution|
|Natural timeout|NOT_REPRODUCED; historical CONTROLLED_REPRODUCTION_ONLY|
|Resource lifetime|PARTIAL — normal and recovery paths exercised|
|Exact settlement|PARTIAL — exit and incomplete-run gaps above|
|Production compatibility|PASS for tested GL/2D and legacy regressions|
|Sustained reliability|PARTIAL — original matrix not 12/12|
|COMP-06|BLOCKED|
