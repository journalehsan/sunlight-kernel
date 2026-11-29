# VFS-C2K4 coordinated production root and storage cutover

**PARTIAL. Production activation is BLOCKED.**

The existing coordinated configuration now routes init's ordinary file I/O
through the root and cwd authenticated by the VFS registration handshake.
The same retained namespace covers init, StorageCtl and children published
by Native spawn or the service spawn capability. VFS and TTY still start
directly from embedded images. Init services their nameserver traffic while
waiting for VFS registration and during the fstab child wait.

Init publishes the protected boot or trusted state attachment, then runs the
ordinary `storagectl fstab` command. It holds base-service admission on a
failed required mount and continues serving the nameserver. StorageCtl still
reports a missing optional PARTUUID and optional automatic mount failures
through its existing diagnostics. The kernel's existing child-publication
check independently requires committed mount ownership.

StorageCtl enumerates devices from the block registry without taking the
kernel filesystem lock. In the coordinated configuration, mount inventory
and withdrawal terminate at the Ring 3 owner. The storage inventory includes
device-backed attachments, allowing fstab's exact source-and-target lookup to
iterate past the source-less Downloads mount. When fstab claims the first
VirtIO parent, the boot scan transfers the settled transport to the same
per-parent lease machinery and leaves extent selection and publication to
StorageCtl. Protected parents remain fenced from manual mount requests.

Embedded executables retain their existing identity. Ordinary retained
Native spawn and Native/Helios exec can acquire mutable sources beyond
Downloads through the existing execute-permission check, bounded snapshot,
copied positional reads and close transaction. The coordinated release
build also uses the existing service-backed private mapping path. Allocation
fault injection stays gated to debug qualification.

## Ownership gates

| Guard | Before | After |
| --- | --- | --- |
| Strict inventory | FAIL, 71 references | FAIL, 71 references |
| No growth | FAIL, 4 findings | FAIL, the same 4 findings |
| Ordinary guarded boot | BLOCKED | BLOCKED at the unchanged no-growth check |

The [results ledger](vfs-coordinated-production-root-cutover-results.json)
includes the complete before and after inventories with source locations.

- `storage::mount` still constructs persistent FAT for the current
  production StorageCtl route. `init_kernel_vfs` still constructs the
  production runtime root and its persistent FAT attachment. The coordinated
  StorageCtl paths stop at Ring 3, but the source still contains both
  constructors.
- `linux_procfs::mountinfo_snapshot` and `sys_linux_statfs` still serve
  legacy callers from kernel topology and capacity. The coordinated path
  uses the existing copied mount observation protocol.
- `process::mmap::sys_mmap` still populates mappings for legacy file
  descriptions. The coordinated release path retains service descriptions
  through private population.
- `persistent_boot_mount::reserve` still requires the qualification PCI
  selector and disposable marker for secondary VirtIO parents.
  `vfs_n1j_test::install_inner` still requires one CPU for retained VirtIO
  setup. Ordinary hardware discovery and SMP transport qualification remain
  activation blockers.
- The temporary partition eligibility probe and bounded boot FAT share
  reader in `init_block_and_fat` supply bootstrap data. Compressed boot
  resources and directly embedded bootstrap binaries supply immutable data.
  These have a different lifetime from the persistent kernel FAT
  attachments.

## Qualification

See the [results ledger](vfs-coordinated-production-root-cutover-results.json)
for fresh evidence under `target/vfs-c2k4`, preserved failures, and the
individual acceptance statuses. The startup capture uses the normal init
base-service path within the existing coordinated build. The separate
application and shutdown runs use the existing isolated fixtures.

The protected I/O runner checks both Native and Helios private mappings
against file bytes, then verifies that a private write survives descriptor
close without changing the file. The Helios workload also checks
`/proc/self/mountinfo` and FAT `statfs`. The Native workload's executable
is staged under `/tmp`, and the Helios executable remains under Downloads.
The workload retains its rename-stable directory and cwd checks.

```sh
SUNLIGHT_VFS_SHARED_NAMESPACE_TEST=1 SUNLIGHT_VFS_C2B_PCI=00:0b.0 \
  cargo build --offline -p sunlight-kernel --release --features vfs_c2j3a_native_io_test
python3 tools/test_vfs_protected_boot_io.py \
  target/x86_64-unknown-none/release/sunlight-kernel target/vfs-c2k4-repro \
  --shared-namespace --busy
```

In the normal init startup capture, the configured first and second
VirtIO parents committed at `/mnt/parent-a` and `/mnt/parent-b` before
init launched any base service. With the second required parent absent,
the first mount committed, TTY reached login readiness, and init held
base-service admission. The extracted FAT extents passed independent
`fsck.fat -n` and byte comparisons with the disposable originals. This
capture uses the existing C2J1B fstab resources and the coordinated build
with `vfs_c2j3a_candidate,vfs_c2j1b_native_test`.

The two-boot KV fixture continues to use the actual `sunlight-kv` daemon and
validates the records on the closed image. The daemon's legacy log check
still requires offline import before persistent activation when either
legacy log has data. The normal startup capture stops at supervisor and
daemon readiness. End-to-end S5 and exact resource settlement come from the
separate application, storage and KV guests.
