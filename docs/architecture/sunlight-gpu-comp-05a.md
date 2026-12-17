# SUNLIGHT-GPU-COMP-05A — dynamic resize qualification

**PARTIAL. COMP-06 is not ready.** Evidence root: target/comp05a. No change
to the transport, 500 ms deadlines, compositor ownership or GPU lifetime.

## Historical reconstruction

The independent audit reads command.json, checks.jsonl, serial.log, result.json
and gpu.trace under target/comp05. All nine commands reference guest.iso
(SHA-256 455f40d3bb4eab2dab976078ea12adf642a60ab455ca59b25c09a848d6d6af59
as retained; no contemporaneous attestation of source revision). They predate
the final coalescing extraction. B = SeaBIOS, O = Q35 OVMF. Each row reached
400/800/1200/1600/2000, closed window 2, reopened 3 at 320², animated,
closed 3 and last reported ACPI S5 write. No subsequent request is recorded.
Each started at 320² and visited 160×120, 240², 320², 480×320, 320×480,
640×480, 800×600, 960×540, 513×377. The JSON includes all intermediate
trace dimensions and counts. Resize columns are window 2 requested/committed;
window 3 had zero resize requests. Context count equals destroy, fenced
readback and backing detach count; resource unrefs are four per context.
No traced cube GPU operation remained outstanding at shutdown. Historical
service queues and mapping balances were not directly sampled.

| Run | FW/CPU | Delivered 2 + 3 | Resize | Contexts | Unrefs | Result |
|---|---|---:|---:|---:|---:|---|
| bios1 | B1 | 2977 + 34 | 108/104 | 3011 | 12044 | PASS |
| bios2b | B2 | 2971 + 64 | 113/111 | 3035 | 12140 | FAIL dimension gate |
| bios2c | B2 | 3037 + 61 | 114/112 | 3098 | 12392 | PASS |
| bios4b | B4 | 3086 + 39 | 107/101 | 3126 | 12504 | FAIL guest timeout |
| bios4c | B4 | 3007 + 77 | 105/104 | 3084 | 12336 | PASS |
| ovmf1 | O1 | 2773 + 54 | 95/95 | 2827 | 11308 | PASS |
| ovmf2 | O2 | 2883 + 38 | 113/112 | 2921 | 11684 | PASS |
| ovmf2b | O2 | 2985 + 62 | 112/112 | 3047 | 12188 | PASS |
| ovmf4 | O4 | 3002 + 66 | 98/98 | 3068 | 12272 | PASS |

**bios2b:** generation 111, handle 112, sequence 881 committed 513×377.
The very next frame committed 513×376 (gen 112, handle 113). The trace
has exactly one 513×377 frame. The harness latched a transient position;
motion in its fixed crop cannot prove ongoing target dimensions. The strict
>1 trace assertion correctly rejected it after shutdown. All deliveries
matched, no guest failure recorded. The origin of that extra pixel of
movement is unknown; no environmental failure established.

**bios4b:** epoch 94, handle 104 already delivered 30 frames on the new
window. Sequence 31 got Submitted but ACQUIRE returned Ipc(Timeout);
500 is the configured budget, 1110 ms the whole frame. Zero-based cube
block 3116 (3086 + 30) has readback, fence and teardown but lacks the
following scanout transfer before the next cube. It is the only such
block. Thus GPU work eventually settled; the trace cannot date settlement
relative to expiry. No matching service reply error or draw fault is logged.
Sequence 32 committed replacement 105, then delivery continued through
40. This is one failed delivery, not a failure to open. The independent
unmodified replay (replay/, SeaBIOS 4) passed 2812 + 65 deliveries.
Historical ACQUIRE: **UNRESOLVED / NOT_REPRODUCED** on that replay.
COMP-04B run 05 independently remains **UNRESOLVED / NOT_REPRODUCED**.

## ACQUIRE and retirement

Display's cube.rs opens via nameserver, HELLO (process incarnation as epoch),
CREATE (fresh monotonic handle within epoch), QUERY (Created → Ready)
and BIND_CUBE (one service SHM staging view, size-checked client mapping).
The GPU service authenticates Display's badge and incarnation for bind,
render and acquire, then checks owner, epoch and handle. Capacity is 32
records, eight per owner. A window generation belongs to Display, not to
the service. Display writes the transform and sends a strictly increasing
sequence. RENDER accepts a bound nonbusy record → Submitted. Only after
successful IPC reply does the single service thread mark InFlight, snapshot
the transform and synchronously execute draw_sized. Selector 5, VirtIO
submission, fenced transfer to backing, teardown and copy must return before
Completed. Draw error logs the exact code and sets Cancelled.

ACQUIRE is an ordinary synchronous call. It waits for the server to get
back to receive and reply, **not** for a buffer allocator or a polling
loop inside ACQUIRE. Dispatch immediately returns FRAME_READY only for
bound Completed and exact sequence; otherwise it returns an error. A
Completed frame remains readable until overwritten or retired. Display
validates four words, version, epoch, label, handle and sequence before
copying. A candidate replaces the front only after success. Failure keeps
the old front and schedules the existing reconnect. RENDER and ACQUIRE
each have their own deadline. Kernel ipc/mod.rs associates the ordinary
reply with PID, incarnation, endpoint and pending call generation. Expiry
invalidates publication; a late reply cannot complete a new call. The
kernel generation is not a wire field.

Window closure releases the front. Stream drop requests DESTROY then
releases its mapping; slot removal drops the service view. Owner death
is reaped on receive or the 250 ms wakeup. CANCEL cannot interrupt a
running synchronous draw. Unsettled DMA must not be recycled. A successful
destroy prevents slot aliasing; repeated device IDs 1 and 4–7 are transient
GPU names, not surface identities. An old draw can delay the shared server,
and failed DESTROY can leave a slot charged to still-live Display. Neither
is established in bios4b. The application cannot process another ordinary
close event inside its own blocking frame call.

## Bounded observations

gpu-comp-test only: ACQ05A samples first frame and sparse failures before
candidate drop. start is frame start, acquire is immediately before the
call (None if never attempted), end is caller return. COMP05A samples
first ACQUIRE, DESTROY, error and slow paths, capped at 1024 per instance.
Key is epoch/handle/frame plus operation (4670222 acquire, 4670210 destroy);
client is PID/incarnation. rx is after receive, reply before reply syscall,
end after return. draw is last handle/sequence/start/end, so match it
before attributing work. slots = free records, bound staging records,
Submitted or InFlight records. Times are guest monotonic milliseconds,
observed in 10 ms steps, not sub-tick measurements. Host check times use
a separate monotonic clock. A slow draw, failed reply, late client return
and missing RFB observation have different evidence. Missing rx cannot
distinguish an unqueued syscall from removal on expiry or an unsampled
request. No claim of kernel queue depth or exact scheduler delay follows
from these samples.

## New native observations

The single-threaded server can spend longer than a client deadline
outside receive. In ovmf4-1 window 2, sequence 1455, handle 129, the
caller entered ACQUIRE at 101660 and returned Timeout at 102160 ms.
For 1460 on replacement 130 the interval was 108210–109280. Neither
has a corresponding sampled receive. Nearby draw intervals were
98330–98840 (1454), 103100–103640 (1456), and 104760–106370 (1458).
These are wall intervals around draw, including potential descheduling,
not GPU execution measurements. Both lost deliveries correspond to
additional traced contexts; 3580 settled versus 3578 deliveries. These
were active first-window failures. They do not reproduce the historical
reopen sequence. In ovmf2-1, RENDER 1511 expired before ACQUIRE was
attempted. Production also timed out during resize (prodgl, sequence
985). The matrix ran up to three guests concurrently with independent
checks on the same host. Load is a confounder, not a demonstrated cause.

Kernel ipc/mod.rs returns Ok even for an invalidated target or a deadline
expired at reply publication. A successful server syscall alone cannot
prove delivery. No change to IPC or scheduling is justified by these
samples. No deterministic defect in ownership, generation reuse, or
fence handling was established. Preserve the original budgets.

## Other gates and settlement

- 351 host checks passed: 114 Display, 190 IPC, 33 VirtIO, two service,
  twelve visual. host.log records an initial invalid combined invocation
  (no_std service binary plus host panic handler); use --lib separately
  for the service. See final_core.log, final_service.log, visual.log,
  overlap.log. Native lifecycle passed isolation, cancellation, cleanup,
  restart and stale epoch rejection. This gate stops after markers.
- focus/ PASS: 101 successive secondary windows over one continuously
  animated primary, 100 close→reopen transitions, unique service handles,
  at least five presented frames per secondary. 2043 primary plus 1184
  secondary deliveries = 3227 contexts, 12908 unrefs, S5. From one bound
  view to two then one after each secondary, final 32 free/0 bound/0 busy.
  Registration probes and persistent scanout are outside cube accounting.
  A resized window closes and reopens at default size in bios4-1.
  Direct creation at a different requested resolution is unsupported.
- fault_bios passed the four existing probes including service exit after
  settled draw, epoch 94 → 100, new acquisition and pending resize close.
  faults/ (OVMF) missed the first pending marker. Submitted does not prove
  simultaneous GPU execution or readback: those two exact races and rapid
  alternating resize plus repeated reopening remain NOT_RUN.
- The shipped cube uses CompactClose, with no minimize/maximize buttons.
  controls.iso is a separate test build with only its decoration changed
  to Normal, restored in source after packaging. controls/ failed before
  input (missing harness close_target). controls2/ used real titlebar
  clicks: three 320² ↔ 1278×731 transitions with RFB motion, clear and
  top-face checks. Minimize stopped fences at 758. Alt+Tab did not restore
  motion: WindowSwitch::eligible excludes minimized windows. close_states/
  passed close while minimized and close while maximized, 34 + 37 frames
  and final empty slots. These fixture checks do not certify stock controls,
  every clip edge, focus after unminimize, or a resize after restoration.
- Legacy Calculator overlap: SeaBIOS stopped on pointer target 601,238.
  OVMF exercised visual stages but rejected RENDER timeout 824. Neither
  counts as full PASS. Default-feature production build and 2D desktop
  reached S5, with one compositor registration and no peer/diagnostic
  markers. Production VirGL booted and drew, then failed as above and
  missed 420×265. Production qualification remains PARTIAL. No new
  capabilities or endpoints. kernel/build.rs enables the peer and service,
  supervisor and Display test features only under gpu-comp-test.
- Slots describe service ownership, not physical allocations. Trace attach,
  detach and unref reconcile transient objects independently of Display.
  A resize can have two generations live until publish and old DESTROY;
  slots return to one bound after replacement, two with concurrent windows,
  and zero after successful final close. No global SHM, retired generation,
  pending IPC or reply census was available. A terminated harness with
  open windows is incomplete evidence, not a measured leak.

## Predeclared sustained matrix — 5/12 PASS

plan.json records the commands before launch. Each used test.iso,
--sustained --overlap, the original five checkpoints, and the original
240 s observation and 6.4 s drag budgets. Eleven reached 2000. No
replacement attempts. Values on PASS are delivered frames.

| Configuration | Attempt 1 | Attempt 2 |
|---|---|---|
| SeaBIOS 1 | FAIL missed 960×540 before sustain | FAIL missed secondary 420×265 |
| SeaBIOS 2 | FAIL missed secondary 420×265 | FAIL secondary ended at 420×253 |
| SeaBIOS 4 | PASS 3893 | PASS 3487 |
| Q35 OVMF 1 | FAIL only one 640×480 frame despite S5 | PASS 3141 |
| Q35 OVMF 2 | FAIL RENDER timeout then missed 420×265 | PASS 3325 |
| Q35 OVMF 4 | FAIL two ACQUIRE timeouts despite S5 | PASS 3273 |

Passing runs reconcile 17,119 deliveries, contexts, fences, backing
detaches and destroys, 68,476 unrefs and zero final occupied slots.
For each failure see result.json and serial.log; snapshots.json extracts
surrounding events where the guest logged a failure. The aggregate
summary.json includes all attempts and retained ISO hashes. Counts of
zero deliveries in interrupted runs without close totals mean unobserved,
not zero rendering. The next investigation needs per-call kernel expiry
and dequeue correlation plus draw phase timestamps. Keep resource reuse
closed until deadlines, input targeting and settlement are qualified.
