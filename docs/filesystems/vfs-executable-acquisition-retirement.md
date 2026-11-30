# VFS-C2K8D1 executable acquisition retirement

**PARTIAL.** The copy-stage fault refused acquisition at 1, 2 and 4 vCPUs.
One vCPU retained both leases in `Retiring`. Both SMP replays completed
the kernel's transport retirement, but none reached S5. No runtime code
changed. See the [results ledger](vfs-executable-acquisition-retirement-results.json).

## What each parent owed

The original trace and fresh UP replay agree. The retiring VFS registration
was epoch 1; its process identity was PID 3, incarnation 50, VM generation
25. Parent 1 (state VirtIO disk) held committed generation 1; parent 2
(auxiliary VirtIO disk, mounted at `/mnt`) held committed generation 2.
Both transitioned from committed to revoked admission and lease retirement.
The snapshot reads were on parent 2. Parent 1 entered retirement independently
because the same registration owned it.

| Census after VFS reap | Parent 1 | Parent 2 |
| --- | --- | --- |
| Committed generation | 1 | 2 |
| Lease phase | Retiring | Retiring |
| Accepted block requests still outstanding | 0 | 0 |
| Transport requests awaiting a receipt | 0 | 0 |
| Retained transport data | 0 | 0 |
| DMA mapping users | 0 | 0 |
| Transport flush submitted and pending | No | No |
| Confirmed covering retirement flush | No | No |
| DMA bytes retained / reclaimed | 20,480 / 0 | 20,480 / 0 |

The last confirmed storage transition on UP was
[registration withdrawal and creation of the retirement transition](../../kernel/src/vfs_n1j_test.rs#L949).
`flush_pending=false` means no flush ticket was outstanding at census.
It does not attest to durability. Neither parent reached an authenticated
Ring-3 attachment withdrawal: the committed kernel rows survived, and no
service shutdown reply was possible. The private mounts disappeared with
the VFS image. There were zero kernel service descriptions or references.
The reaper reclaimed 22,645 user frames and 52 page tables; the PMM scan
found zero frames still owned by VFS.

The [exact image proof](../../kernel/src/sched/image_retirement.rs) covers
endpoint and address space cleanup. Storage checks PID, incarnation and
VM generation before accepting that proof. The [idle worker](../../kernel/src/sched/accounting.rs#L103)
then has a separate opportunity to run `settle_parent` for each parent.
On both SMP replays it did so: the
[VirtIO barrier](../../kernel/src/vfs_n1i_test.rs#L74) drained the transport,
checked a typed flush receipt and generation, and rejected duplicate
completion. Both lease and binding rows became vacant. Neither run
reclaimed any DMA. On UP that worker did not complete either transition
before the rejection census or host cutoff. The traces do not distinguish
idle entry latency from other reasons the idle worker did not make progress
on UP. Retaining the leases while the barriers were unconfirmed was safe;
the lack of UP transport progress is a separate liveness observation.

## Shutdown decision

The ordinary [Ring-3 withdrawal](../../services/vfs_server/src/directory/attachment/native.rs#L602)
synchronizes the corresponding FAT backend, obtains a covering release
barrier, withdraws the exact attachment, and finalizes the lease. The
current FAT sync delegates to the device flush. The transport retirement
barrier covers accepted writes after the exact image is gone. It provides
no Ring-3 shutdown acknowledgement. [Poweroff](../../kernel/src/arch/x86_64/syscall.rs#L15132)
requires both an authenticated `SettleShutdown` completion and an empty
final inventory. With the service gone, the first gate fails even on SMP,
where the second gate would pass. No existing authority can produce the
missing reply. Treating transport vacancy as sufficient for S5 would
change the recovery policy. The shutdown rejection remains intact.

## Native evidence

Fresh guests used the preserved C2K8D retirement diagnostic. Its trigger
exits VFS after a 4,096-byte prefix read and before OPEN reply; the fixture
is the original executable plus a two-byte trigger suffix. It witnesses
service loss mid-capture, with the preceding read complete, rather than
death during a live block command. All three guests refused acquisition
and published no test child. Both closed FAT images per guest passed
independent read-only checks after host teardown. Those checks do not
certify orderly shutdown.

The original replay helper assumed both leases would still be retiring
on SMP; its assertion failed because both were vacant. The raw logs and
separate FAT checks establish the SMP outcome. The initial sandboxed UP
attempt could not bind the QMP socket; the approved fresh retry booted.

Service exit during snapshot allocation, after a complete snapshot but
before delivery, and during cancellation are **NOT_RUN**. Historical
C2K8D allocation ENOMEM and caller cancellation passed with VFS alive;
they do not qualify service loss at those boundaries.

## Separate 4-vCPU Compatbench diagnosis

The preserved raw logs and closed state images supersede the missing
report conclusion. Both argument-bearing runs emitted `COMPATBENCH_JSON`,
exited 0, and wrote `/state/users/0/report`. The final report and process
exit are the last workload markers. Both reports identify the exact
717,672-byte FAT fixture by SHA-256
`4c916b55d181a6fcf319c2b3f70aa6a7e27fd8f80a1d5af3707b5d70a0d0513e`.

| Invocation | Exit / output | Result |
| --- | --- | --- |
| `/mnt/bench /mnt/fixture fat32 2 5 5000000 500000 64 32 /state/users/0/report` | 0 / JSON + closed FAT report | Report PASS; syscall workload passed |
| `/mnt/bench /mnt/fixture fat32 2 5 5000 500 2 2 /state/users/0/report` | 0 / JSON + closed FAT report | Report PASS; all timed workloads failed clock gate |
| `/mnt/bench` | 1 / `COMPATBENCH_ERROR usage:` | Acquisition and expected usage exit PASS |

Benchmark scoring remains **PARTIAL**: the clock step was 10 ms, CPU and
filesystem failed the clock gate in both reports, and IPC reported fork
errno 38. The smaller syscall batch also failed the clock gate.

## Regression scope

The single-pass implementation, 3 MiB per-copy limit, 6 MiB aggregate
limit and five-second OPEN deadline are unchanged. The preserved
C2K8D after trace for the original ELF shows enqueue at guest tick 1448,
reply accepted at 14,660 ms (180 ms enqueue to accepted reply, including
170 ms for the copy). No new runtime change calls for rebuilding the
three variants or rerunning the full host suites. Both unchanged
ownership guards ran before and after qualification. C2K7F and C2K8C5
keep their prior qualification. General OPEN/CLOSE attribution, STACK-2
and D3 are outside this result.
