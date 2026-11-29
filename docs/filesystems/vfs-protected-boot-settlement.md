# VFS-C2J3A-Native-Settlement

**PARTIAL.** The source audit and host regressions are complete. Native
publication failure compensation and authenticated service loss are **NOT_RUN**.
The supported shutdown path **FAILS** the settlement requirement on source
inspection. No lifecycle implementation or new native run is claimed.

## Publication and withdrawal

`RetainedStorage::dispatch` in
`services/vfs_server/src/directory/attachment/native.rs` matches preparation
by caller and cookie. A failed preparation after lease acquisition drops
private state and attempts transport settlement. A valid preparation whose
reply is rejected also drops its retained backend and reservation before
settling the lease. The service submits deliberately mismatched caller and
lease replies before the valid preparation reply. Prior successful I/O
qualification does not prove that the rejected-completion cleanup branches ran.

After installation, rejection of the publication reply invokes ordinary
withdrawal as compensation. That withdrawal rejects protected attachments
in `sunlight-fs/src/vfs/attachment.rs`. The service then exits and relies on
its authenticated retirement path. The correct qualification boundary is
therefore exact service retirement and lease settlement. The ordinary
protected unmount denial must remain in place.

`kernel/src/vfs_n1j_test.rs` withdraws the registration across every parent
bound to that registration. The normal VirtIO lease retirement path waits for
the exact service image to retire before its transport barrier; already fenced
or interrupted release cases take a different path. An independent parent
shares the authority failure if it is attached to the same registration.
Guest evidence is still needed for stale requests, existing callers, new
ordinary admission, each parent's final accounting, and absence of fallback.

## Shutdown accounting

The prior I/O fixture waited for both consumers and eight service close
acknowledgements. Its pre-poweroff inventory sampled the boot lease as
**active and committed** and the non-boot lease as **vacant**, with no
outstanding commands, mapping users, retained command data or pending
flushes. VirtIO retained 20,480 bytes of DMA memory per parent; this is not
reclamation. See the [prior I/O results](vfs-native-protected-boot-io-results.json).

`sys_powerctl(0)` in `kernel/src/arch/x86_64/syscall.rs` calls ACPI directly.
There is no intervening filesystem synchronization, protected attachment
retirement, or final lease accounting in that path. Idle transports and a
natural QEMU exit cannot establish any of those transitions. A shutdown
correction needs to synchronize the service-owned filesystem while its
authority is still valid, then complete protected retirement and confirmed
transport settlement before S5. A confirmed intact idle transport may retain
its memory; an uncertain transport needs explicit fencing and separate
accounting.

## Constructor readiness and guards

The two temporary `Fat32::mount` sites in `kernel/src/main.rs` validate
candidate partitions and read the selected volume through a borrowed
bootstrap view. They need to remain read-only and scoped to bootstrap.
C2J3A excludes the persistent `init_kernel_vfs` constructor; earlier
coordinated candidates without that feature can still take it when the parent
is eligible. Production retains that boot constructor and the manual/fstab
constructor in `storage::mount`. Ordinary candidate VirtIO and USB storage
use service ownership on the coordinated routes. The test-only partition
remount is a separate caller, excluded in the protected candidate.

Global runtime FAT constructor retirement still needs all supported candidate
boot profiles to hand off eligible boot media, production to replace its boot
and manual/fstab producers with authenticated service publication, and the
legacy partition remount fixture to move to the service contract or be
retired. Verify rejected preparation, discarded publication, authority loss
and shutdown before removing the constructor branches. Topology, capacity and
mapping migration remain separate.

Both unchanged guards **FAIL**. The strict inventory contains 71 references.
The no-growth check finds four sites outside the baseline:

| Historical site | Remaining role |
| --- | --- |
| `storage::mount` | Persistent FAT constructor for eligible legacy manual/fstab mounts. |
| `linux_procfs::mountinfo_snapshot` | Kernel graph snapshot for legacy Linux procfs callers. |
| `sys_linux_statfs` | Capacity lookup against the kernel graph for legacy callers. |
| `process::mmap::sys_mmap` | Private file mapping preload from a kernel VFS description. |

The full inventory is stored in the guard logs indexed in the
[results](vfs-protected-boot-settlement-results.json). Guarded ordinary boot
and historical C2C checksum verification are **BLOCKED**; the latter still
requires the original manifest. Historical guest runs and failed attempts
remain separate from this audit.
