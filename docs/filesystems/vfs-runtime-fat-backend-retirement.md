# VFS-C2J: Runtime FAT backend retirement

**PARTIAL.** The opt-in VirtIO transport now accepts a raw FAT volume or a
single eligible unconfigured MBR or GPT extent for manual attachment. Guest
qualification of these new paths is **NOT_RUN**. Production defaults do not
change and no legacy constructor call site was removed.

The existing early reservation installs one explicitly designated non-boot
VirtIO device, checks its disposable marker, 512 byte geometry, write and
flush support, and uses the existing registry. There is no fixed fixture
capacity. For a raw volume, the marker can live at byte 400, outside the BPB
and partition entry region. The configured PARTUUID takes precedence; no
manual source is selected when the configured selection fails. Without a
configured selection, precisely one eligible FAT extent on the designated
parent is required. A raw volume uses the physical row with start zero.
The parent and all aliases remain fenced for the life of the reservation,
including after service loss. If empty fstab would leave the boot disk
eligible for the automatic legacy /mnt mount, manual reservation is refused.

Both the manual mount command and storagectl fstab use StorageCtl, which
checks StorageAdmin and routes requests on the reserved parent through the
existing prepare and publish protocol. The configured source still requires
the exact configured path. Manual targets use the existing attachment
validation for empty, root-owned targets under /mnt. The service obtains
start and length from the authenticated lease rather than fixture constants.
The kernel revalidates the registered parent and extent against the lease
for geometry and data operations, and checks the physical LBA window. The
service bounds relative LBAs before translation. Exclusive whole-device
acquisition, committed mount identity, preparation compensation and
withdrawal still use the existing transactions and settlement protocol.
The candidate preparation path no longer requires a fixture KEEP.TXT file.
Non-candidate qualification still uses its existing fixture assertions.

| Class | Constructor and remaining prerequisite |
| --- | --- |
| Configured GPT on the designated non-boot VirtIO device | Existing service attachment and fstab path. No kernel FAT constructor on that reserved parent. The single transport slot still limits configured mounts. |
| Unconfigured GPT, MBR and raw on the designated non-boot VirtIO device | New manual routing for a unique eligible extent. Fstab resolves GPT PARTUUIDs; MBR and raw have no GPT PARTUUID. The current code needs a live service and an eligible target to publish. |
| Other VirtIO | The boot-selected retained device still reaches the early namespace FAT mount or StorageCtl. Additional non-boot functions need discovery and per-parent lease bindings beyond the single slot. The existing authenticated VirtIO driver is available; the missing parts are integration and publication for additional parents and automatic mounts. |
| USB | The USB MSC driver already implements sector I/O, SCSI readiness and synchronization. It registers a physical LUN and discovered aliases, but the authenticated path owns a VirtIO queue and uses VirtIO completion and retirement observations. USB needs a lease adapter for its registered LUN and media invalidation, plus confirmed BOT/controller retirement and flush before withdrawing ownership. Until then StorageCtl still constructs kernel FAT for USB raw, MBR and GPT sources. |
| Bootstrap FAT | The borrowed boot transport in main probes a partition and briefly mounts the selected volume to read the immutable FAT share. The object is local to boot and does not survive publication of the share page. The subsequent namespace FAT constructor for /boot, /state or /mnt is separate and persists at runtime. |

The runtime finding is the constructor in `kernel/src/storage.rs`:
`storage::mount` is called by `legacy_storage_ctl` for MOUNT_FAT32,
including unreserved manual mounts and fstab mounts. The C2B early-fencing
test also invokes it and expects refusal. The automatic runtime constructor
is in `kernel/src/main.rs`. The partition remount in
`kernel/src/storage_partition_test.rs` is a storage qualification constructor.
No call was relocated or excluded from the inventory.

Both unchanged gates **FAIL** before and after: 71 references and four
findings. The three other findings retain their separate scope:
`linux_procfs::mountinfo_snapshot` reads legacy topology,
`sys_linux_statfs` reads legacy capacity, and `process::mmap::sys_mmap`
copies from legacy readable descriptions.

Host tests cover physical parent isolation, registered raw bounds, MBR and
GPT extents, ambiguity, and existing registry, partition adapter, storage
transactions, transport settlement and descriptor regressions. They do not
measure native preparation, service loss, or cleanup for the new routes.
The reserved VirtIO transport uses its existing retained queue and bounce
allocation; no new storage registry or queue allocations per mount were
introduced. Failed transport initialization or candidate selection does
not establish DMA reclamation. Native accounting for new routes is **NOT_RUN**.
The C2C fixture checksum is **BLOCKED** because its manifest is unavailable.
The existing isolated C2B runs reached the guest with both FSInfo variants.
Both **FAIL** the verifier because the Linux mountinfo and statfs
withdrawal confirmation is absent. Serial logs show alias fencing,
successful mmap and reattachment, and seven lease settlements in each run
with zero pending requests and mapping users. The ordinary caller returned
to 22,326 frames, four VM regions, 50 page tables, and zero descriptor rows
and references. Queue and bounce allocations remained retained (20 KiB).
The failed verifier does not qualify the complete native lifecycle.
See the [results](vfs-runtime-fat-backend-retirement-results.json) for
current build, test and guest dispositions.
