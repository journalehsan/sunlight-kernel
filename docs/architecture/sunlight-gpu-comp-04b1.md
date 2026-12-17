# SUNLIGHT-GPU-COMP-04B.1 — fixed frame reliability

Investigate [04B](sunlight-gpu-comp-04b.md) run 05 before changing the
[03](sunlight-gpu-comp-03.md) transport. Preserve [04A](sunlight-gpu-comp-04a.md)
cursor and lifecycle checks. All new evidence is under target/comp04b1/.

## Reconstruction (2026-12-16)

target/comp04b/summary.json and qualification/ovmf/run-05/result.json
record FAIL, missing active title. See historical/index.json for original
file hashes, commands, result records and mtimes. Host command/result
file writes bracket OVMF 05 at 20:32:59–20:34:30 +0330, crossing BIOS
04 (20:30:53–20:33:30) then BIOS 05 (20:33:30–20:36:32). These are
automation intervals, not synchronized guest clocks. Both BIOS gates
passed. Different PID QMP sockets, output paths and separate firmware
state; no demonstrated collision. Host load history was not recorded.

1. serial.log:1089–1224 shows the intended test kill and second registration
   before desktop activation. Window 2 opened at line 1432. No subsequent
   registration or reported session termination. A, B, C, E, G passed;
   D, F, H incomplete. checks.jsonl ends with zero cursor/title restoration
   differences; pointer.jsonl ends at (106,222). failure.png and the host
   error record the missing title, not the reason for closure.
2. By the close counters and sequential code, sequences 1–1071 each had
   Submitted, matching FRAME_READY, a front copy and a redraw with successful
   flush. No separate application acceptance or scanout acknowledgement.
   The last successful SESSION_GET and its state are not logged.
3. Serial includes a separate TTY display request warning (label 3,
   100 ms), time checkpoints, then line 1607 session poll miss, 1609
   frame failed, 1611 automatic close (62510 guest ms, 18190 accumulated
   successful frame work ms, 1071 rendered and presented). Vortex still
   emitted diagnostics. No S5: Python PID 479874 terminated QEMU by SIGTERM.
   This is an internal demo ending, not evidence of Display process death.
4. Independently, all 1072 cube contexts include ordered submit, transfer,
   fence response, resource retirement and destruction. Last gpu.trace
   lines 28396–28409: 1520-byte submit, FROM_HOST resource 4, fence 1
   type 0x206, response, detach/unref 7 through 4 including backing
   detach, context 1 destroyed. A subsequent 322×345 2D flush can also
   be close damage. Context and fence IDs are reused. No per-command
   status, guest copy result, IPC transaction ID or shared timestamp.
   Destruction is routine even after many command failures.

Given the sole serialized producer, the extra draw strongly supports
attempt 1072 reaching service-side successful RENDER reply submission.
This narrows the search beyond a front validation failure. It cannot
prove client validation, guest fence checks, DMA settlement, user copy,
ACQUIRE receipt or response. The original operation/status and staging
release outcome are unrecoverable. No evidence selects missing reply,
rejection, stale epoch, timeout, cancellation, queue pressure, disconnect,
GPU fault, scheduler delay or renderer contention. BIOS concurrency is
context, not a cause. Isolated OVMF 06–08 passed unchanged. COMP-02's
pre-kernel timeout is unrelated.

## Two independent paths

TTY server _start checks every ≥250 guest ms while tracking a desktop.
The original query_desktop_session looked up sessiond via init (ordinary
ipc_call, no explicit lookup deadline), then SESSION_GET(id,generation)
with 1000 ms. sessiond get_session returns a summary or ERROR (5 missing,
6 stale). Lookup miss, call error, unexpected label or invalid decoded
state all became None. The warning was rate limited to once per 5000 ms;
it keeps the handle. Only Failed/Stopped end this handoff. This is neither
a GPU poll nor proof of an empty queue or timeout. session_status now
retains operation, call error, service code or bad value at that same
warning site; other callers retain Option semantics.

Display owns the demo; Ctrl+Alt+G opens or closes it. Stream::open looks
up gpu.comp.v1, HELLO learns the service process generation, CREATE
allocates a handle, QUERY advances Created to Ready, BIND_CUBE returns
a staging token. Setup still has coarse bind failure/early returns.
The service authenticates badge plus incarnation and requires Display
identity for bind/render/acquire. This epoch is independent of sessiond.
A separate Display SHM allocation backs the window.

| Step and owner | Success and failure boundary |
|---|---|
| Display Demo::poll | Missing window reports and drops; inactive/locked/invisible/rolled up pauses. At due time (33 ms nominal), validate front length, dimensions, PID and mapping. Write 16 transform words to staging. |
| Stream → service dispatch | RENDER increasing sequence on bound nonbusy surface; reply Submitted before draw. Failed successful-reply send on CREATE/BIND/RENDER triggers local DESTROY. No automatic resubmission. |
| Service::render | Snapshot matrix, mark InFlight, synchronous cube::draw via GpuGetInfo selector 5. Success → Completed; error → Cancelled. No concurrent ACQUIRE dispatch during this work. |
| Kernel gpu_indexed_frame → VirtioGpu::indexed_frame | Copy matrix, encode, allocate and clear DMA, lock device, create context/resources, submit, fenced transfer, validate response and used length, unwind, copy to staging on success. Free settled pages only; timeout retires device. |
| ACQUIRE → Display | Only Completed and matching sequence returns FRAME_READY. Other bound mismatches can fall through to Malformed, not a non-ready indication. No metadata POLL. Validate envelope and sequence before one front copy. |
| Display scene | Increment rendered, dirty decoration bounds, redraw scene back to front including overlays and software cursor, present dirty rectangles or full damage. Increment presented once if gpu_flushes increased. sys_gpu_flush requires both 2D transfer and flush success; boolean loses their individual errors. No new failure handling for zero flushes. |
| Close/error | Log first failure, close window, redraw, report, drop stream. DESTROY releases service staging view; Display releases its view separately. Dead owners reaped on service loop, including 250 ms receive wakeups. Queued cancellation cannot interrupt a draw. |

Each Stream call arms its own 500 ms absolute monotonic deadline.
ipc_call_timeout yields on WouldBlock; QueueFull, Timeout (including
deadline overflow), Cancelled, PeerClosed, InvalidCapability,
EndpointNotFound, InvalidArgument and Unknown are distinct returns.
Invalid counts map to InvalidArgument. Kernel expire_deadlines matches
pending generation, removes queue/waiter and completes DeadlineExpired;
this cannot undo executed service work. A RENDER replay risks duplicate
work or sequence rejection. No new retry or delay.

## Code-derived transport inventory

- XRGB8888, 320×320×4 = 409600 bytes (100 4 KiB pages) each for DMA,
  staging and front. Tight 1280-byte rows; transfer stride fields zero
  for default layout. Desktop 1280×800, 5120 bytes/row in run 05.
  Two explicit full-image CPU copies after readback: kernel to staging,
  staging to front. Composition reads clipped rows into the scene;
  presentation also moves dirty/full pixels to scanout backing. No fixed
  total copy count across clipping, blending and backend operations.
- Four 64-bit words (32 bytes plus label/metadata), no inline pixels;
  BIND token is a word, not a capability attachment. Four register words,
  two cap slots generally, service requires zero attached caps. Both
  staging views RW, matrix occupies first 64 bytes until overwritten.
  One pending call per caller, one sequential demo frame, endpoint queue
  64, service 32 surfaces total, 8 per owner, metadata axes 1–8192.
- Kernel shared region ceiling 4 GiB, process quota 512 MiB, session
  1 GiB where charged; mapping and physical availability also constrain.
  Contiguous DMA uses BYTES / 4096, safe here only because exactly aligned.
  One backing entry, u32 byte count. Control queue min(device,64);
  request payload ≤570 words for submit, 58 otherwise (24-byte header,
  offsets 2304/256); encoder scratch 512 words. Control poll limit
  10 million iterations, not milliseconds. Context 1, color/depth 4/5,
  vertex/index 6/7 (480/144 bytes). No pixel payload in command page.
- SIDE/BYTES, fixed hints and front checks, BIND dimensions, draw length,
  kernel pages and encoded viewport/resources constrain this demo.
  General Display and metadata support other dimensions. COMP-04C should
  first specify checked layout, stride, page rounding, quotas, allocation
  rollback and retirement across both views and DMA. Keep one in-flight
  frame and validate completion before reuse. Requalify clipping, cursor,
  lifetimes and deadlines before live resize or transport changes.

## Attribution changes

Display's Stream::call previously discarded IpcCallError and compared
even ERROR replies to the success handle (service faults carry handle
zero). checked_reply retains the original fault code and service epoch,
or identifies bad length, version, label, epoch or handle. Fault codes
1–9 are Malformed, Version, Denied, Stale, Limit, Busy, Sequence,
Transition and Unsupported. deliver distinguishes RENDER/Submitted from
ACQUIRE/sequence and short circuits. The compatible [CUBE] frame failed
prefix now includes operation, attempted sequence, window, epoch, handle,
status, call budget and elapsed frame time, not an inferred timeout.
Abnormal DESTROY or local staging release is reported separately. No
tokens, pointers or pixel dumps. No logging or formatting on success.

The service reports indexed draw status before converting to Cancelled,
and failed authenticated RENDER/ACQUIRE reply sends, using a fixed
192-byte stack line per failure. Original return values and cleanup
are unchanged. A missing receipt can leave only the caller's status.
The existing selector returns one number: bad args (2) includes copy
failures; no device (3) includes DMA allocation failure. Driver INVALID
(0xffff0001) also combines several response/fence checks. Cleanup errors
can supersede the primary driver result. No claim of individual command
attribution below that ABI, or positive proof of every SHM release.
Only loss of diagnostic detail was established. No delivery correctness
fix, additional IPC, retry, fallback or timing change.

## Qualification

16 logical CPUs, 31 GiB RAM (~22 GiB available initially), 160 GiB free
disk. KVM host CPU, 2 vCPUs and 4096 MiB per VM. Diskless PC SeaBIOS
USB mouse and Q35 OVMF PS/2; virtio-vga-gl, EGL headless renderD128,
1280×800 RFB, offline. Metadata gates use their original non-GL launch.
Each pair has distinct processes, output/serial/trace, temporary and
Mesa cache directories, PID QMP sockets, RFB sockets and private writable
OVMF vars; read-only ISO and host renderer shared. See command.json,
sibling .json argv/start/end/exit and .log, serial.log, qemu.log,
gpu.trace, observations.jsonl, PNGs and sustained.jsonl. summary.json
indexes runs and ISO SHA-256. test.iso preceded the final sessiond
ERROR-code distinction; final.iso includes it. Both differ from 04A.

Sustained first window / reopened window, rendered = presented:

| Condition | SeaBIOS | Q35 OVMF |
|---|---:|---:|
| isolated/01 | 2191 / 160 | 2200 / 165 |
| isolated/02 | 2179 / 161 | 2190 / 161 |
| concurrent/pair-01 | 2158 / 157 | 2167 / 162 |
| concurrent/pair-02 | 2137 / 160 | 2161 / 164 |

8/8 PASS, 17383 first-window deliveries. The paired launches overlap,
not every frame (firmware boot and shutdown times differ). Trace context
counts only pace five pointer moves and cyan/red motion comparisons at
400-context intervals. The new 240 s host observation budget is separate
from existing 6.4 s visual, open/close, IPC and shutdown deadlines.
Final accounting uses close reports plus ordered per-context trace
verification, balanced lifetimes, two service registrations, normal
close/reopen and S5. A flush increase does not prove every dirty rectangle
or visible scanout; RFB samples independently demonstrate animation.

First-window guest draw_ms (includes IPC and front work) ranged
1310–1650 isolated vs 4090–5420 paired. No operation latencies or
queue depths follow from these aggregates. Five QEMU RSS samples per
guest ranged 1003–1010 MiB BIOS, 1097–1104 MiB OVMF with no sustained
upward trend; no guest heap/leak proof. Sampled host CPU PSI some avg10
≤0.02%. Checkpoint wall times include pointer convergence, waiting for
animation phase, RFB and image processing (maximum 7.85 s rounded up).
CPU/DRM counters do not isolate renderer waits, QEMU loop delays,
guest scheduling, session response times or capture overhead.

## Decision — PASS

- Historical reconstruction complete within evidence limits. Root cause
  **UNRESOLVED / NOT_REPRODUCED**. No new frame failure or session poll
  warning across 20 VM attempts. The final OVMF service run took 71 s
  and completed within its original gate.
- Diagnostic readiness PASS. Host regressions 345/345: Display 112
  (2 + 110, including three new tests), IPC 188, VirtIO 33, visual 6,
  overlap visual 6. Controlled errors verify short circuit, original
  status, stale fault and exact sequence, not historical reproduction.
- Sustained PASS as above. Existing gates PASS on both firmware paths.
  Initial lifecycle 244/249, isolated overlap 2187/2198; final/lifecycle
  248/252, paired_overlap 2248/2340 (BIOS/OVMF), all S5. Both images
  passed both independent service gates (isolation, cancellation,
  cleanup, supervised restart and epoch rejection before rendering;
  harness termination after markers, no service-gate S5 claim).

## Reproduction

Use fresh paths; do not reuse evidence directories. Run the sustained
command twice per firmware sequentially, then twice as simultaneous
BIOS/OVMF pairs. For the overlap pair launch both overlap drivers
together. Give each process a distinct existing TMPDIR and
MESA_SHADER_CACHE_DIR. The retained run.py records the orchestration.

```sh
cargo build --locked -p sunlight-kernel --features gpu-comp-test
tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel target/recheck-b1.iso
cargo test --locked --target x86_64-unknown-linux-gnu -p sunlight-display -p sunlight-ipc -p sunlight-virtio --lib --bins
python3 tools/test_gpu_cube_visual.py -v
python3 tools/test_gpu_cube_overlap_visual.py -v
for mode in bios ovmf; do
    flags=()
    if [[ $mode == ovmf ]]; then flags+=(--ovmf); fi
    for tool in cube cube_overlap comp; do
        python3 -u tools/test_gpu_$tool.py target/recheck-b1.iso target/recheck-b1/$tool/$mode "${flags[@]}"
    done
    python3 -u tools/test_gpu_cube.py target/recheck-b1.iso target/recheck-b1/sustain/$mode --sustained "${flags[@]}"
done
```
