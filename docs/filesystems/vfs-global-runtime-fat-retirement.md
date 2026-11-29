# VFS-C2J4 global runtime FAT retirement

**PARTIAL.** The protected candidate's ordinary StorageCtl mount dispatch
rejects the boot parent before legacy dispatch. Global constructor retirement
is **BLOCKED**: production and older supported profiles still use persistent
kernel FAT. No constructor or textual constructor caller was deleted.

| Constructor | Classification and remaining caller |
| --- | --- |
| `kernel/src/main.rs:2586` | Temporary read-only partition eligibility probe. |
| `kernel/src/main.rs:2642` | Temporary read-only selected boot reader. Copies the Phase 3.5 boot share; the service consumes the snapshot, not a live FAT object. |
| `kernel/src/main.rs:2780` | Ordinary persistent boot producer in production and earlier profiles. Attaches raw boot FAT at `/boot`, trusted state at `/state`, or an eligible unique partition at `/mnt`. |
| `kernel/src/storage.rs:234` | Persistent manual/fstab producer through `sys_storage_ctl → legacy_storage_ctl → storage::mount`. Production uses the legacy singleton VirtIO and USB transports; earlier qualification profiles can also reach this route for non-reserved parents. |
| `kernel/src/storage_partition_test.rs:71` | Historical isolated remount fixture. |

The second call to `storage::mount` is the historical early reservation probe
in `init_kernel_vfs`. It exercises rejection before construction; it does not
publish FAT. The protected candidate's first-parent ordinary request
previously fell into `legacy_storage_ctl`, took the kernel namespace lock and
was rejected inside `storage::mount`. It now returns the same busy error at
dispatch. Non-boot service preparation and the bootstrap-only protected handoff
remain distinct. The constructor and the historical test path are still in
the inventory.

Production mounts live under `KERNEL_VFS`. Switching only StorageCtl's
producer would return a mount receipt for a service attachment that ordinary
production pathname, cwd and executable routes do not consistently reach.
Removing the boot producer independently would also drop production's
persistent boot and trusted state mounts, including the `/state/users`
initialization. The coordinated activation point requires authenticated root
and cwd admission for ordinary and shared-worker callers, equivalent boot
source selection and state setup under the service owner, required mount
publication before admission, and authenticated production transport and
StorageCtl publication through that same graph. The old and new producers must
not own the same physical parent. Production routing defaults remain unchanged.

| Unchanged guard | Before | After |
| --- | --- | --- |
| Strict inventory | FAIL, 71 references | FAIL, 71 references |
| No growth | FAIL, four historical findings | FAIL, same four findings |

`storage::mount` remains a no-growth finding because it still constructs
persistent FAT. The other three findings were outside the change:
`linux_procfs::mountinfo_snapshot` reads legacy topology,
`sys_linux_statfs` reads legacy capacity, and `process::mmap::sys_mmap`
reads from legacy regular-file descriptions. Guarded ordinary boot is
**BLOCKED**. Historical C2C checksum verification is **BLOCKED** without the
original manifest.

The isolated shutdown fixture holds one real service description while
requesting poweroff. It checks refusal, the ordinary admission fence, and
that close still works. The runner independently compares both parent
inventories before and after refusal, then requires both leases to be vacant
before S5. Its mixed configuration uses the existing boot-discovered xHCI
mass-storage fixture; USB has no VirtIO mapping ledger. Retained transport
pages are accounted as retained. No reset or DMA reclamation is inferred.

Fresh source-built guests passed dual VirtIO shutdown, mixed USB/VirtIO
shutdown, delayed acknowledgement, protected publication compensation and
unexpected service retirement. The shutdown cases refused the first request
with one live description and kept both committed generations unchanged.
After close, the retry cleared both parents before S5. Read-only FAT checks
and exact whole-image comparisons passed on both disks in each case.

The 21 parallel descriptor tests, 520 storage/filesystem/IPC/service/transport
tests, 121 registration tests, focused scheduler suite and all three release
builds passed. The first scheduler host run failed to compile its extracted
dispatcher after C2J3C1 introduced `core_idle_stack_top`. The probe now
extracts the production helper and aligned stack declaration.

See the [results index](vfs-global-runtime-fat-retirement-results.json) for
individual results, closed-image verification and retained failed attempts.
The per-core idle stack alignment and 32 KiB stack size are unchanged.
