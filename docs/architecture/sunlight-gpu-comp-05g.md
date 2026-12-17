# SUNLIGHT-GPU-COMP-05G — scheduling and transaction progress

**PARTIAL. COMP-06 blocked.** There is a receive exclusion in the service.
The current changes do not remove it. The historical failures were for the
same handle and frame already being drawn. Receiving those calls earlier
would not make the pixels ready. Keep the original 500 ms ACQUIRE budget.

## Historical timing

`target/comp05g/history.py` checks all original fields against the enriched
05F summary. `history.json` records nanoseconds per call, identity, complete
pop-to-receive exclusion, GPU entry-to-settlement, both sides of enqueue,
active stages, queued intersections, selected and unselected wall time,
host observations and every subsequent service syscall/schedule boundary.
Use the 05F table for recovery identity. B4-2 alone covers 20 cases;
B4-1 adds simultaneous windows, O4-2 the firmware/resize comparison.
No new classification of the 21 episodes. First-visibility cuts in these
old files are approximate: unpublished reservations were not recorded.

The largest queued segment was setup 13 times, readback nine and teardown
four. The ten observed in teardown spent **836.052 of 4,940.625 ms**
there before expiry (16.92% pooled). Other teardown time after expiry
cannot have consumed that deadline. Stage 34 is the returned fenced transfer,
35 the return from device cleanup, 40 after unlock and pixel copy, 36 after
page disposition. These bracket guest observations, not hardware timestamps.

## What follows settlement

All ten post-settlement cases have the same syscall order: exit 119,
two MonotonicMs (86), IpcSetDeadline (8), IpcRecv (4), receive marker.
The two reads are diagnostic draw-end and receive deadline setup. Between
them the service records the tuple, checks the test exit sentinel and
failed-reply branch, and loops. No further IPC reply, frame free, allocator,
log syscall, explicit yield or wait on another service is visible.
The RENDER reply precedes GPU entry. Reaping starts after receive.
There is a scheduler switch and enqueue in every tail (two in 3240).
Marker 18 is inside the syscall exit path; the gap to switch-out includes
unobserved return/interrupt work and may include host delay. It is not
evidence of uninterrupted execution or a blocked GPU.

Milliseconds, `tails.py`; queue is runnable-to-selection wall, summed across
switches. Final column clips the entire tail to observed expiry. Full
intervals, including sub-ms syscall and bookkeeping gaps, are in history.json.

|Call|After exit marker to switch|Queue|Tail before expiry|
|---|---:|---:|---:|
|7327|27.063|40.482|0.127|
|2774|61.618|0.387|61.373|
|2881|2.554|18.144|0.111|
|2940|0.033|3.411|0.093|
|2949|59.478|1.293|0.114|
|3023|3.170|14.702|0.088|
|3227|6.780|192.975|94.468|
|3240|47.329|62.894|0.085|
|3247|2.154|1.195|0.059|
|3494|14.147|0.418|0.044|

Thus eight had under 0.13 ms of observed budget here. Delayed timer
delivery is distinct from wall time since enqueue. Guest queue residence
can overlap host descheduling. Do not add those intervals.

## Device and service audit

Display calls RENDER then ACQUIRE synchronously. GPU_COMP authenticates
the pending caller, replies to RENDER and calls Service::render inline.
draw_sized enters syscall 119 selector FRAME. The kernel validates and
encodes, allocates and clears contiguous pages, then holds GPU_DEVICE
across indexed_frame. No driver IPC. probe::request builds into a shared
command page, submits fixed descriptors, polls the used index, validates
response size/type and for transfer verifies fence flag and ID 1. No
independent completion ID or multiple outstanding operation contract.
The same page/lock also serves 2D and cursor operations. A worker using
ThreadSpawn has service_identity zero (process/mod.rs, thread_with_resources);
it cannot issue the compositor FRAME call. Granting it the full service
identity would also confer unrelated caller and lifecycle authority.

Setup creates a context, four resources and attaches them, backing only
color. After SUBMIT and fenced readback the driver reverses attachment
order, detaches color backing before its unref and destroys the context.
Each request waits separately. The readback fence does not certify later
unrefs. A successful response is protocol completion, not observation of
host allocator reclamation. Only confirmed settlement permits PMM reuse;
uncertain backing stays quarantined. Context, IDs, queue and scratch cannot
be reused while commands remain live. CPU copy runs outside the device
lock. Per-command notify/poll times are separate from page release.
No proof that an individual barrier can simply be deleted.

## Minimum progress contract (proposed, not enabled)

Ring 3 retains policy. One kernel-owned ticket must retain DMA, packet,
queue reservation, response location, command ordinal and original owner
incarnation, never a user pointer or a lock across calls. Start, check once,
advance one command, copy out on revalidation and retire. Serialize access
to shared scratch including 2D/cursor, or provide independent scratch and
descriptor ownership first. An orphan must drain independently of IPC and
replacement registration, or quarantine on uncertain completion. This
requires a driver retirement owner and arbitration for ordinary requests;
releasing GPU_DEVICE around the existing poll would corrupt live command
storage. No safe asynchronous syscall is exposed by this change.

One active draw, one retained context/four resources/one backing up to
8 MiB, one pending record per surface (32 global, eight per owner), one
deferred ACQUIRE per record. Rotate ready surfaces after retirement.
Alternate one completion step and one receive opportunity; when idle
wait on notification or bounded receive within the nearest original
deadline. Never spin in Ring 3. Reject overflow before acceptance.
Preparing → submitted → fenced readback → retiring → retired or failed.
Only publish matching live owner, instance, handle, binding and sequence
after successful copy. Use ticket generation plus command ordinal for
physical identity, not the fixed fence alone. Complete a deferred reply
once if still live; never reset the caller deadline. QUERY and independent
ready frames can proceed, conflicting resize remains Busy. Cancellation,
disconnect and replacement invalidate logical delivery only. Retain old
DMA through physical settlement; fail closed on uncertain device state.

The service now checks draw identity on completion and the device poll
uses a single-observation primitive with the same spin bound. Neither
change provides asynchronous execution. Host tests exercise dispatch
between begin and finish, cancellation, stale instance/binding/owner,
duplicate completion and used-index wrap. They do not demonstrate native
fairness, disconnect during DMA, or progress under simultaneous pressure.

## Restart and decision

05F restart.json is the retained baseline. a1/a3/a4 balanced endpoint
withdrawals, handles, observed SHM and 514/481/516 contexts. a2/a5 are
interrupted with unresolved handles and SHM. The injected service exit
is after settlement. No old-instance grant-to-front-to-final-free chain
or pre-fence termination proof exists. Exact restart settlement remains
open. No post-change qualification, five-run acceptance or 12-run matrix
is claimed. Production 2D and VirGL equivalence remain unverified.

Repeated construction contributes work but is not established as necessary
to eliminate for reliability. Reuse could reduce exposure; it cannot make
a suspended guest execute (see 05C completed-GPU control) or remove
synchronous receive exclusion. No resource pooling or deadline change.

## Fresh pre-change comparison

All attempts used the checked 05F ISO 81bcb586…0943b, dev kernel,
release gpu-comp-test compositor, QEMU 11.1.4 KVM, SeaBIOS, 4 GiB,
virtio-vga-gl, EGL renderD128, VirGL/Mesa with increasing i915 render
engine counters in the four rendering runs. Host i7-1260P, 12 cores,
16 logical CPUs, affinity 0–15. See topology.txt, per-run provenance,
renderer.txt and host.jsonl for PID/TIDs, available cgroup limits,
cpu.stat throttling, PSI and DRM samples. Empty controller reads mean
unavailable. No uniquely identifiable renderer-only execution time.

Run order: isolated, concurrent pair, two-vCPU solo, host contention.
All requested the full resize/sustain/overlap/reopen workload. Draw times
are guest ms, CPU and runnable wait are aggregate host vCPU seconds
over observed thread lifetimes, not per-draw or compositor CPU.

|SeaBIOS|n|median|p95|p99|max|CPU / wait|Outcome|
|---|---:|---:|---:|---:|---:|---:|---|
|4 solo|3298|8.157|12.373|15.064|23.981|394.29 / 0.74|PASS|
|4 pair 1|3507|9.441|15.592|20.396|40.064|451.41 / 1.68|PASS|
|4 pair 2|3352|9.438|15.727|20.444|33.210|421.04 / 1.82|FAIL missed 420×265 overlap, no S5|
|2 solo|3179|6.813|10.465|12.503|40.096|286.33 / 0.47|PASS|
|4 load|—|—|—|—|—|7.86 / 167.17|FAIL login timeout, no trace|

The load arm used one pinned sha256sum /dev/zero per logical CPU;
all terminated after the attempt. No ACQUIRE population there. The
four decoded arms have zero ring holes and zero expiries in 13,336
ACQUIREs. The pair increased observed p99 and runnable time but did
not reproduce 05E. Guest-only contention, standalone single-window,
alternative acceleration/renderer and original three-guest mix remain
unmatched. Do not infer causality from this small sample.

### Synchronization precision

The guest reserves a per-CPU sequence before PIT-calibrated TSC now_ns,
then release-publishes the record. The LAPIC deadline clock is 100 Hz.
For each marker, bracket the timestamp between host monotonic time before
the last head read below that sequence and scan end after confirmed
publication. This includes polling, quantization and transport delays.
No shared origin, interpolation or constant offset is assumed. First/last
brackets bound average host/guest rate error (drift_ppm in metrics.json);
local brackets stand on their own. Four-vCPU solo median/p99 width
17.604/53.609 ms, pair 1 21.754/69.658 ms. These are wider than many
draws. Only one solo four-vCPU draw contained two usable inner samples.
Schedstat deltas can include delayed accounting; residual time cannot be
called blocked time. Neither precise instruction time nor individual host
suspension is established. Thread deltas are runtime ns, runnable ns,
timeslices, voluntary and involuntary switches where available.

See summary.json → baseline → metrics for distributions including setup,
submit, readback, teardown, copy, release, return, exclusion and ACQUIRE;
correlated.json holds per-frame brackets. Host checks passed 376/376:
348 core, six service, 12 visual and ten collector/timing. The first
timing test caught an unpublished-reservation assumption; both logs are
retained. No native run above used the changed Rust sources.
