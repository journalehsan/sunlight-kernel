# VFS-C2J3A: Protected boot FAT handoff

**PARTIAL.** An isolated candidate boot committed the selected first VirtIO
volume at `/boot` through N1D before fstab and ordinary service launch.
Production defaults are unchanged. Full native acceptance remains open.

`vfs_c2j3a_candidate` takes the device out of the legacy VirtIO cell after
the read-only FAT borrow ends and transport settles. The existing per-parent
authority records the registry parent and extent, media generation and selected
target. The exact supervised init image requests the handoff without providing
a source or target. Lease acquisition checks the authenticated VFS registration
and checks the protected target and extent again against the pending request.
Ordinary StorageCtl cannot acquire the boot parent. The service keeps the mount
protected and retains the trusted `/state` user-storage policy. Committed live
publication is required for ordinary admission where the existing readiness
gate applies. Fstab and TTY retain their independent startup paths.

Candidate retirement excludes the persistent constructor in `init_kernel_vfs`
and the legacy partition qualification remount. `storage::mount` remains in
source and rejects the boot parent in this candidate. The temporary FAT probes
and the Phase 3.5 share remain; they do not own the runtime mount. Limine
continues to supply immutable boot resources.

The isolated uncompressed boot recorded parent 1, source 1, extent
`0+131072` sectors, lease 1, and epoch 1. Commit preceded fstab completion.
The transport retained four queue pages and one bounce page (20,480 bytes);
zero of these bytes were reclaimed. The disposable image had the same SHA-256
after the VM exited via host timeout. This does not qualify guest poweroff,
an ordinary file read, authorized writes, or exact post-service-loss accounting.

Both ownership gates still fail with 71 references and four no-growth findings:

| Finding | Remaining source dependency |
| --- | --- |
| `storage::mount` | Legacy manual/fstab FAT constructor. |
| `linux_procfs::mountinfo_snapshot` | Legacy kernel mount topology. |
| `sys_linux_statfs` | Legacy kernel capacity lookup. |
| `process::mmap::sys_mmap` | Legacy mapping of readable kernel descriptions. |

The ordinary boot runner stops at its unchanged no-growth gate before QEMU.
The historical C2C checksum is **BLOCKED** pending its original manifest.
The C2J2C initially unreserved raw, unauthorized first reservation and
injected native publication failure cases remain **NOT_RUN**.
See [results](vfs-protected-boot-fat-handoff-results.json) for evidence boundaries.
