# Native and Helios syscall and IPC performance roadmap

**Status:** Proposed. The priorities below come from source review. The
contribution of each cost to elapsed time remains unmeasured.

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

Use the [syscall stack ABI check](../../tools/check_syscall_stack_abi.py),
[remote wake SMP gate](../../tools/test_remote_wake_smp.py), and
[scheduler SMP gate](../../tools/test_scheduler_smp.py) for relevant changes.
The kernel owns entry, scheduling, IPC transport, and capability enforcement.
Ring-3 services retain protocol and resource ownership.
[Ownership boundaries](../architecture/ownership-boundaries.md)
