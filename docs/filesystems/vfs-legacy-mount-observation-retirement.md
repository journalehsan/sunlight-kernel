# VFS-C2K4B: Legacy mount observation retirement

**PASS** for source retirement; **PARTIAL** for milestone qualification.
Both Linux observation entry points now use the authenticated copied VFS
operation. The kernel procfs code still owns process identity, descriptor
installation and rendering of synthetic process files. It no longer reads
the kernel mount table. Linux statfs no longer resolves a path or reads
FAT capacity through the legacy kernel VFS.

The service resolves observations from the caller's retained root and cwd
using the active registration. Mountinfo lists committed attachments with
epoch-qualified IDs, parent relationships and Linux path escaping. Statfs
resolves the existing path and samples its mount incarnation under the
same service namespace lock. FAT reports its allocation count; tmpfs
reports the allocation quota and charged pages of its actual backend.
After withdrawal, an existing mountpoint directory belongs to the underlying
filesystem; a missing child returns ENOENT.

The copied continuation returns to the scheduler before waiting and checks
the active registration, caller binding, credentials and original request
on completion. Pulling a mount publication, withdrawal or shutdown
settlement invalidates completed observations before the service can change
the topology. An unavailable authoritative binding returns EIO. No
prepared attachments or fallback values are exposed.

Both unchanged guards still **FAIL**. Strict inventory drops from 71 to
69 references; no-growth drops from four findings to two. The remaining
findings are legacy private mapping population in `process::mmap::sys_mmap`
and persistent FAT construction in `storage::mount`. Ordinary production
activation is **BLOCKED**. The coordinated transition provides retained
caller bindings; the legacy production route cannot supply authoritative
observations of its own namespace.

The fresh isolated I/O matrix passed at 1, 2 and 4 vCPUs over ordinary
VirtIO discovery, and in a one-vCPU mixed VirtIO/USB guest. Native verified
committed mount identity, independent attachment, withdrawal, protected
boot I/O, file synchronization and busy shutdown retry. Helios read
mountinfo and checked protected boot FAT, tmpfs root accounting and a missing
path through the Linux ABI. The shared namespace and mutable executable
workload completed, and the verifier checked both closed FAT images after
service settlement and S5.

Separate fresh guests verified required fstab readiness at 1, 2 and 4
vCPUs, independent TTY readiness with a required disk missing, two-boot
KV recovery and authorization, and unexpected VFS retirement. Direct
Helios capacity observations on the manual attachment and trusted
`/state`, and Linux ABI calls after service loss, are **NOT_RUN**.
Btop dashboard qualification is **BLOCKED**: the TTY replay reached
login readiness but did not enter an authenticated shell. The Btop
binary and its disk display were left unchanged.

The [results ledger](vfs-legacy-mount-observation-retirement-results.json)
records exact guard inventories, current qualification by gate and
preserved intermediate failures. Earlier C2K4A evidence is unchanged.
