# VFS-C2J3C protected boot failure closure

**PARTIAL.** Native protected publication rejection passed. Native unexpected
service loss rejected stale operations, but a kernel panic interrupted the
proof of per-parent settlement.

Publication run 4 used the actual protected source and target. It rejected
preparation before acquisition, failed after acquisition, aborted a successful
preparation and submitted its stale receipt, and rejected publication before
insertion. The normal mount helper aborted the last transaction. The guest
logged compensating releases of leases 1, 2 and 3 and no provisional
reservations or backends left behind. Ordinary launch was denied. The final
inventory showed no committed attachment, live lease, block request, mapping
user or flush. The idle 20 KiB transport allocation remained. Rejection of
the completion after insertion is **NOT_RUN**.

Service-loss runs 3 and 4 committed protected `/boot` and writable `/mnt`
on separate VirtIO parents. A native consumer held a service-owned description
on each, retired the fixture service with SIGKILL, saw both stale reads and
both new opens fail, and closed both descriptions. Kernel retirement started
but panicked before both parents could be independently confirmed settled.
The panic remains unresolved; an unsuccessful inlining experiment was removed.
Precise errno, in-flight request and mapping coverage, and replacement-service
refusal remain **NOT_RUN**.

The harness terminated guests externally, then used read-only FAT checks and
whole-image comparisons. Both images remained byte-identical in the passing
publication case and the service-loss panic cases. Disk integrity does not
establish lease settlement.

Saved C2J3B images replayed normal and delayed VirtIO shutdown with confirmed
settlement before S5. The busy gate latches the ordinary admission fence
before queuing the request. If admission rejects it, close and abort remain
available and a caller must retry after outstanding work drains. Rejection
at this point leaves ownership unchanged by shutdown but keeps the fence
latched. Native busy retry and USB shutdown remain **NOT_RUN**.

| Ring-0 FAT constructor | Classification |
| --- | --- |
| `kernel/src/main.rs:2586` | Temporary read-only partition eligibility probe. |
| `kernel/src/main.rs:2642` | Temporary read-only selected boot reader. |
| `kernel/src/main.rs:2780` | Persistent boot producer for production and earlier coordinated profiles without protected handoff. |
| `kernel/src/storage.rs:234` | Legacy manual/fstab producer. Coordinated VirtIO and USB use service publication. |
| `kernel/src/storage_partition_test.rs:71` | Historical isolated remount fixture. |

The protected coordinated profile has no persistent kernel FAT dependency.
Before global retirement, migrate earlier supported profiles and production
boot to authenticated protected publication, and move production manual and
fstab callers from `legacy_storage_ctl` to authenticated service publication.
Then remove the persistent branch in `init_kernel_vfs` and the constructor in
`storage::mount`. Port or retire the isolated remount fixture. Keep the
temporary readers read-only. Resolve retirement failure before cutover;
topology, capacity and legacy mmap remain separate migrations.

Both unchanged guards failed before and after. The strict inventory has 71
references, and no-growth reports the same four historical findings:
`storage::mount`, `linux_procfs::mountinfo_snapshot`, `sys_linux_statfs` and
`process::mmap::sys_mmap`. Guarded ordinary boot is **BLOCKED**. Historical C2C
checksum verification is **BLOCKED** without the original manifest.

See the [results index](vfs-protected-boot-failure-closure-results.json) for logs.
