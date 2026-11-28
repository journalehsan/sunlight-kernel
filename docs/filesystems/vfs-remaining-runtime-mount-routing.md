# VFS-C2J2C remaining runtime mount routing

The coordinated candidate routes registered non-boot VirtIO and USB FAT
requests through authenticated StorageCtl preparation and publication,
including parents that have no automatic reservation. Production defaults
are unchanged. The milestone remains **PARTIAL** while guarded boot is
blocked and parts of the native matrix remain unexecuted.

Manual StorageCtl and init's fstab pass share the same mount syscall. Its
former split tested whether the parent was already reserved. Unreserved
requests entered the kernel FAT constructor if the source belonged to the
singleton legacy VirtIO or USB disk and passed the target and fstab fences.
Additional registered VirtIO or USB parents without a retained transport
could not construct FAT: the legacy transport lookup rejected them.

The candidate retains eligible non-boot transports in the existing
per-parent authority even when automatic policy cannot select an extent.
VirtIO still requires the configured PCI list, disposable marker, unique
BAR and supported write/flush geometry. USB uses the boot-discovered LUN
and requires a successful flush. Missing aliases, unsupported extents,
unavailable transport and missing service fail without kernel FAT fallback.
Automatic selection remains independent of later explicit reservations.
Configured source UUIDs retain their target restrictions, and fstab
continues to reject ambiguous UUIDs before making a mount request.

StorageCtl checks the caller's existing mount authority before dispatch.
Lease admission rechecks the live registration and originating caller,
then resolves the exact registered extent against the physical parent.
Under the existing binding lock it rejects an active or settling lease
and acquires whole-device ownership before recording the selected extent.
Native block I/O remains bounded by that extent. The existing receipt,
N1D commit, preparation abort, withdrawal acknowledgement and settlement
paths publish and retire the mount. An idle retained parent is distinct
from a live mount or lease. The protected first VirtIO parent never enters
this ownership transfer.

| Ownership finding | Remaining dependency |
| --- | --- |
| `storage::mount` | Candidate runtime construction is limited to the registered first VirtIO boot parent, subject to existing fences, supported source rights and target checks. The early fencing probe reaches the function but cannot construct FAT for non-boot parents. Production retains manual/fstab routes for its singleton legacy controllers. |
| `linux_procfs::mountinfo_snapshot` | Service FAT uses the authoritative mount graph; legacy caller topology still reads kernel VFS. |
| `sys_linux_statfs` | Service FAT uses service capacity; legacy caller capacity still reads kernel VFS. |
| `process::mmap::sys_mmap` | Service descriptors use service-backed positional reads; legacy readable descriptions still use kernel VFS. |

The first-disk FAT probe and borrowed bootstrap share still construct or
open FAT at boot. `init_kernel_vfs` owns persistent boot FAT at
`/boot`, `/state` or `/mnt` when the existing boot policy selects it.
The opt-in storage partition qualification still constructs FAT for its
remount. The unchanged final-removal and no-growth gates each **FAIL**
before and after: 71 references in both inventories and the same four
no-growth findings. Ordinary guarded boot and the historical C2C checksum
are **BLOCKED**; the original C2C manifest remains unavailable.

The new isolated mixed MBR manual fixture and mixed GPT fstab fixture
both **PASS**. Both start with unreserved USB and VirtIO bindings. The
verifier checks first reservation, exact acquired extents, committed
publication, simultaneous independent parents, mount inventory, Linux
mountinfo/statfs, withdrawal acknowledgement before reattachment, persistent
readback, and independent closed-image FAT integrity and payloads.

For reproduction, use the established C2J1A native service with
`vfs_c2j2c_native_test`, then the C2J1B native service with
`vfs_c2j2c_fstab_test`. Run `tools/test_vfs_n1h.py --c2j2c-usb --kernel <elf>`
for manual MBR and add `--c2j1b-native` for configured GPT.
The [results index](vfs-remaining-runtime-mount-routing-results.json)
distinguishes new evidence, omitted checks and retained failed attempts.
