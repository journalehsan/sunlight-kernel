# VFS-C2K8D2 single-core transport retirement

**PARTIAL.** The single-core divergence occurs before flush submission.
The exact retired image proof reached both bindings, but the idle worker
did not enter either eligible parent on UP before host teardown. Both
parents settled on SMP. UP retained its resources and rejected shutdown
safely. Cancellation-stage service loss was **NOT_RUN** after narrowing
qualification to safer tests.

## Where the barrier stopped

The [C2K8D1 report](vfs-executable-acquisition-retirement.md) and its
[ledger](vfs-executable-acquisition-retirement-results.json) show the same
two parents: state (parent 1, lease generation 1) and auxiliary FAT
(parent 2, generation 2). Registration withdrawal closes admission and
records the retirement transition. Once private image teardown completes,
[the exact-image notification](../../kernel/src/ipc/vfs_registration.rs#L670)
sets `image_retired` only on matching retiring bindings. Fresh traces
show both notifications at every CPU count.

The only caller of [the deferred settlement worker](../../kernel/src/vfs_n1j_test.rs#L1015)
is the [feature-gated idle loop](../../kernel/src/sched/accounting.rs#L103).
Marking the image retired makes the binding eligible; it does not enqueue
independent runnable work. In all three UP runs, no eligible parent entered
the worker. The extended replay of the original release diagnostic added
45 seconds before requesting shutdown and still ended with both parents
retiring. The observation is bounded by host teardown; it establishes a
missing post-proof idle service opportunity, but does not identify which
runnable tasks or idle transitions prevented it. There is no CPU-count
restriction in the lease lifecycle. The four-vCPU completed-snapshot run
settled on CPU 0, so retirement does not require an AP.

On SMP, the worker entered both parents after the proof. The
[barrier](../../kernel/src/vfs_n1i_test.rs#L74) opened a flush ticket,
verified the queue was drained and submitted the negotiated VirtIO FLUSH.
The transport [polled the used ring](../../sunlight-virtio/src/blk.rs#L476)
and returned a typed success receipt covering the preceding queue generation
in the same call. No user IPC or interrupt delivery was needed for that
receipt. The barrier completed the ticket, checked that duplicate completion
was stale, and the worker verified vacancy before clearing the binding.
This was not a missing device completion on UP: neither retirement
flush was submitted there. No runtime correction was retained; the evidence
isolates a progress limitation in the existing idle-only path and does not
establish a scheduler or VirtIO defect suitable for a narrow fix.

## Focused qualification

Nine fresh guests used a trusted-state release diagnostic built from the
current tree. The [ledger](vfs-single-core-retirement-closure-results.json)
records the image hash and raw evidence paths. Allocation exits after the
snapshot mapping is acquired but before construction returns. Copy exits
after a confirmed 4,096-byte prefix read; it does not test death during
an outstanding device command. Completion exits after the full one-pass
read and before any OPEN reply or snapshot delivery.

| Fault boundary | 1 vCPU | 2 vCPUs | 4 vCPUs |
| --- | --- | --- | --- |
| Snapshot allocation | Transport FAIL; retention PASS | PASS | PASS |
| FAT snapshot copy | Transport FAIL; retention PASS | PASS | PASS |
| Complete copy before delivery | Transport FAIL; retention PASS | PASS | PASS |
| During acquisition cancellation | NOT_RUN | NOT_RUN | NOT_RUN |

Every completed run refused acquisition and published no target child.
VFS reap reclaimed 22,646 user frames and 52 page tables per run; the PMM
census found zero frames still owned by VFS. Each parent's final census
showed zero pending block or transport requests, zero DMA mapping users,
zero retained transport data, and 20,480 DMA bytes retained with zero
reclaimed. The final inventory showed zero service descriptions and
references. The still-committed UP rows preserve their exact generations.

Shutdown rejection **PASS** in all nine runs. The retired Ring-3 authority
could not acknowledge `SettleShutdown`; orderly guest S5 remained
**BLOCKED** even where kernel transport settlement passed. The 18
independent `fsck.fat -n` checks ran on closed images after host teardown
and passed. They do not certify guest filesystem durability or orderly
shutdown.

## Acquisition and regression scope

The one-pass FAT snapshot, 3 MiB per-copy and 6 MiB aggregate limits, and
five-second OPEN deadline remain in place. The prior exact executable run
measured about 180 ms from enqueue to accepted reply. Both historical
4-vCPU argument-bearing Compatbench runs exited zero and emitted reports
recovered from closed state images; the usage-only run exited one as
expected. Benchmark scoring remains **PARTIAL**: the clock gate failed
some workloads and IPC fork returned errno 38. See the C2K8D1 ledger for
arguments, raw output and scoring by workload.

Both unchanged ownership guards passed before and after qualification.
The release diagnostic changes were restored from the original file
contents. No shipping runtime change was made; the full host tests,
21 parallel descriptor tests, three-build regression matrix and
no-default-features check were **NOT_RUN** for this milestone.
