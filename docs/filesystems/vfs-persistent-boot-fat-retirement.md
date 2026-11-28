# VFS-C2J3: Persistent boot FAT ownership retirement

**PARTIAL.** The bootstrap FAT reader has an explicit read-only boundary and
withholds its outputs on unsettled transport I/O. The first VirtIO parent has
not transferred to the VFS service, and no persistent constructor was retired.

The compiled seed or authenticated boot-image inputs precede VFS registration.
With compressed resources, Limine supplies the archive; the kernel validates
the inventory and maps the archive read-only into the embedded VFS service.
Embedded init and VFS startup, immutable executable sources and boot fstab
parsing do not require the persistent boot FAT attachment. The separate FAT
share copies only `/HELLO.TXT` and `/BOOT/PHASE35.TXT` into one page and publishes
the compatibility snapshot for the raw boot volume. The service `BootFs` uses
that snapshot for the Phase 3.5 interface; it is not a live FAT owner. Keep
the reader while that interface and the partition-selection probes need it.

`init_block_and_fat` probes candidate partition FAT headers using a bounded
borrowed disk adapter, then opens the selected extent for the share. The adapter
now refuses writes and flush and advertises those restrictions in its geometry.
The FAT borrow ends before checking outstanding requests and sticky transport
uncertainty. On uncertainty the share is zeroed and the legacy partition is
not published. Queue and bounce pages remain retained; this check proves no
reset or DMA reclamation and does not create a service lease.

`init_kernel_vfs` still constructs persistent FAT for `/boot` on raw boot
media, `/state` for explicitly trusted SUNSTATE media, or `/mnt` for a unique
eligible partition subject to fstab and candidate fences. This is the live
namespace used by legacy file operations and filesystem-backed executable or
configuration paths. `/state/users` is created by that owner. The partition
qualification remount is another constructor. `storage::mount` remains the
production manual/fstab constructor, and the candidate still has the first
VirtIO exception. The existing mount protection and Storage Manager policies
remain in force.

The transfer still needs an exact protected boot source and target admitted
through the authenticated lease and N1D publication path. The ordinary service
extent resolver rejects the first parent, and the current target validator
allows only `/mnt` and its descendants. Admitting `/boot` and `/state` requires
preserving the protected mount policy, the BootFs snapshot behavior and trusted
state initialization, with an exact bootstrap caller and no general boot-parent
reservation. Ordinary admission must wait for committed publication. Service
failure must leave that owner unavailable without constructing legacy FAT.
Production activation also requires coordinated retirement of its legacy
StorageCtl routes and ordinary boot acceptance through the unchanged gates.

Both gates **FAIL** before and after: 71 references and four no-growth findings.
The full inventories are in `target/vfs-c2j3/{before,after}-check.log`.

| Finding | Remaining dependency |
| --- | --- |
| `storage::mount` | Persistent manual/fstab FAT constructor; not removed. |
| `linux_procfs::mountinfo_snapshot` | Legacy callers read topology from kernel VFS. |
| `sys_linux_statfs` | Legacy callers read capacity from kernel VFS. |
| `process::mmap::sys_mmap` | Legacy readable descriptions use kernel VFS for mapping. |

The standalone C1E10–C1E12 build fix moves PCI destructuring below the
standalone probe's unconditional return; it leaves the warning policy intact.
The [results](vfs-persistent-boot-fat-retirement-results.json) index the original
failures separately from the reruns. These matrices exercise historical
storage regressions; they do not qualify boot FAT ownership, closed boot-image
bytes, stale bootstrap handles, or boot-specific resource settlement.
