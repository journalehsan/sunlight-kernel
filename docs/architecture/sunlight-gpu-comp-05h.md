# SUNLIGHT-GPU-COMP-05H — Cooperative GPU transaction progress

**PARTIAL; COMP-06 blocked.** Evidence paths below are relative to
`target/comp05h`. Historical failures and the analysis in 05F/05G stand.

## Completion and ownership

05G's VirtioGpu::try_complete reads the used index once. Unchanged means
None without mutation; a changed index consumes one entry by advancing the
wrapping shadow index, then reads the response. No interrupt subscription
or wakeup. It does not validate the chain, response length, fence, owner
or generation. submit2 publishes and notifies without a completion wait;
ctrl2 adds poll (up to ten million observations). The former compositor
path used FRAME, a contiguous PMM allocation and 22 synchronous commands
under GPU_DEVICE. Its shared command page and fixed descriptor head 0
could be overwritten by ordinary Display operations between calls.

The compositor now uses GPU_COMP-only selectors BEGIN, ADVANCE and RECOVER
on syscall 119. Ring 3 owns policy, Surface and its SHM token, monotonically
allocated transaction ID, DrawKey (service generation, client PID and VM
generation, handle, sequence and binding token), and at most one deferred
call. Display's replacement surface has a new handle; Display separately
owns window generation and commit. The kernel retains only transport state:
VM generation, transaction ID, encoded packet, PMM base and layout, command
stage and confirmed device ownership. No user pointer survives a syscall.
DMA never targets the client mapping. The matrix is copied on BEGIN.
Output is supplied afresh only for the exact live binding.

FrameJob advances Context → (Create, color Back, Attach) × four resources
→ Submit → fenced Read → reverse Detach, color Unback, Unref → Destroy
→ Done. Each call checks at most one prior command and issues at most one.
A pending check does not resubmit. The expected used slot, next index,
head, 24-byte response, status and successful readback fence flag and ID
guard advancement. Sequential exclusive ownership permits fixed context
1 and resources 4–7. Device rejection unwinds confirmed allocations only.
Malformed transport, exhausted checks or failed retirement disable the
device and quarantine the slot and pages; this is containment, not recovery.
The shadow index is consumed before malformed response validation; there
is no second in-flight owner to dispatch to. The old Display selectors
remain synchronous. Before reusing the command page, display_device can
finish the single current command into its original job under GPU_DEVICE.
This bounded spin can still delay lock acquisition. PMM, encoding, zeroing,
copy and release are synchronous (8 MiB maximum); no wall-time bound or
end-to-end lock freedom is established.

## Receive and reply policy

One step before each receive, one message before the next step. No recursive
dispatch. With work outstanding the loop tries receive, using a one-ms
deadline every 128 turns to bound active polling even without notifications
(the 100 Hz guest can round to a tick). Idle receive retains 250 ms for
reaping. No deadline extension; the Display call still uses 500 ms.
The budget is a tuning choice, not a measured optimum. The kernel's
generation-bound deferred token preserves the original caller deadline;
the service never recreates the call. An expired target is discarded.
Only the final successful matching draw can return FRAME_READY.

| Request | While active |
|---|---|
| Matching ACQUIRE | Defer one authenticated call. Failure to retain or duplicate goes through ordinary state validation; no early success. |
| Other ACQUIRE | Normal owner, binding, Completed and sequence checks. |
| RENDER | Busy while a job exists; no second queue. |
| SUBMIT / POLL | Existing unbound protocol only. |
| RESIZE | Busy for an active surface; independent surfaces allowed. Cancellation permits replacement. |
| CREATE / BIND | Existing quotas and Display-only binding. |
| QUERY / HELLO | Immediate normal dispatch. |
| CANCEL | Invalidate matching sequence; suppress copy, drain command ownership. |
| DESTROY / DISCONNECT / death | Remove affected handles; independent kernel DMA survives SHM release. |
| Shutdown | Endpoint withdrawal terminates calls. Replacement pumps RECOVER without receiving old pixels. No autonomous drain without a replacement. |

## Regressions and native observation

core2.log: 359 Rust checks (115 Display, 199 IPC including integration,
nine service, 36 VirtIO). python.log: 22 visual and collector/timing checks.
381 total including all 376 original checks. core.log retains the new
test's incorrect setup-failure injection at the first teardown command;
the separate failed-retirement case expects refusal. The new checks exercise
256 pending turns with independent requests, duplicate deferral, capacity,
expiry, invalidation, late completion, every setup failure and teardown
failure. They do not simulate kernel process death or prove idle CPU use.

progress1: 131 + 113 delivered, first QUERY enqueued before submission.
progress2: 134 + 108, two-vCPU SeaBIOS, test build. A bounded first-frame
burst queries the actual bound dimensions and verifies the response.
From progress2/serial.log for owner 94, transaction 1, handle 2, sequence 1:

| Event | Guest time |
|---|---:|
| First command issued | 7124649757 ns |
| Used index still pending | 7127703762 ns |
| Independent QUERY sample 1 enqueued | 7128168138 ns |
| Received, replied Ok while active, caller confirmed | 7120 ms tick |
| QUERY sample 2 enqueued | 7133889612 ns |
| Received, replied Ok while active, caller confirmed | 7130 ms tick |
| Device retirement, 100 pages before release | 7137831816 ns |

Serial order and synchronous caller acknowledgements establish progress.
Do not subtract the quantized service clock from the TSC clock. The first
pending observation is real; the device may finish before QUERY. This
proves outstanding transaction progress, not continuous GPU execution or
a particular command stage at receipt. No artificial completion or delay.

## Restart and geometry

faults1 passed the four native resize probes. The injected exit now occurs
after BEGIN before service advancement. Old owner 94 job 280 reached
retirement in RECOVER (118 pages), then owner 100 job 1 ran. Window 2
committed generation 4, new handle 1, sequence 281. The trace balances
314 contexts, 1250 3D creates/unrefs and attaches/detaches, 314 fenced
readbacks and 314 backing detaches (two additional 2D attaches). Old
endpoint cleanup reports InvalidCapability. These counts include probes.
They do not prove per-grant SHM final free, PMM final disposition, all
endpoint references, or descriptor identity across every exit point.
Exact settlement remains open.

05G bios4-pair2 requested primary (115,90), observed (117,91). Secondary
was frontmost at (480,240), outer end (802,585), client (481,264) to
(801,584), inside 1280×800. One-pixel sides, 24-pixel title offset.
Inferred grip (797,581) → (897,526) gives +100,−55. The last commit
remained primary 513×377; no secondary resize commit. resize1 reproduced
those exact coordinates with a successful secondary 420×265 generation 7,
restoration, reopen and S5 (1140 frames). No clipping discrepancy or
production geometry defect demonstrated. The harness now records and
checks the actual ten-by-six bottom-right hit zone before pressing.
Historic button dispatch remains unknown; geometry assertions stand.

## Comparison and decision

Same SeaBIOS two-vCPU cube harness; one run per build, two windows.
sync uses the retained 05F image. progress1 adds one first-frame query,
progress2 adds sixteen. Tracing differs, so this is descriptive only.

| Build | Presented/s by window | Aggregate QEMU CPU idle / drawing | Display draw ms summed / frames |
|---|---|---|---|
| sync | 24.77, 24.62 | 199.84% / 210.47% | 280 / 248 |
| progress1 | 24.26, 24.25 | 199.91% / 211.78% | 2630 / 244 |
| progress2 | 24.41, 23.68 | 200.35% / 210.75% | 2730 / 242 |

Display-reported draw time increased substantially. A timed receive after
128 polls may incur a tick, but this comparison does not isolate cause.
No claim of reduced latency or compositor CPU. No matched per-call
distributions for receive opportunity, enqueue-to-receive vs enqueue-to-reply,
check frequency, cancellation, GPU duration or retirement. Tick samples
and totals do not support p95/p99. One outstanding draw by construction.
05G load: empty serial and host SIGTERM after login timeout, no GPU sample.
The second 05H guest also had empty serial at 41 seconds during a concurrent
build but subsequently booted. This does not establish a common cause.
Host scheduling attribution remains partial; no contention rerun.

Production build without gpu-comp-test passed prod2d desktop and prodgl
four-vCPU overlap/resize/reopen/S5 (1299 delivered, 118 primary and six
secondary commits). faults1 confirmed old PID 38 VM 94 reaped, ACQUIRE
PeerClosed and successful Display mapping release for handle 7. It did
not prove all final frees. Cancellation before late completion is host
tested; exact native cancellation stage and driver failure remain open.

| Gate | Result |
|---|---|
| Cooperative transaction | Implemented, focused native PASS |
| Eligible IPC | PASS for independent QUERY |
| GPU completion correctness | PARTIAL: no full transport fault matrix |
| Resource lifetime and restart | PARTIAL: recovery observed, exact settlement open |
| Dynamic resize and overlap | PASS focused; historical cause unresolved |
| Native sustained reliability | NOT RUN: prerequisite exact settlement open |
| Host scheduling attribution | PARTIAL |
| COMP-06 | BLOCKED |

Five consecutive sustained runs and both runs at each of SeaBIOS and
Q35 OVMF 1/2/4 vCPUs are NOT RUN. No shortened run counts as sustained.
Preserve the original 2000 checkpoints and 500 ms call deadline.
