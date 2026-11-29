# VFS-C2K4D: Legacy regular-file descriptor producer retirement

**PARTIAL. Production activation is BLOCKED.** The existing coordinated
configuration compiles out the ordinary legacy OPEN producer, StorageCtl FAT
constructor, and Helios private mmap reader. The ordinary production
configuration still contains all three. This does not complete C2K4D.

Native OPEN and Helios open converge in `open_resolved_path`. Helios openat
uses `service_open_at` for a relative path with a service directory token;
the remaining paths converge in `open_resolved_path`. In the coordinated
build these paths reuse authenticated publication, return an I/O error without
an applicable route, and have no legacy OPEN fallback. Synthetic procfs and
Helios null descriptors retain their separate paths. StorageCtl continues
through the existing leased Ring 3 attachment transaction. The existing
D2A/D2B service transaction supplies private mapping population before
`process::mmap::sys_mmap` is reached. Anonymous and shared mappings still
use their existing kernel paths.

Retained spawn rejects a private child containing a legacy VFS descriptor
before staging publication. The diagnostic identifies the parent, child,
descriptor number and backend handle. This conservatively includes legacy
directories. No live description is converted or invalidated. The opt-in
Native C capture producer remains a separate fixture and has not been migrated.

Production still needs a cold-boot transition covering all ordinary callers,
the startup kernel tmpfs and early boot FAT attachment in `init_kernel_vfs`,
and runtime storage parents that lack the required service transport. The
existing secondary VirtIO selection and qualification restrictions do not
establish that ordinary production hardware can publish its required mounts.
Production protected staging also still uses its legacy backend. No production
producer or filesystem owner was deleted from the source inventory.

Both unchanged guards **FAIL**: 69 strict references and two no-growth findings
before and after. The historical matches remain the FAT constructor in
`storage::mount` and the direct kernel namespace access in
`process::mmap::sys_mmap`. Some source locations moved. Mountinfo and statfs
retirement remain in place. See the [results ledger](vfs-legacy-descriptor-producer-retirement-results.json)
for the exact inventories and separate evidence for each build and guest.

The source-built coordinated guest passed at 1, 2 and 4 vCPUs. The shared
namespace workload exercises ordinary Native and Helios opens, directory
and cwd identity, private population and isolation, inherited stdio, and
zero remaining stdio references. The runner verifies exact closed-image
payloads and whole-image changes in addition to running independent
`fsck.fat -n` on both FAT images. This does not cover the standalone C1E12
replay, a deliberately inherited legacy descriptor, or the full mmap
exit/exec settlement matrix. Those gates remain unqualified.
