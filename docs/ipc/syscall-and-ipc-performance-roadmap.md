# Native and Helios syscall and IPC performance roadmap

**Status:** The phase 0 release baseline runner passed on one- and two-vCPU
QEMU TCG guests. Phase 1 reuses the entry CPU identity, combines the entry
scheduler reads for PID calls, and looks up Native process identity using
existing owner information. It also filters executable-continuation checks
by caller and skips the dispatch notification exchange when the mask is
empty. Phase 2 resolves each ordinary call destination once. Phase 3 indexes
armed deadlines by scheduler slot. The ordinary IPC replay contract remains in
use. The [follow-up experiments](#follow-up-experiments) measure individual
calls, IPC stages, sparse deadline processing, and two opt-in alternatives.
Neither alternative is enabled in ordinary builds.

Helios Linux syscall 39 translates to SunlightOS syscall 33 and returns the
Linux thread-group ID. Raw Native syscall 33 returns the calling task ID.
Native C `getpid()` uses syscall 178 and returns the retained process-group
owner's PID. These calls send no IPC messages. They share scheduler locks and
return-path work with IPC, where activity on another CPU can delay an identity
read. [Linux translation](../../compat-linux/src/lib.rs#L416) ·
[Kernel identity handlers](../../kernel/src/arch/x86_64/syscall.rs#L5169) ·
[Native C wrapper](../../sunlight-libc/src/c_file.rs#L5)

## 0. Establish comparable measurements

The existing two-vCPU release QEMU TCG runs reported 2.50 µs/op for raw Native
`getpid` and 3.00–3.10 µs/op for Helios across two boot configurations. Those
are batch measurements with a 10 ms guest clock step. Use them as historical
context. Native C syscall 178 was outside that comparison.
[VFS baseline recovery](../filesystems/vfs-performance-baseline-recovery.md#ordinary-release-measurements)

- Compare raw Native 33, Native C 178, and Helios 39 on leaders and workers.
  Include `gettid`, `getuid`, and `getgid` as controls where supported. Validate
  returned identities outside timed sections. Warm up before recording samples.
- Use matching release builds and workloads with one and two vCPUs, first idle
  and then under steady IPC traffic. Add a higher task count for the deadline
  work and concurrent exec/spawn for the executable-continuation work. Record
  kernel revision, feature set, accelerator, CPU model, and workload counts.
- Use a client/server IPC ping-pong launched through supported process entry
  points. Capture round-trip throughput and latency, with timeout arming as a
  separate workload. The existing Compatbench IPC workload stops at `fork`
  with `ENOSYS`. [Compatbench implementation](../../tools/compatbench/src/main.rs#L200)
- Report median and p95/p99 with the sample unit stated. Label batch percentiles
  as such. For per-call tails, use a validated finer-resolution counter and
  quantify its overhead. In diagnostic runs, attribute entry and dispatch,
  scheduler-lock wait and hold, broker lookup, enqueue-to-receive, reply-to-wake,
  and wake-to-return. Run the comparison again with instrumentation disabled.

**Exit criterion.** Reproducible raw results for the three PID interfaces and
IPC round trips, with idle and contended measurements from the same build.

### Release baseline runner

Run from the repository root with the release kernel ELF and its source and
feature provenance. The runner reuses the local QEMU boot harness, including
`target/sunlightos.iso` and the built Limine installer, and defaults to one and
two vCPUs.

```sh
python3 tools/syscall_ipc_baseline.py path/to/release.elf target/syscall-ipc-baseline \
  --kernel-revision "REVISION" --kernel-features "FEATURE_SET"
```

The destination must be new. Each boot retains its `serial.log`,
`metadata.json`, and `results.json`. The probe measures the raw syscall used by
Native C `getpid()`, including selector 0. Its timing excludes the libc
wrapper. IPC round trips cover the ordinary register transport, with a
separate series including the caller's clock read and deadline-arm syscall.
The loaded cases synchronize the PID probe with the IPC client through a
pipe and validate each timed batch against the recorded load interval.
The client runs for at least 15 guest seconds by default. Use
`--load-seconds 30` if a slower guest needs a longer interval, and keep the
same duration across builds being compared.

The release runner uses the guest monotonic clock and reports percentiles of
batch means. With nine batches, p95 and p99 both select the largest batch mean.
Per-call tail timing and in-kernel attribution remain open. The existing
FastLane diagnostic clock has separate platform and feature requirements.
[Runner](../../tools/syscall_ipc_baseline.py) ·
[Guest probes](../../tools/tests/syscall-ipc-bench.c) ·
[Diagnostic clock](fastlane-m54-measurement-foundation.md)

The validation run reused the archived C2K8A release ELF. Both boots used
matching kernel and probe hashes and completed the five workloads. The
following values are medians in µs/op. PID rows show the leader, and the JSON
reports also contain worker and control-syscall measurements.

| Workload | 1 vCPU idle | 1 vCPU with IPC | 2 vCPU idle | 2 vCPU with IPC |
| --- | ---: | ---: | ---: | ---: |
| Raw Native `getpid` (33) | 0.80 | 0.80 | 3.00 | 2.80 |
| Native C `getpid` syscall (178) | 1.20 | 1.40 | 3.80 | 4.40 |
| Helios `getpid` (39) | 1.00 | 1.20 | 3.40 | 3.60 |

The standalone IPC round-trip median was 214.84 µs on one vCPU and
273.44 µs on two vCPUs. The deadline-arming series produced the same
medians at the guest clock's batch resolution. Raw samples, serial logs,
and build provenance are in the local `target/syscall-ipc-baseline-4/`
results directory.

## 1. Reduce shared syscall overhead

1. **Resolve CPU identity once.** The entry stack check and repeated
   current-task lookups use `CPUID(1)` to resolve the logical CPU. Pass the
   validated CPU identity through the dispatch path. Evaluate a trusted
   per-CPU read if the remaining lookup is material. Verify stack selection
   across SMP dispatch, migration, and exec. [CPU identity](../../kernel/src/arch/x86_64/cpu_identity.rs#L60) ·
   [Entry and stack checks](../../kernel/src/arch/x86_64/syscall.rs#L236)
2. **Combine entry scheduler reads.** The ordinary PID path takes the scheduler
   lock for ABI and policy, forced exit, the PID read, and return-time signal
   handling. Read the first three under one guard for the simple identity calls.
   Keep the return-time exit and signal check, including shared dispositions for
   workers. Preserve diagnostic-manager admission and Helios tagged-native
   routing. [Dispatch](../../kernel/src/arch/x86_64/syscall.rs#L659) ·
   [Forced exit](../../kernel/src/arch/x86_64/syscall.rs#L1057) ·
   [Signal return](../../kernel/src/arch/x86_64/syscall.rs#L1615)
3. **Use a direct lookup for syscall 178.** Resolve the native group owner
   through existing membership when available, preserving full VM identity,
   the retained owner after leader exit, and existing failure results. Keep
   raw syscall 33's task identity and Helios 39's group identity.
   [Native group owner lookup](../../kernel/src/sched/native_group.rs#L35)
4. **Reduce return-path contention.** Make executable-continuation checks
   caller-specific on the default build, including when a different task has
   a pending continuation. Measure pending VFS and memfd cleanup separately
   from the idle path. Evaluate a read-before-exchange for an empty dispatch
   notification mask, with a check that concurrent publishers still deliver
   every wake obligation. [Executable continuation](../../kernel/src/arch/x86_64/syscall_executable.rs#L21) ·
   [Syscall cleanup](../../kernel/src/arch/x86_64/syscall.rs#L1508) ·
   [Notification flush](../../kernel/src/sched/mod.rs#L4496)

**Exit criterion.** Compare each change with phase 0 and retain it on evidence
of lower fixed cost or reduced contention. Verify identity, stack integrity,
fatal exit, signal handling, and remote wake behavior on ordinary release and
the relevant feature-gated paths.

### CPU identity during dispatch

The IRQ-masked entry resolves the logical CPU with `CPUID(1)` and uses it to
validate the syscall frame against that CPU's TSS RSP0. Dispatch reuses the
logical CPU for ABI and admission checks, forced-exit handling, and the reads
for syscalls 33 and 178. This reduces the ordinary PID entry and dispatch
path from five logical CPU lookups to one. Each existing scheduler guard
still reads the current task from scheduler state. Return-time signal
handling resolves the current task again on the CPU executing the return
path.

Matched release builds from `502618500` were tested with the same guest probe
binaries on QEMU 11.1.3 TCG with CPU model `max`. Both builds used the default
kernel features, the embedded Compatbench seed, and
`SUNLIGHT_TRUST_LEGACY_STATE=1` for the disposable state volume. Both vCPU
counts passed all five workloads. Each pair used the same host CPU affinity
and IPC load duration, 15 guest seconds for one vCPU and 30 for two.

| PID interface | 1 vCPU idle | 1 vCPU with IPC | 2 vCPUs idle | 2 vCPUs with IPC |
| --- | ---: | ---: | ---: | ---: |
| Raw Native 33 | 1.60 → 1.60 | 1.40 → 1.80 | 4.20 → 2.00 | 2.80 → 2.80 |
| Native C syscall 178 | 2.20 → 1.80 | 3.00 → 2.40 | 6.20 → 4.20 | 6.00 → 5.20 |
| Helios 39 | 1.80 → 2.00 | 1.80 → 2.20 | 3.60 → 2.60 | 4.60 → 3.00 |

Values are leader medians of batch means in µs/op, before → after. One-vCPU
PID timings moved in both directions. All three two-vCPU idle leader medians
fell in this run.

Standalone IPC medians moved from 527.34 to 585.94 µs on one vCPU and from
351.56 to 703.12 µs on two. In a separate two-vCPU replay with three IPC-only
runs per build, the unarmed round-trip medians overlapped at 312.50–449.22 µs
before and 332.03–507.81 µs after. The deadline-arm medians were
273.44–292.97 µs before and 312.50–488.28 µs after. The TCG measurements leave
the IPC cost difference open.

The emitted stack ABI check passed. The one- and two-vCPU remote-wake and
scheduler gates passed, as did the two-vCPU migration and exec stack
fixtures. Raw samples, guest logs, and the measured source patch are under
`target/syscall-ipc-phase1/`.

### Scheduler reads during PID dispatch

After ABI translation, syscalls 33 and 178 consume a pending forced exit
and resolve the admitted identity under the entry scheduler guard. The
ordinary PID path takes one scheduler guard through dispatch where it
previously took three. The return path still checks the current task for
exit and pending signals using the shared process's signal dispositions.
Diagnostic manager restrictions and the Helios tagged-native allowlist
apply before any identity result is returned.

The matched release comparison starts from the Phase 1 CPU-identity
change. Both builds use default features, the embedded Compatbench seed,
and `SUNLIGHT_TRUST_LEGACY_STATE=1` on disposable guest volumes. The
one-vCPU pair uses a 15-second IPC load window and the two-vCPU pair uses
30 seconds. The runner validates leader and worker identities. A
separate two-vCPU run also checks allowed Helios tagged-native syscall
33, rejection of tagged syscall 178, and invalid Native 178 selectors.

All five workloads passed in both pairs on QEMU 11.1.3 TCG with CPU model
`max`. Values are leader medians of batch means in µs/op, before → after.

| PID interface | 1 vCPU idle | 1 vCPU with IPC | 2 vCPUs idle | 2 vCPUs with IPC |
| --- | ---: | ---: | ---: | ---: |
| Raw Native 33 | 1.00 → 1.00 | 0.80 → 1.20 | 4.40 → 3.00 | 3.00 → 2.00 |
| Native C syscall 178 | 1.40 → 2.00 | 1.60 → 2.00 | 5.00 → 3.80 | 3.60 → 2.80 |
| Helios 39 | 1.00 → 1.60 | 1.40 → 1.40 | 6.00 → 3.60 | 4.00 → 2.40 |

The standalone IPC round-trip median moved from 312.50 to 527.34 µs on
one vCPU and from 371.09 to 292.97 µs on two. With deadline arming, it
moved from 546.88 to 683.59 µs on one vCPU and from 371.09 to 449.22 µs
on two. This comparison used one run per build and vCPU count. The
one-vCPU PID timing increases and the mixed IPC timings warrant further
measurement. Raw results, build logs, and the measured source patch are
in `target/syscall-ipc-phase1-entry/`.

The emitted syscall stack ABI check passed. The remote-wake and scheduler
gates passed on one and two vCPUs, and the two-vCPU Helios thread probe
verified PID/TID identity, shared signal dispositions, and separate
signal masks. The kernel also type-checked without default features and
with the measurement, VFS, futex, and Wayland test paths enabled in their
respective builds.

### Native process owner lookup

Syscall 178 uses the current task's row directly when the task owns its
Native group. A worker with a recorded shared owner PID first looks up
that PID and validates the candidate against the full VM identity,
including its generation. The PID lookup compares PID fields across the
process table. Legacy workers with private descriptor tables and workers
whose hint cannot be validated use the VM membership search. A Finished
owner remains eligible until it is reaped. Selectors 0, 1, and 2 still
return the owner PID, the owner's parent PID, and the caller's task ID,
respectively. Raw Native 33 still reports the task ID and Helios 39 the
thread-group ID.

The boot-time address-space lifecycle fixture exercises a leader, workers
with and without a usable owner PID, the retained Finished owner, and
lookup after reaping. The two-vCPU Native C probe verified PID, parent PID,
and task ID after the leader exited. Its kernel witness confirmed that the
leader was Finished and quiescent while the group remained live. The
emitted syscall stack ABI check and the one- and two-vCPU scheduler and
remote-wake gates passed. The kernel also type-checked without default
features.

All five workloads passed in each release boot. The comparison used the
archived step 2 ELF and one run per build and vCPU count on QEMU 11.1.3
TCG with CPU model `max`. Both builds used default features, the embedded
Compatbench seed, and `SUNLIGHT_TRUST_LEGACY_STATE=1` on disposable guest
volumes. The IPC load window was 15 guest seconds on one vCPU and 30 on
two vCPUs. Values are medians of batch means in µs/op, before → after.

| Workload | 1 vCPU idle | 1 vCPU with IPC | 2 vCPUs idle | 2 vCPUs with IPC |
| --- | ---: | ---: | ---: | ---: |
| Raw Native 33, leader | 0.80 → 0.80 | 1.40 → 1.20 | 3.20 → 2.00 | 3.00 → 2.20 |
| Native 178, leader | 1.20 → 0.80 | 1.40 → 1.20 | 2.80 → 3.20 | 2.80 → 3.40 |
| Native 178, private-table worker | 1.40 → 1.40 | 2.20 → 1.20 | 3.40 → 3.00 | 3.60 → 3.00 |
| Helios 39, leader | 1.00 → 0.80 | 2.60 → 0.80 | 3.40 → 2.40 | 2.40 → 3.80 |

Standalone IPC medians moved from 429.69 to 273.44 µs on one vCPU and
292.97 to 429.69 µs on two. With deadline arming they moved from 527.34 to
351.56 µs and 332.03 to 292.97 µs, respectively. The leader lookup removes
the process-table walk, and the end-to-end timings moved in both directions.
The timed worker uses private descriptors. The shared-owner path has
functional coverage from the Native C probe. Raw results, serial logs, and
the measured source patch are under `target/syscall-ipc-phase1-owner/`.

### Syscall return contention

On the default build, dispatch compares its entry PID against the pending
executable acquisition's PID before taking the continuation mutex. An
unrelated caller skips the mutex even while an acquisition is parked.
Matching PID candidates check the translated syscall for replay, and
retirement still validates the PID, incarnation, and address-space generation
under the existing locks. The acquisition and settlement paths maintain the
PID hint through park, replay, and retirement.

An empty notification snapshot skips the exchange. With a nonempty
snapshot, the exchange claims all publications ordered before it. A
publisher whose bit remains after the exchange or arrives after an empty
snapshot still reaches its own flush before returning from the syscall or
IRQ. The remote-wake gate exercises coalescing, multiple publishers, and
bounded IPI retries with injected busy responses.

The release comparison pairs the archived step 3 ELF with the step 4 ELF.
All five workloads passed on both builds with one and two vCPUs. Each
pair used QEMU 11.1.3 TCG with CPU model `max`, default kernel features,
the same Compatbench seed and guest probes, and disposable state volumes
with `SUNLIGHT_TRUST_LEGACY_STATE=1`. The IPC load windows were 15 and 30
guest seconds, respectively. Values are leader medians of batch means in
µs/op, before → after.

| PID interface | 1 vCPU idle | 1 vCPU with IPC | 2 vCPUs idle | 2 vCPUs with IPC |
| --- | ---: | ---: | ---: | ---: |
| Raw Native 33 | 1.00 → 1.80 | 0.80 → 1.00 | 2.40 → 3.20 | 2.40 → 3.20 |
| Native C syscall 178 | 1.20 → 2.40 | 0.80 → 1.00 | 2.60 → 5.60 | 2.60 → 5.80 |
| Helios 39 | 0.80 → 1.20 | 1.60 → 1.60 | 2.80 → 3.40 | 6.20 → 3.80 |

Standalone IPC round-trip medians moved from 253.91 to 273.44 µs on
one vCPU and stayed at 351.56 µs on two. With deadline arming they moved
from 312.50 to 449.22 µs and from 527.34 to 664.06 µs, respectively. This
comparison used one run per build and vCPU count. The code removes one
shared mutex acquisition and one shared atomic exchange from the path
with no matching continuation and an empty notification mask.
In a two-vCPU Native-only idle replay with the build order reversed,
syscall 33 stayed at 2.80 µs and syscall 178 moved from 3.80 to 2.60 µs.
The two-vCPU idle result for syscall 178 changed direction between runs.

A separate two-vCPU guest ran the Native PID probe while another task
spawned and reaped 12 file-backed children and then replaced its own
image using exec. The step 4 guest confirmed zero exit status for the
children, the replaced task, and both PID probe threads. Timed PID
batches overlapped 11 spawn intervals and the exec interval. The step 3
guest completed the same work with all 13 intervals overlapping timed
batches. Leader batch medians under this load moved from 4.20 to 7.00 µs
for Native 33 and from 3.60 to 8.40 µs for Native 178. The 33, 178,
getuid, and getgid leader medians all rose in that single pair.

Separate debug instrumentation sampled cleanup on a two-vCPU KVM guest.
Twelve VFS passes entered with the cleanup flag set and found zero
abandoned resources. They took 289–2,121 guest TSC ticks. Three memfd
drains reclaimed one object and one or two pages each, taking
815–3,277 ticks inside the drain with fixture logging excluded. Empty
timestamp brackets took 44–87 ticks. These observations cover the
pending-flag VFS sweep and actual memfd reclamation. VFS reclamation
with a nonempty backlog remains unmeasured. The memfd pool fixture
passed.

The syscall stack ABI check passed. The scheduler gate passed on one and
two vCPUs. The remote-wake gate passed on one, two, and four vCPUs. The
four-vCPU fixture delivered all 12 wake obligations from three publishers.
The kernel type-checked with default features disabled and with
`vfs_c2e_candidate` enabled independently. All 122 VFS host cases passed.
Raw results, build provenance, and serial logs are under
`target/syscall-ipc-phase1-return/`.

## 2. Shorten ordinary IPC critical sections

The call path holds `SCHEDULER`, then `CAP_BROKER`, then the endpoint shard.
The outer syscall and inner handler both resolve the same SEND token and
endpoint owner. Caller lookup and receiver wake also repeat process-table
searches. Queue sharding alone leaves these shared lock acquisitions in place.
[Call entry](../../kernel/src/arch/x86_64/syscall.rs#L1737) ·
[Call handler](../../kernel/src/ipc/mod.rs#L1238) ·
[Capability broker](../../kernel/src/capability/mod.rs#L1170)

- Resolve the destination once under the existing broker guard. Reuse the
  scheduler's current-task index and the checked receiver index through wakeup.
  Keep terminal result consumption ahead of destination validation and preserve
  SEND rights, endpoint ownership, caller incarnation, request generation,
  and nameserver mediation.
- Compare scheduler and broker hold time at different endpoint and capability
  counts. Evaluate indexed broker lookup only if table walks remain material.

**Exit criterion.** Lower critical-section cost and improved IPC latency under
load, with correct reply, cancellation, timeout, peer-close, and queue-full
behavior. Recheck idle and IPC-loaded PID latency on the same build.

### Ordinary call dispatch

Dispatch takes the caller slot from the validated entry CPU and consumes any
terminal result before acquiring the broker. For a new call or a pending
retry, admission resolves the SEND token and endpoint owner once under
`SCHEDULER` and `CAP_BROKER`. The endpoint shard handles the request under
those same guards. The broker guard is released before dispatch checks and
wakes the receiver under `SCHEDULER`. Wakeup uses the receiver slot from that
check directly. Nameserver mediation and the incarnation and generation
fields in queued requests still use the serialized scheduler state.

The first Phase 2 build was compared with the archived Phase 1 step 4
ELF on one and two vCPUs. Both builds passed all five workloads on QEMU
11.1.3 TCG with CPU model `max`, default features, matching probe
binaries, and 15- and 30-guest-second IPC load windows, respectively.
Values are leader medians of batch means in µs/op, Phase 1 → Phase 2.

| Workload | 1 vCPU idle | 1 vCPU with IPC | 2 vCPUs idle | 2 vCPUs with IPC |
| --- | ---: | ---: | ---: | ---: |
| Raw Native 33 | 0.60 → 1.20 | 0.80 → 1.00 | 3.40 → 5.00 | 4.40 → 5.40 |
| Native C syscall 178 | 0.80 → 1.00 | 1.00 → 1.20 | 3.40 → 3.00 | 5.80 → 3.60 |
| Helios 39 | 1.00 → 2.40 | 0.80 → 1.60 | 4.60 → 5.40 | 5.00 → 4.40 |

Standalone IPC medians moved from 273.44 to 449.22 µs on one vCPU and
585.94 to 410.16 µs on two. With deadline arming, they stayed at
292.97 µs on one vCPU and moved from 527.34 to 468.75 µs on two. This
first Phase 2 build held the broker through receiver wake. The final
build scopes the broker to admission and queue publication. Raw samples,
serial logs, and metadata are in `target/syscall-ipc-phase2/`.

## 3. Reduce blocking and deadline overhead

- Attribute the cost of `WouldBlock → ProcessYield → IpcCall` replay on both the
  client and server CPUs. The yield currently publishes a reschedule interrupt
  for delivery after `SYSRET`. If the extra transition is material, evaluate
  parking or replay within the existing continuation contract before proposing
  an ABI change. Verify replies racing with park, timeout, cancellation, and
  peer exit. [IPC wrapper](../../ipc/src/lib.rs#L4871) ·
  [Yield implementation](../../kernel/src/arch/x86_64/syscall.rs#L3069)
- Measure timekeeper lock hold with many tasks and few armed deadlines.
  The tick runs VFS wake checks and scans the process table twice for IPC
  deadlines. If the scans dominate, track armed calls and receives in an
  indexed deadline structure. Preserve generation checks, the expiry boundary,
  terminal outcome ordering, and VFS wake progress.
  [Timekeeper tick](../../kernel/src/sched/mod.rs#L1313) ·
  [IPC deadline processing](../../kernel/src/ipc/mod.rs#L2133)

**Exit criterion.** Demonstrate the targeted reduction in transitions or tick
work. Confirm bounded wake-to-return latency and correct terminal results
under idle, loaded, and SMP race cases.

### Armed deadline slots

The timekeeper visits only the slots with an armed IPC call or receive
deadline. The scheduler maintains two ordered slot lists, with the same
call-before-receive and per-kind slot ordering as the previous scans.
Deadline arming and terminal cleanup update the lists under `SCHEDULER`.
Reaping and exec use the same setters for the deadline state they retire.
Generation validation and the inclusive `now_tick >= deadline` boundary
still apply. VFS control receiver checks run before IPC expiration.

The boot fixture checks two calls due on the same tick. It verifies that both
remain pending one tick earlier and both report `DeadlineExpired` at the
boundary, including when removal shifts the next slot into the current
position. The existing fixture also covers timed receive, cancellation,
reply ordering, stale generations, deferred replies, peer closure, and
queue backpressure.

### Final release validation

The final Phase 2 and 3 ELF passed all five workloads on one and two vCPUs.
Each comparison below uses the same host CPU affinity within its pair.
The one-vCPU run used final → Phase 1 boot order. The two-vCPU run used
Phase 1 → Phase 2 → final. Values are medians of batch means in µs/op,
Phase 1 → final.

| Workload | 1 vCPU idle | 1 vCPU with IPC | 2 vCPUs idle | 2 vCPUs with IPC |
| --- | ---: | ---: | ---: | ---: |
| Raw Native 33 | 2.80 → 1.40 | 1.40 → 1.40 | 3.40 → 5.40 | 4.40 → 3.60 |
| Native C syscall 178 | 1.60 → 2.60 | 1.20 → 2.40 | 3.40 → 4.60 | 5.80 → 2.80 |
| Helios 39 | 3.00 → 1.40 | 2.00 → 1.80 | 4.60 → 5.20 | 5.00 → 3.00 |

Standalone IPC medians moved from 722.66 to 449.22 µs on one vCPU and
585.94 to 390.62 µs on two. With deadline arming they moved from
585.94 to 468.75 µs and from 527.34 to 410.16 µs, respectively.
The repeated one-vCPU Phase 1 control measured 273.44 µs before the
Phase 2 run and 722.66 µs in the later comparison. The release data
leave the general end-to-end latency improvement open.

The emitted syscall ABI, scheduler, and remote wake checks passed. The
scheduler and remote wake gates covered one, two, and four vCPUs. The
four kernel-method reply and peer-close races passed on two and four
vCPUs when booted directly. The packaged FastLane runner's embedded
`sunlight-init` payload check failed before it could run those cases.
The kernel also type-checked without default features with
`ipc_reply_race_test,scheduler_timer_trace` and with the
`vfs_c2e_candidate` and `vfs-n1j-test` configurations.

Raw results, serial logs, build provenance, and gate output are in
`target/syscall-ipc-phase2/` and `target/syscall-ipc-phase3/`.

Use the [syscall stack ABI check](../../tools/check_syscall_stack_abi.py),
[remote wake SMP gate](../../tools/test_remote_wake_smp.py), and
[scheduler SMP gate](../../tools/test_scheduler_smp.py) for relevant changes.
The kernel owns entry, scheduling, IPC transport, and capability enforcement.
Ring-3 services retain protocol and resource ownership.
[Ownership boundaries](../architecture/ownership-boundaries.md)

### Follow-up experiments

The baseline runner accepts these additional modes. Use the same ELF,
revision, feature and fresh output directory arguments as for the baseline.
Flags select guest probes; they do not enable features in the supplied ELF.

| Runner mode | Kernel | What is measured |
| --- | --- | --- |
| `--replay` | Ordinary release | Attempts and yields for each peer; regular, 256 extra bound endpoints, regular again |
| `--lock-trace` | Release with `ipc_performance_trace` | Scheduler and broker acquisition and hold, destination lookup, IPC stages and sparse deadlines |
| `--lock-trace` | Also enable `ipc_lookup_experiment` | Same workload with checked token-slot hints and binary search over ascending endpoint IDs |
| `--park` | Release with `ipc_park_experiment` | Explicit yield, one immediate retry, explicit yield again, all on the same kernel |
| `--terminals` | Ordinary or experimental release | Peer exit, deadline followed by a late reply, and immediate cancellation racing a deadline |
| `--tails` | Debug with `fastlane_measurement_test` | Individual call, receive, yield, and empty-bracket durations using syscall 167 |

**Round-trip tails.** After warm-up, the debug probe buffers 256 receipts per
series and emits them after the stop exchange. Yield timing uses a different
window from whole-call timing. Percentiles are nearest-rank and are not
corrected by subtracting the bracket. These are measurements of the debug
guest, not release estimates:

| vCPUs | Client calls qualified | Median | p95 | p99 | Median empty bracket |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1 | 256/256 | 432 µs | 866 µs | 2,940 µs | 4.3 µs |
| 2 | 252/256 | 368 µs | 552 µs | 793 µs | 28.9 µs |

The ordinary release peers completed 10,241 exchanges per case (including
warm-up and stop). On one vCPU each peer yielded once per exchange. On two,
the ordinary client yielded 10,252 times and the server 10,241 times.
The debug median elapsed time spanning the yield syscall was 354/347 µs
(client/server) on one vCPU and 325/311 µs on two. This includes waiting
to run again; it is not the CPU execution cost of yield.

**Where the time goes.** In the small-table transit run on one vCPU, the
20 sampled exchanges had medians of 1,777 guest TSC ticks from Rust dispatch
entry to the terminal replay handler dispatch, 229,473 from enqueue to
receive, 10,487 from reply delivery entry through caller wake, and 241,685
from wake to the end of Rust dispatch. Entry assembly and the final SYSRET
are outside those brackets. On two vCPUs all 20 enqueue/receive pairs
crossed CPUs; only two wake/return pairs shared a CPU. The runner preserves
unqualified durations as null. Neither a p99 nor the largest observed
duration proves an upper latency bound.

**Broker scaling.** With 289 endpoints and 577 capabilities, the median
destination lookup took 10,387 ticks on one vCPU and 16,248 on two. The
lookup experiment measured 3,638 and 5,223 ticks respectively. A hint
identifies a candidate row only: the full live token and its rights are
checked, and a stale or colliding slot falls back to the authoritative
table. The 21 broker host tests passed, including collision, revocation
and compaction. Wide-table round-trip medians moved in opposite directions
on one and two vCPUs, so the optimization remains opt-in.

**Sparse deadlines.** The boot fixture times 129 calls to the actual
deadline routine with one armed, not-yet-due call, including the VFS wake
check under the scheduler guard. Growing from 2 to 64 process slots changed
the median from 3,595 to 3,788 ticks on one vCPU and 6,858 to 7,955 on
two. These are costs of the deadline portion of the tick, not the entire
timer interrupt. The normal boundary and terminal-arbitration fixtures
ran afterwards. An earlier attempt to construct 64 *additional* address
spaces exceeded the ledger; the diagnostic now uses fallible construction
and reports the actual population.

**Nonempty VFS cleanup.** An isolated kernel fixture prepared and abandoned
real copied stat requests, then ran the same bounded drain as syscall return.
On both guest topologies it reclaimed all 214 charged bytes for one request
and all 3,424 for sixteen. On two vCPUs the respective durations were
1,042,466 and 231,715 ticks. The smaller case ran first with cold code: these
single observations establish reclamation, not a cost curve. No service
namespace or live caller publication was used by the fixture.

**Parking decision.** The experimental kernel requests local interrupt
delivery after SYSRET when an ordinary call or receive would block. It
still returns WouldBlock and consumes terminal results on replay. On this
kernel the guest's single immediate retry eliminated all explicit yields
in the one-vCPU case. On two vCPUs the client still needed 114 fallback
yields and the server 16. The two-vCPU unarmed batch medians were 664,
254 and 723 µs for yield, immediate retry and yield again. The ordinary
kernel without early park measured 312 µs in its initial control. Do not
compare the 254 µs result solely against the slower early-park/yield
controls. The production wrapper and ABI remain unchanged. The scheduling
point also affects raw callers that want to cancel after WouldBlock. On both
topologies the ordinary raw caller cancelled successfully; with early park
the 300 ms deadline won before cancellation. Both kernels delivered PeerClosed
on peer exit and DeadlineExpired on timeout, and a later stop exchange
received its own reply after the stale reply. Do not enable early park as a
transparent replacement for the raw ABI.

The uninstrumented release comparison passed all five baseline workloads on
both topologies, with a 30-second load window. Ordinary/armed IPC medians were
234/234 µs on one vCPU and 352/508 µs on two. This run preceded extraction
of the shared VFS drain for the isolated cleanup fixture. It does not establish
a release speedup or an SMP wake-to-return bound.

Local evidence directories under `target/`: `syscall-ipc-replay-tcg`,
`syscall-ipc-tail-clock`, `syscall-ipc-lock-final`, `syscall-ipc-lookup`,
`syscall-ipc-transit`, `syscall-ipc-park`, `syscall-ipc-cleanup`,
`syscall-ipc-terminals-{ordinary,park}`, and `syscall-ipc-final-release`. Runs use one or two QEMU
TCG vCPUs with CPU model `max`; host load was not isolated between runs.
Serial logs retain raw measurements, including per-call timestamps.
