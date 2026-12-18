# SUNLIGHT-TIME-HR-06A — Native absolute IPC receive

2026-12-19 · **PARTIAL.** The native primitive and SDK are implemented. The tested release profiles reached the desktop, ran the probes, and reached normal ACPI S5. Fault builds kept pending IPC and sleep waits across TSC retirement and LAPIC demotion. The remaining controlled lifecycle cuts and measurement gaps keep TIME-HR-06B gated. The [results ledger](sunlight-time-hr-06a-results.json) includes build identities, per-profile distributions, and evidence paths under `target/time-hr-06a/`. The qualified [HR-05F](sunlight-time-hr-05f.md) production envelope and its historical limits still apply.

## Existing transport and timing

| Owner | Source and existing behavior |
|---|---|
| Capability broker | [Creation](../../kernel/src/capability/mod.rs#L979) issues an opaque SEND+RECV token, assigns one owner task PID, and allocates a strictly increasing endpoint ID. IDs do not wrap or get recycled. [Authorization](../../kernel/src/capability/mod.rs#L1223) resolves rights and the live endpoint. RECEIVE requires both RECV and the caller's exact owner PID, even between threads of one VM. |
| Native syscall transport | [Call](../../kernel/src/arch/x86_64/syscall.rs#L1936) checks counts and resolves SEND with SCHEDULER then CAP_BROKER. [Enqueue](../../kernel/src/ipc/mod.rs#L539) under the endpoint shard publishes a FIFO request and call identity. One pending syscall call per task owns the request/reply transition. A fresh legacy receiver uses [IPC_RECV](../../kernel/src/arch/x86_64/syscall.rs#L3105), which checks rights, pops under that same lock chain, or parks as BlockedOnIpc. [TRY_RECV](../../kernel/src/ipc/mod.rs#L1859) pops without parking. |
| Capacity and notifications | A shard owns endpoint queues and reply waiters. Each FIFO has 64 entries. A full FIFO rejects a new synchronous send with QueueFull. Timer and input notifications are coalesced and can defer while the FIFO is full; [pop_pending](../../kernel/src/ipc/mod.rs#L583) preserves FIFO order and materializes deferred notifications. Generic syscall notification send is currently a stub. Timer, keyboard and mouse IRQ paths publish real notifications. The existing VFS control hint is level-triggered and is neither a queued caller nor a reply target. |
| Reply and cleanup | [set_reply_target](../../kernel/src/ipc/mod.rs#L867) binds endpoint ID and the caller's PID, incarnation and call generation. Reply, deferred completion, reply-and-wait and [call cancellation](../../kernel/src/ipc/mod.rs#L2254) keep their existing reply ownership rules. Endpoint destruction revokes all tokens, drops the FIFO and completes pending callers with PeerClosed. Sender termination removes its queued request and grants through the existing process reaper. |
| Legacy time | SDK receive/call timeout wrappers add relative milliseconds to legacy monotonic milliseconds and arm syscall 8 once. [The kernel](../../kernel/src/arch/x86_64/syscall.rs#L3287) ceil-converts the absolute value to 100 Hz logical ticks. [BSP expiry](../../kernel/src/ipc/mod.rs#L2325) visits generation-bound legacy call and receive slots. Legacy receive checks expiry before popping its queue; retries carry the legacy operation's state, not a fresh duration. |

The native deadline domain is [HR-03 syscall 194](sunlight-time-hr-03.md). [HR-04](sunlight-time-hr-04.md) and [HR-04B](sunlight-time-hr-04b.md) use an indexed nanosecond heap and parked syscall replay for 195. HR-06A extends those owners and leaves all legacy operations and their clients in place.

## ABI and precedence

Native **196**, `SunlightSyscall::IpcRecvUntil`, was unassigned in the native dispatch, SDK enum and native C ABI. Untagged native inputs are RDI = absolute nanoseconds, RSI = opaque owner endpoint token. On success, RAX is 0 and the existing IPC return registers carry label, sender badge, counts, four words and two capability tokens. Callers use the ordinary reply or defer interface when a request has a reply target. No pointer or wire layout changes. The Helios translator and tagged native allowlist are unchanged; restricted manager admission is unchanged.

The `no_std` SDK exposes `ipc_recv_until(EndpointId, u64) -> Result<IpcMsg, IpcReceiveError>`. Status codes preserve the relevant IPC numbers: 1 InvalidCapability, 2 EndpointNotFound, 4 InvalidArgument, 8 Timeout, 9 Cancelled, 10 PeerClosed. New operation-specific statuses are 11 Interrupted, 12 Capacity, and an unrecognized result (including old-kernel MAX) maps to Unavailable. A random, foreign, send-only or revoked token is InvalidCapability. EndpointNotFound is reserved for a resolving receive capability whose endpoint row is absent; destroying an endpoint normally revokes its tokens. A process forcibly terminated in the wait has no user return. An ordinary signal that wakes a pending native wait yields Interrupted. The old IpcCancel still cancels calls. Do not combine a legacy armed receive/call or current reply slot with this operation.

After validating the signed-range deadline and receive authority, the kernel first checks the ordinary FIFO and then the existing VFS readiness hint. A message already available wins even when the deadline is zero or past. With neither source ready, zero or past returns Timeout immediately. Future empty receives acquire the shared registration, or return Capacity without changing IPC or task wait state. No infinity encoding; use `ipc_recv_result` for an indefinite wait. A sender still gets QueueFull when its FIFO is full; this is separate from receiver capacity. A receiver waiting on an empty endpoint can accept a later committed message, including a send serialized immediately before BSP expiry service. Once registered, precedence follows the first serialized ownership claim: a deadline becomes eligible at or after its encoded time, and a message may win before the expiry service claims the wait even when the timestamp has passed. There is no inferred order for events concurrent with either claim. A late message after timeout stays in the FIFO and can be received later.

```rust
use sunlight_ipc::{ipc_recv_until, monotonic_now_ns, EndpointId, IpcReceiveError};

fn once(endpoint: EndpointId) {
    let deadline = monotonic_now_ns().unwrap() + 5_000_000;
    match ipc_recv_until(endpoint, deadline) {
        Ok(message) => handle(message),
        Err(IpcReceiveError::Timeout) => periodic_work(),
        Err(IpcReceiveError::Interrupted) => { /* stop, or retry the same deadline */ }
        Err(IpcReceiveError::PeerClosed) => { /* stop and release peer state */ }
        Err(error) => report(error),
    }
}
# fn handle(_: sunlight_ipc::IpcMsg) {}
# fn periodic_work() {}
# fn report(_: IpcReceiveError) {}
```

For periodic work, keep an epoch and compute the nth deadline as
`epoch + floor(n * 1_000_000_000 * denominator / numerator)`. Use checked or wide intermediate arithmetic. After handling a message, check the monotonic clock and service any due work before waiting again. Leave the target unchanged for unrelated traffic; update the frame index after work and stop on the protocol's termination message. For asynchronous cancellation, use the existing authorized signal mechanism and treat Interrupted as its own result. Only the live owner can explicitly destroy the endpoint in the normal ABI. Other authorized kernel teardown runs the same close path.

## Ownership and locks

Registration in [ipc_recv_until](../../kernel/src/arch/x86_64/syscall.rs#L3143) holds **SCHEDULER → CAP_BROKER → endpoint shard** across auth, the final queue check, the due check, heap insertion and the BlockedOnDeadline transition. VFS readiness is checked after the FIFO using its existing lock direction. IRQ publishers take SCHEDULER before the shard; VFS tick hints use SCHEDULER before the VFS runtime lock and do not take the shard there. The timer, signal and termination paths operate on the task and heap under SCHEDULER. None blocks or waits while holding the IPC locks. All publication paths either precede the final FIFO check or see the fully registered waiter.

The [indexed heap](../../kernel/src/sched/deadline.rs) has one position per task slot, capacity 512, earliest lookup O(1), insertion/cancellation O(log n) and one 32-entry BSP expiration budget for Sleep and IpcReceive. Entries carry slot, TID, task incarnation, address-space generation, and a checked boot-wide insertion serial. The receive kind carries the nonreused endpoint ID. The task also owns the original token, deadline, serial and completion receipt. A full heap or failed ready-queue reservation changes no wait state. Ready-queue storage is reserved before registration; expiration has no allocation, capability lookup or FIFO access. Insertion uses the existing earlier-deadline event notification, including remote rearm. Removing the earliest entry may leave an already armed interrupt; it cannot complete another wait early. Existing one-shot and periodic planning, recovery, logical ticks, scheduling classes and nice accounting remain in their previous owners.

| State transition | Linearization and ownership |
|---|---|
| Unregistered → immediate message | Claim FIFO head under scheduler/shard locks and install the ordinary reply target. No heap entry. |
| Unregistered → pending | Publish the heap serial and task wait, then mark blocked while still holding SCHEDULER. On park the kernel rewinds SYSCALL and returns the operation number internally. The SDK has no yield, retry or poll loop. |
| Pending → delivered | FIFO pop and reply-target installation in the sender's scheduler/shard transaction, followed by indexed detachment and receipt publication before unlock. Kernel notifications use the same claim; hints have no reply owner. |
| Pending → timeout | BSP removes a due entry and checks task, kind, endpoint and generation. It publishes Timeout and only changes runnable ownership. The FIFO is untouched. |
| Pending → interrupted / peer closed | Signal or endpoint retirement removes the matching entry and publishes its own status. A completed message or timeout cannot be replaced. |
| Pending or completed → task termination | Central forced-exit, fatal-signal and self-exit paths retire the pending entry or discard its receipt without enqueueing; the pin-gated reaper is an idempotent backstop. A delivery already committed belongs to that original receiver and its reply/endpoint state follows existing retirement rules. It is never handed to a replacement task. |
| Runnable → returned | Replay takes the terminal receipt once before rechecking live endpoint authority; this returns PeerClosed even after token revocation. It must match the preserved input token and deadline. An early replay only requests another kernel park. |

When still executing on a CPU, the task keeps that physical owner and receives a coalesced reschedule request; otherwise the existing ready path enqueues it once. Native group termination retains existing VM and kernel-stack pinning. Source generation is deliberately absent from the wait key: TSC retirement preserves the public timeline and only changes the sampler and event backend. The BSP always compares against that timeline.

## Qualification

The same release kernel and probe bytes ran PC KVM2 auto and periodic override, PC KVM4 auto, Q35 OVMF KVM2 auto and PC KVM2 with invariant TSC masked. TCG2 is separately classified, with tick time and substantially longer tails. TSC was qualified in the named auto and compatibility cases; coarse and TCG2 remained periodic. Desktop, Terminal, probe exit and VFS settlement before ACPI S5 are retained in each run. The renderer feature matches the representative HR-05F desktop; clock selection is ordinary release selection with no HR test features in these runs.

PC KVM2 matched timeout overshoot (µs, requested duration subtracted for legacy). Each aggregate has 88 samples, eight per duration. Immediate and delayed rows use nine samples each. Small sample p99 values are maxima.

| Path | N | Min | Median | P95 | P99 | Max |
|---|---:|---:|---:|---:|---:|---:|
| Legacy receive, auto | 88 | -3943.3 | 5817.6 | 9632.2 | 9909.5 | 9909.5 |
| Legacy receive, periodic override | 88 | -837.9 | 8009.8 | 11058.3 | 28952.0 | 28952.0 |
| Absolute receive, periodic override | 88 | 2732.8 | 8476.8 | 10309.7 | 10749.1 | 10749.1 |
| Absolute receive, one-shot | 88 | 37.5 | 102.7 | 412.3 | 6073.4 | 6073.4 |
| Queued receive after entry, one-shot | 9 | 9.9 | 17.3 | 23.2 | 23.2 | 23.2 |
| Delayed sender submission to receive, one-shot | 9 | 44.0 | 65.6 | 164.7 | 164.7 | 164.7 |
| Delayed sender submission to receive, periodic | 9 | 116.5 | 311.1 | 630.5 | 630.5 | 630.5 |

One-shot per-duration median overshoot in µs: 100 µs → 117.6; 250 → 65.1; 500 → 116.3; 1 ms → 178.8; 2 → 84.1; 5 → 102.1; 10 → 253.9; 16.667 → 134.6; 33.333 → 89.3; 41.667 → 81.7; 100 → 120.8. Raw rows record the actual requested absolute ns and user return from syscall 194. Legacy absolute ms is sampled before the wrapper's own clock read, so its recorded value can differ by one tick. The tests do not isolate host, IPC, scheduler, and VM delivery costs.

Both Q35 fault replays started eight equal-deadline waits (six IPC, two sleepers). One wait closed, one interrupted and immediately reused the API, one received from another process, three timed out, and both sleepers finished. Freeze and forward injection retired TSC once, fell back to ACPI PM, demoted one-shot to periodic, and settled the indexed heap at 0. Replacement receives during the recovery run neither returned early nor retained ownership. The post-discontinuity native workloads continued using the original targets. Diagnostic race series each reported 18 message wins and 18 timeout wins, with exactly the expected message subsequently received in each timeout case. Preparation used pipes for coordination; the receiving operation used only the parked SDK. The paired traces showed 18 immediate one-syscall cases across both runs, 63 two-syscall cases, and three three-syscall cases (an extra in-kernel replay or the earliest dispatch boundary, not userspace polling). For a representative diagnostic run, registration-to-user tracing showed 14.0 µs median entry-to-registration, 1.7 µs claim-to-ready, and 73.9 µs ready-to-running. Per-stage distributions are in the ledger.

Timeout and delivery always reconciled the request ID, badge, inline capability token, reply ID and empty queue after settlement. The extended freeze and forward replays each drove 80 additional close-boundary submissions; the kernel recorded 14 and 22 cases, respectively, where timeout owned the wait, the new request entered the FIFO at depth one, and only then did the receiver replay. In all those cases the next receive got the exact request. For example, freeze message 20006 had claim, enqueue and replay timestamps 13,931,079,252, 13,931,108,033 and 13,931,149,683 ns. This ordering is based on kernel receipts rather than user submission. Endpoint teardown gave an ordinary pending caller PeerClosed and rejected its old owner token. Diagnostic closure of a same-VM worker used normal endpoint retirement and gave the live receiver PeerClosed.

Killing a sender removed its queued request. Lifecycle runs launched and reaped four receiver processes killed before their deadline; the extended diagnostics pinned those receivers to an AP and the controller to the BSP and checked actual pending state. Three diagnostic boots additionally terminated an AP-pinned owner and two blocked workers as a group and restored the heap baseline. In `diag-03-delivery-cut2`, a diagnostic-only ticket let the ordinary sender reach delivery commit and then invoked normal termination before the scheduler lock was released. The receiver had no user return, the sender got PeerClosed, and the receiver was reaped with status 137. The trace and user receipt name the same receiver; heap occupancy returned to zero. No wait or barrier ran inside the lock. The host adapter also drives live-CPU and already-parked cuts; synthetic endpoint reuse does not imply production endpoint IDs recycle.

The event fixture ran 12 frames at each of 24, 30, 60 and 24000/1001 FPS with 128 requests plus a termination message per rate. Deadlines matched the fixed rational epoch; no frame ran early. Due work progressed while messages were still arriving in the measured burst windows. Matched one-shot PC KVM2 frame lateness medians were 84, 185, 216 and 116 µs; the respective periodic medians were 5255, 3951, 3581 and 4524 µs. One-shot event response medians were 93, 186, 221 and 231 µs, and the loop made 140–141 receive operations per rate, including the stop. The four CPU-worker/two-producer workload separately stresses runnable scheduling and per-sender FIFO ordering. Its timing is not a clock backend ceiling.

Under four compute workers, the same auto/override PC KVM2 kernel pair delivered 160 messages in order per run from two senders. Median absolute timeout overshoot was 169.3/165.0 ms, legacy overshoot 159.5/163.2 ms, and sender submission to receiver return 169.8/170.0 ms (auto/override). These large loaded tails appear with either backend and with legacy waits; the experiment does not allocate them among scheduler, guest work or host delays.

The host ledger records 842 passes and zero failures, including IPC/Helios, VFS ownership, native libc time, native UI, VideoClock, the existing HR clock/recovery/deadline and scheduler suites, and 200,000 independent mixed ownership operations. The shared 512-entry capacity and 32-entry batches were exercised deterministically; native populations stayed within existing admission. Setup failures and historical HR-04B, HR-05 and media limits remain in the retained evidence.

Remaining gates: separate the costs of indexed detachment and FIFO cleanup from wake and dispatch; measure per-receiver timer IRQ and idle CPU effects; replay the remaining historical guest lifecycle workloads; and collect explicit production slot-reuse receipts under sustained contention. The release, recovery, and controlled race runs are sufficient to use the primitive in standalone trials. TIME-HR-06B production migration stays gated. No production UI, Display, media or Helios consumer was migrated.

## Replay

Build the native probe via `tools/time_hr06a/Cargo.toml` with the normal
userspace linker script (absolute `services/user-space.ld` path, static
relocation, no red zone). Build the release kernel and for the separate
diagnostic ELF add `time_hr_smp_test,time_hr_auto_qualification`.
`tools/time_hr06a/guest.py pack` builds matched auto and periodic ISOs;
`guest.py run` creates disposable images, selects the CPU/firmware,
uses the existing HR-05 S5 fixture, and retains serial and result ledgers.
Use `--workload freeze`, `jump`, or `load` as applicable. The analyzer
reconciles raw receipts and writes the machine-readable report.
