# SUNLIGHT-GPU-COMP-05C — pre-dequeue progress

**PARTIAL. COMP-06 blocked.** The same completed-GPU transaction can
miss its deadline despite repeated service dispatch, or because the
entire guest stops executing. Both mechanisms were induced and distinguished
on KVM. The unforced B1 replay passed. Neither control identifies what
happened on the earlier hosts. No production correction or policy change.

## Reconstruction

Read COMP-05, 05A and 05B reports, 05B summary, sample and serial evidence.
05 bios4b reopened sequence 31 and 05A O4 sequences 1455/1460 lack kernel
queue timestamps. They cannot fill the missing scheduler history. The
05A O2 RENDER failure likewise cannot be counted as an ACQUIRE.

All seven 05B DeadlineExpired rows are in target/comp05c/summary.json
with the corresponding ACQ05A client line, GPU vector and command identity.
B = SeaBIOS, O = Q35 OVMF, suffix = vCPUs. Test ISO f2055b38afce,
hold 47afccef9234 (SHA-256 prefixes, both rehashed). Server PID 38,
epoch 94; caller PID/incarnation below. No separately observed thread
IDs. Time units are 10 ms guest ticks. Arm column is the observed
client call boundary, Q is insertion, D absolute deadline, W terminal
client wake path, E consumption. Last column is state/last_run_tick
at E, not at D. All depth one, no pop or publication observed; terminal
expiry implies removal by the deadline path, not an explicit client cancel.

|Run, caller, generation|Handle/seq|Arm/Q/D/W/E|Last measured operation; server sample|
|---|---|---|---|
|bios1-1 B1 19/66 715|17/298|5744/5744/5794/5846/5848|GPU end 5388; BlockedOnIpc/5848|
|ovmf4-1 O4 22/69 5434|106/2375|10985/10985/11035/11069/11070|device acquired 10985, no submit yet; Running/10985|
|diag O4 24/71 6421|107/15|14008/14008/14058/14059/14076|transfer returned 14021, cleanup 14041, copy/free end 14075; Ready/14008|
|diag 6423 RENDER|106/2846|14121/14121/14171/14176/14176|no draw, previous final mark 14075; Ready/14121|
|diag 6434|108/2847|14358/14358/14408/14537/14537|GPU end 14358; BlockedOnIpc/14537|
|diag 6442|109/16|14560/14560/14610/14630/14630|submit through final mark 14599; Ready/14560|
|hold B1 22/69 276|2/129|2585/2585/2635/2635/2635|GPU end 2584, deliberate yield loop; Ready/2635|

These are last available marks, not proof of continuous execution. Each
historical 500 ms is 100% unclassified for CPU residency. All four logs
reach empty service slots and S5; neither proves exact per-call cleanup.
In particular B1 already spent 3.72 s between frame start and ACQUIRE.
Sampling late cannot measure wake latency.

## Execution and ordering audit (restored source)

- services/sunlight-display/src/cube.rs:95,110,149,300 serializes
  RENDER then ACQUIRE. ipc/src/lib.rs:5165 checks addition, arms once,
  yields on WouldBlock and consumes the same call. syscall.rs below is
  kernel/src/arch/x86_64/syscall.rs. :3075 rounds absolute ms up with
  saturating multiply/add (extreme values can saturate; none here).
- syscall.rs:1806 checks the terminal slot first. Under SCHEDULER,
  capability broker and endpoint shard, kernel/src/ipc/mod.rs:1299
  validates owner and deadline; :538 inserts FIFO and reply waiter.
  Caller records generation, endpoint, deadline, BlockedOnIpc and leaves
  ready queues. After shard release but still under scheduler lock,
  syscall.rs:1892 requests rescheduling and checks owner PID, state and
  endpoint before wake. No independent notification packet is required.
- ipc/src/lib.rs:5253 and syscall.rs:2994 retry receive. ipc/mod.rs:1723
  checks receive timeout before pop; :577 takes FIFO front. An empty
  check and :561 waiter registration share scheduler/shard exclusion.
  Thus a concurrent enqueue either precedes the check or sees the
  registered waiter. Spin lock release/acquisition orders shared state;
  relaxed clock reads do not publish messages. A 250 ms receive timeout
  can win before retry, requiring another service loop. A running or
  already-ready owner legitimately gets no second wake. No missed
  registration, stale owner, duplicate insertion or unrelated cancellation
  demonstrated. No exhaustive SMP interleaving test.
- kernel/src/sched/mod.rs:2409 updates burst history, marks Ready,
  removes old membership and requests rescheduling of a live owner or
  enqueues. :548 chooses least loaded allowed CPU; :825 guards queued
  and live ownership, pushes under the core lock. :1514 permits stealing.
  :1711 applies RR positive-nice admission debt and aging; :1816 lower
  nice permits priority preemption. :224 and :233 calculate burst/override
  budget. :1871 saves context, requeues runnable work, installs Running,
  ownership, address space and stack. :4471 requests rescheduling;
  syscall.rs:236 restores registers and SYSRET. Dispatch precedes actual
  user execution. sunlight-niced/src/monitor.rs:173 and shim.rs:30 can
  affect nice through syscall 83; no GPU-specific default in config.rs:94.
  Observed service dispatch nice 0, budget 1–3 ticks in matrix1.
- services/sunlight-gpu-comp/src/main.rs:21 receives, reaps via liveness
  syscalls, authenticates, dispatches and replies before synchronous
  render. lib.rs:155 requires bound Completed and matching sequence.
  No second receiver, polling of other endpoints, or wait for a free slot.
  Logical retirement and diagnostics also serialize with receive.
  syscall.rs:16288 encodes, allocates contiguous PMM pages, clears, locks
  GPU_DEVICE, calls sunlight-virtio/src/gpu/probe.rs:191, unlocks, copies
  bytes to user and frees only settled pages. No separate pixel conversion
  in ACQUIRE. GPU command polling (gpu.rs:961) is bounded but does not
  yield. Syscall entry masks interrupts; long synchronous work can delay
  local timer service. Device completion leaves CPU cleanup outstanding.
- ipc/mod.rs:923 validates reply correlation and time, :1110 and :1233
  finish/wake, :1076 consumes. :2178 cancels and :2249 expires by matching
  identity/generation, removing queued call and waiter. No lock is held
  across the round trip. A late reply cannot turn expiry into delivery.

## Trace method

Under target/comp05c, trace.patch applies to the preserved working tree
(git apply --check). Build cargo build --locked -p sunlight-kernel
--features gpu-comp-test, package with tools/make_hybrid_iso.sh and
target/x86_64-unknown-none/debug/sunlight-kernel. The hold build adds
the original target/comp05b/hold.patch. Both overlays removed after use.
No diagnostic locks, allocation or serial formatting in scheduler events.
Four fixed 8192-entry rings, 64 bytes per row, atomic sequence published
last. Only CPU 0 collected in these one-vCPU runs. Boot prints ring GPA;
run.py samples the child QEMU RAM mapping and /proc thread schedstat,
recording host monotonic ns, serial offset, threads and ring head.
events.bin is eight little-endian u64s: sequence, calibrated ns, tick,
kind, server PID and three arguments. Decode with analyze.py matrix1
hold-trace pause-1, then report.py. No internal sequence holes; prefixes
before first tracked enqueue and post-exit tails are not covered. matrix1
collector saw EOF during QEMU teardown, after S5; all 3019 calls matched.
hold-base.log records a wrapper path error before guest launch.

Kinds: 1 generation/deadline/depth, 2 label/handle/sequence, 12 caller/
incarnation/endpoint, 3 blocked/matching endpoint/queue CPU, 4 receive
check, 5 pop, 6 block, 8 expiry before cleanup, 9 consumption, 13 wake
entry, 14 insertion/core depth, 15 selection PID/nice+20/quantum, 16
switch-out, 17/18 syscall dispatch with earlier entry stamp/return path
(21 yield, 4 receive, 2 reply), 20–22 timer bookkeeping before/inside/
after scheduler lock, 30–40 GPU boundaries. failure-*.json preserves the
preceding 128 events including expiry. Sequence-level identity relies on
one Display and one synchronous renderer. No independent cancel, actual
IRET/SYSRET, precise userspace loop, individual poll, logging, reap or
destructor timing. Pop-to-pop includes idle time. Tracing adds clock reads,
CPU identification, atomic writes and host reads; no calibrated overhead
subtraction. No assumption of identical host and guest clock origins.

## Controlled executions and clocks

One attempt each, SeaBIOS 1 vCPU, 4096 MiB, QEMU 11.1.4 KVM host CPU,
virtio-vga-gl, EGL renderD128, VNC, dev opt-level 1. Host nproc 16,
load snapshot 1.07/3.40/6.10, not a reservation. Command arrays and
hashes in evidence. Sequential native runs. Each line below reached S5.

|Run / variable|Timeouts / draws|Delivered|Outcome|
|---|---:|---:|---|
|hold-1 retained 05B hold image, fixed 320²|1/139|138|65 success, 129 expired at tick 1932|
|matrix1 traced unforced resize/overlap|0/3019|3019|2000 checkpoints, animation, secondary resize, close/reopen PASS|
|hold-trace traced fixed 320², same deliberate holds|1/142|141|65 popped after 89.907 ms, 129 expired|
|pause-1 same hold image, external stop only at 65|2/139|137|65 and 129 expired; recovered 66 and 130|

Control PASS means expected errors reproduced. Compare sequence 65 across
the last two rows, not different workloads. Both use a 100 ms post-draw
yield loop at 65 and 600 ms at 129. At 65 without stop, 740 selections
preceded pop. At 129 hold-trace GPU end preceded enqueue by 146 µs;
already queued on core 0, first selection after 15.826 µs, 4309 selections
before nominal deadline, no receive before expiry. The service kept
yielding. No receiver wake was necessary. During the enqueue-to-consumption
interval 4308 yield entries and 50 timer samples occurred.

At pause-1 generation 144 GPU end preceded enqueue by 106 µs. First
selection after 15.212 µs, 70 selections through deadline. Host stopped
only this QEMU after observing enqueue and resumed it after a measured
600.186 ms stopped interval (injection.json). Records 42095–42101 show
server switch-out and insertion at depth seven, selection of PIDs 4 and
21, then 615.400 ms without guest events. Timer tick 1678 → 1739 crossed
deadline 1727. The timer expired the queued call before any further
dispatch. Measured enqueue-to-expiry 620.595 ms. Gap includes observation
and resume overhead; it is not 615 ms of scheduler competition.

interrupts.rs:486 converts TSC from calibrated origin (matrix1 ~2.496 GHz).
:1154 handles per-CPU LAPIC; BSP alone advances timekeeping.rs:71 to
elapsed ticks, otherwise fallback counts BSP callbacks. APs read shared
ticks. 100 Hz quantization means 50 ticks need not leave exactly 500 ms
after insertion. Jump on resume confirmed, not a conversion failure.
Cross-core TSC consistency and old host descheduling not measured.

## Residency estimates

Mutually exclusive proxy intervals in ms (percent), clipped at pop or
nominal deadline. Ready starts at wake/switch-out/insertion until selection;
IPC includes notification until wake entry. Kernel is observed syscall
body; return path through next entry and switch tails remain unknown.
These boundaries include probe overhead and cannot isolate every IRQ.
No separate measured userspace, GPU sleep, other service or timer wait
duration; unobserved execution stays unknown. Host gap is part of unknown,
shown separately and excluded from other columns.

|Interval|Ready|Kernel|IPC|Other unknown|Host gap|
|---|---:|---:|---:|---:|---:|
|matrix1 successes summed|3670.46 (98.84%)|9.51 (0.26%)|15.11 (0.41%)|18.61 (0.50%)|—|
|hold-trace 65|72.30 (80.4%)|4.82 (5.4%)|—|12.79 (14.2%)|—|
|hold-trace 129|417.64 (84.5%)|20.93 (4.2%)|—|55.54 (11.2%)|—|
|pause-1 65|3.99 (0.8%)|0.33 (0.07%)|—|0.87 (0.18%)|488.55 (98.95%)|
|pause-1 129|403.01 (82.8%)|22.99 (4.7%)|—|60.52 (12.4%)|—|

## Performance

Nearest-rank µs, unforced matrix1. Notify/wake is predicate to wake
entry, not full wake work. First observed syscall entry bounds actual
user return; entry to receive may include additional syscalls. Transaction
is insertion to terminal consumption, excluding client arm and final
return. Timer spans bracket lock acquisition and hold, not pure contention.
Failed controls have no pop; separate per-run distributions including
expiry and consumption in timing.json, not pooled into success tails.

|Metric|n|Median|p95|p99|max|
|---|---:|---:|---:|---:|---:|
|Queue|3019|123.37|9977.53|10060.28|35594.66|
|Notify → wake|2996|0.93|1.20|1.43|4.33|
|Wake → selection|2996|108.20|9953.28|10037.13|35578.40|
|Selection → entry|3019|5.36|7.29|163.85|11051.55|
|Entry → receive|3019|2.14|2.83|3.83|102.12|
|Transaction|3019|280.05|19971.91|20061.01|60150.85|
|Inter-pop, all ops|6603|10373.53|45930.08|72865.54|437274.31|
|Timer to lock sample|12798|0.97|1.45|1.92|178.76|
|Timer lock region|12798|10.13|18.98|400.23|715.10|
|GPU syscall work 160×120|29|5887|7979|8030|8030|
|320×320|329|5215|8019|10257|13343|
|513×377|2207|5610|8002|9394|18311|
|960×540|20|7262|10081|10358|10358|

Longest observed GPU span 18.31 ms, not proof of uninterrupted CPU
residency. Per-size allocation, clear, device wait, setup, submit,
readback, destruction, copy and free distributions in draws_ns. No
surface-size explanation for the historical half-second delay established.

## Decision and settlement

CONFIRMED: post-render service unavailability and guest-wide execution
suspension independently suffice in the controlled comparisons (the
pause test retains the shorter hold). CONTRIBUTING: serialized draw and
cleanup overlap historical O4 deadlines. REJECTED as necessary conditions:
unfinished GPU work, FIFO backlog, missing release, reply mismatch and
lost receiver wake in the induced failures. INCONCLUSIVE for spontaneous
failures: scheduler starvation, wake ordering, lock delay, non-preemptible
work, priority, host stalls and timer delivery. NOT_TESTED: policy changes,
cross-core migration traces and physical hardware. Next discrimination
requires capturing an unforced failure with all vCPU rings and host
scheduling counters, particularly during concurrent O4 load.

352/352 host checks (115 Display, 190 IPC, 33 VirtIO, 2 service, 12 visual).
No demonstrated ordering defect requiring a new production regression.
Each row has one context destroy, fenced block and backing detach per
draw, four unrefs per draw and final slots 32/0/0. No global SHM, quota,
physical backing, outstanding reply or retired-generation census. No
five-run post-fix series or fresh 12-run qualification; prior 4/12,
restart, production VirGL/2D and legacy checks remain historical. No
deadline extension, retry, priority change, commit or push. COMP-06 closed.
