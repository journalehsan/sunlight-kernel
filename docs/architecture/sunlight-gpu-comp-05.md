# SUNLIGHT-GPU-COMP-05 — dynamic readback surfaces


## Native matrix and visual evidence — PARTIAL

Under target/comp05, each run has its own command.json, serial.log,
gpu.trace and captures. guest.iso is the initial gpu-comp-test build,
probe.iso adds the gated fault actions. The final coalescing extraction
was host-tested; these images predate that refactor. Reproduce with
cargo build --locked -p sunlight-kernel --features gpu-comp-test,
tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel
and a fresh ISO path. Run python3 tools/test_gpu_resize.py ISO OUT
with --cpus 1/2/4, optional --ovmf and --sustained, --stress or --faults
separately. Requires KVM, renderD128, QMP, RFB and Pillow.

| Firmware | vCPU | Sustained PASS directory | Frames including reopen | Median / p95 commit ms |
|---|---:|---|---:|---:|
| SeaBIOS | 1 | bios1 | 3011 | 30 / 170 |
| SeaBIOS | 2 | bios2c | 3098 | 20 / 60 |
| SeaBIOS | 4 | bios4c | 3084 | 20 / 60 |
| Q35 OVMF | 1 | ovmf1 | 2827 | 40 / 220 |
| Q35 OVMF | 2 | ovmf2 | 2921 | 25 / 60 |
| Q35 OVMF | 2 | ovmf2b | 3047 | 20 / 70 |
| Q35 OVMF | 4 | ovmf4 | 3068 | 30 / 150 |

All seven ran the original animation, title drag, continuous native
bottom-right drag, 160×120, 240×240, 320×320, 480×320, 320×480, 640×480,
800×600, 960×540 and 513×377, then five 400-fence checkpoints, close,
reopen, close and S5. See ovmf2/open1.png, WIDTHxHEIGHT-a.png and
-b.png, sustain-2000-a.png and closed2.png. RFB motion, top face and
clear-color tests supplement matching color/depth trace dimensions.
stress-ovmf/overlap.png and restored-a.png capture a second 420×265
window over the resized first window and its removal before a later
stress failure. These samples do not certify every edge, occluded pixel
or focus transition. baseline-bios passed the original fixed lifecycle
with 247 deliveries.

stress7-ovmf PASS: 100 alternating grow/shrink commits in a held corner
drag, one input per observed generation, return to 513×377, second window
resized to 420×265, overlap.png, restored-a.png, close/reopen and S5.
1,279 + 103 + 63 = 1,445 frames matched ordered teardown. This run
is separate from sustained qualification. Nine runs reached checkpoint
2000; seven passed end to end.

Keep all failed runs in summary.json. bios4b reached five checkpoints,
then ACQUIRE timed out on reopened window 3 sequence 31 (500 ms call,
1110 ms frame). It recovered with 39 deliveries from 40 attempts.
Cause unresolved; this is separate from the historical 04B record.
bios2b failed the per-size trace gate even after five checkpoints.
Other attempts include missed pointer targets, direction, commit and
generation mismatches. stress6-ovmf shows 167 → 168 → 169 → 170,
including two growth steps before correction. Do not count intermediate
drag updates as 100 successful alternations.

## Accounting and performance

The seven passing sustained runs reconcile 21,056 delivered frames,
21,056 destroyed contexts and 84,224 resource unrefs, with ordered
submit/readback/fence/teardown/2D flush checks. No residual traced cube
resources in these runs. Serialization bounds application work to one
frame, four transient GPU objects and at most one candidate in addition
to the two current streams. Per-window peak is a conservative page-rounded
estimate for old front/staging plus candidate front/staging/DMA (maximum
10,702,848 bytes), not measured residency or kernel quota reconciliation.
Readback volume is width × height × 4 per completed frame. See summary.json
for per-run totals. Failed runs may end mid-command. No guest-wide leak claim.

Latency starts when Display observes the latest size and ends after first
valid copy and stream swap, before flush. Guest millisecond values exhibit
10 ms granularity; zero is sub-tick. draw_ms includes IPC, allocation,
transfer and CPU work, not isolated GPU time. Host monotonic checkpoint
differences give 11.2–22.8 fences/s at 513×377; fixed BIOS reported
24.54 and 24.10 deliveries/s. No reliable per-size steady-state rate for
short intermediate sizes. QEMU concurrency, captures and input affect timing.

## Remaining limitations and COMP-06

PARTIAL: no clean sustained series, unresolved timeout, incomplete
exhaustive clipping, guest-wide backing settlement and timing evidence.
NOT_RUN: full native legacy overlap regression, physical device validation,
minimize/maximize controls (compact close only), and production image gate.
No architectural BLOCKED classification. Before COMP-06, isolate the
timeout and complete lifecycle and resource gates. Only then measure bounded
per-generation resource reuse against this baseline, with explicit fence
retirement, failure rollback and independent accounting.

## Implementation and resize contract

Display keeps two optional Demo instances. Ctrl+Alt+G toggles the first;
Ctrl+Alt+Shift+G toggles the second. Both use the existing window list,
normal decorations (compact close), z-order, movement, pointer policy,
native edge/corner hit tests and close handling. Ordinary windows retain
the 200 px floor. The cube opts into 160×120 through 2048×2048 subject
to an 8 MiB readback cap. A zero or hidden drawable pauses submission.
A single pending size/timestamp is replaced by the latest observed
geometry; returning to the committed size cancels the pending change.
Animation uses elapsed time from opening across replacements.

The wire identity is (service epoch, handle, sequence). The local identity
is window ID and Window.surface_generation. A fresh CREATE/QUERY/BIND
prepares an independent immutable binding instead of mutating live storage.
Outstanding calls serialize: new input cannot change ownership between
dispatch, fence, readback and copy. No concurrent callback or queued
pointer can publish after replacement. Exact length, owner, stride, frame
sequence, epoch and handle are checked. A matching completion allows
replace_client_surface, copy and stream swap in one Display turn before
redraw. Old storage stays clipped during the transition. A failed candidate
drops independently. Failure leaves the last front installed; the next
attempt waits 250 ms and binds a new handle with a fresh sequence, never
replaying the old request. Each IPC deadline remains 500 ms. Hidden
windows pause; removed windows drop their stream. Service death requires
a fresh lookup and epoch; stale DESTROY can fail while local unmap succeeds.

ipc/src/gpu_3d/cube.rs checks stride, length, matrix minimum, dimensions
and ceiling page count. Mapped length is page-rounded; copies and transfer
use logical bytes only. Selector 5 uses its spare r8 for packed dimensions
(zero retains the fixed default). Kernel independently validates before
allocation. No new syscall or caller privileges. The service draws through
the existing fenced path, with matching color, depth and transfer rectangle,
implicit full-target clip and exact floating half extents. Projection scales
each axis by min(width,height)/axis so focal length in pixels is equal.
There is no readback scaling, caching, asynchronous cancellation or scanout change.

## Regression and fault evidence

351 checks passed: Display 2+112, IPC 190, VirtIO 33, service 2, Python
visual 6+6. See final-host.log, service.log, visual.log and overlap.log.
The original host.log includes an invalid combined --bins invocation
(duplicate panic_impl); the no_std service ran separately with --lib.
Test coverage includes invalid and overflowing dimensions, fractional
viewport, tight odd pitch, projection, coalescing, sequences and wrong
replies, owner cleanup, cancellation, independent handles and slot reuse.
Allocation and recovery use native probes, not a host allocator model.

The gpu-comp-test image probe.iso enables Ctrl+Alt+1 through 4 only while
the primary demo is present. Each action is consumed on a real resize.
fault-bios and fault-ovmf passed: simulated front allocation refusal after
candidate readback; owner DISCONNECT after Submitted and before ACQUIRE;
test service exit after draw before acquisition with supervisor registration
and epoch 94 → 100; and close after Submitted without publishing the candidate.
All use native corner input. The generation remained at 1, 2, 3 respectively
until recovery; commits advanced to 2, 3, 4. Old handles reported stale or
invalid endpoint with successful local unmap. The fourth probe closed at
generation 4. These are deterministic protocol boundaries, not proof of
physical device interruption, client process death during DMA, actual
memory exhaustion or an interactive close while the Display thread blocks.
Fault probes terminate after desktop observations; no S5 claim for them.
## Phase 0: ownership and lifecycle audit (before implementation)

Reviewed [3D](../drivers/sunlight-gpu-3d-01-qualification.md), [01](sunlight-gpu-comp-01.md),
[02](sunlight-gpu-comp-02.md), [03](sunlight-gpu-comp-03.md), [04A](sunlight-gpu-comp-04a.md),
[04B](sunlight-gpu-comp-04b.md) and [04B.1](sunlight-gpu-comp-04b1.md).
04B run 05 remains **UNRESOLVED / NOT_REPRODUCED**. 04B.1's 8 sustained
runs, 17,383 deliveries, 345 tests and 20 VMs are historical evidence only.

| Stage | Owner and current contract | Resize boundary |
|---|---|---|
| Application / creation | Display's built-in Demo, Ctrl+Alt+G, one Option, basic_window, compact close, fixed min/max SIDE, centered 320² front | Native resize hit tests update normal client width/height. Outer adds 2×25 pixels; desired_client_size handles panel and maximization. |
| Acknowledgment | Display EVENT_RESIZE_PROTOCOL_V1 poll replaces external client SHM and returns geometry, generation and cap | Internal demo owns both ends; use the same window fields and damage, no synthetic client poll. |
| Surface / request | gpu.comp.v1 HELLO epoch, CREATE packed dimensions, QUERY Ready, Display-only BIND_CUBE fixed SIDE; PID + incarnation, monotonic handle, 8/owner, 32 total | Four words, no attached caps. Metadata accepts 1–8192; RESIZE drops existing binding and cannot roll back. Prepare a new handle instead. |
| Frame | Display writes 64-byte matrix into service SHM, RENDER(sequence) → Submitted; service snapshots matrix and draws synchronously before processing ACQUIRE | One caller, one outstanding frame. Input arriving during submit, fence, readback or copy waits for Display dispatch. No worker retains a window pointer. |
| Rendering | Existing privileged GpuGetInfo selector 5, fixed encoder HALF and square projection, contiguous DMA BYTES/4096, VirtIO color/depth 4/5 square, vertex/index 6/7, default tight transfer stride | Validate both sides; round pages up; preserve command sizes, implicit full-target clip (scissor disabled), transfer fence and reverse cleanup. |
| Delivery | Matching epoch/handle/sequence FRAME_READY, fixed length and SIDE checks, copy 409600 bytes, tight XRGB8888 pitch 1280. Display clips readable_rect to front and framebuffer, redraws decoration damage, overlays and cursor | Publish only after first valid candidate pixels. Keep last front on failure. |
| Retirement | Window close frees front; DESTROY and Display drop release staging views separately. Service reaps dead incarnations at receive, including 250 ms wakeup. CANCEL cannot interrupt synchronous GPU calls | No logical cancellation frees DMA. Unsettled pages withheld; timeout retires device. Restart invalidates epoch. |

SHM limits from 04B.1: 4 GiB region, 512 MiB process, 1 GiB charged session;
physical and contiguous availability can fail earlier. Endpoint queue 64,
500 ms per call, control poll 10 million iterations. Existing totals count
rendered frames and redraws with flush progress; traces independently show
resource lifetimes. Fixed visual harness crops, close coordinates and trace
assertions are baseline-specific. Keep them intact.

