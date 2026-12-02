# HELIOS-QT-14: immutable runtime generation

**PARTIAL.** The Ring 3 VFS now has a sealed, page-backed publication
primitive. The release publication gate still lacks a deployment caller with
a kernel-authenticated publication capability. Shared mmap and Qalculate were
not run.

The authenticated FAT lease admits sector writes; a read-only open or an
extent check alone cannot exclude overlapping writers or raw device access.
This change chooses separate tmpfs backing. The deployer must initialize a
new inode with the intended bytes and validate provenance before acceptance.
Once published, ordinary opens and reads use that inode. The source file and
its storage transport have no reference to these pages. Trusted SunApp
selection and executable snapshots do not freeze library files. Native SHM
and Helios memfd can retain frames for their own objects; neither identifies
this VFS inode or authenticates its backing for VM.

[Publication](../../sunlight-fs/src/tmpfs.rs) checks the exact staging handle
and mount, prepares the destination name, asks the Ring 3 owner to authorize
commit, then seals and renames under the mounted VFS lock. The same lock
serializes mutations through the service. A denied commit leaves the staging
inode writable and leaves the destination unchanged. The seal is inode-wide.
Write, reserve and truncate reject old and new handles; the anchored open
rejects new write access. Ordinary unlink and rename cannot replace the
published name. A later authorized publication can replace it with a
different inode. Explicit retirement requires a descriptor of the currently
named generation. Withdrawal removes the name and keeps open references
until final close. The service entry point checks the active registration and
descriptor owner. Its local callback is a trust boundary for a future
deployment caller; it is not a copied IPC operation or a capability verifier.

The pages and inode are charged to existing finite tmpfs mount quotas (64 MiB
and 4,096 inodes by default). Replacements and retired inodes consume quota
while retained. The 18,664-byte host fixture uses five data pages and one
page-index frame, plus bounded path and inode metadata. Ring 3 owns the
namespace and seal. This change adds no kernel deployment or filesystem
policy, block lease, frame export, or VM path.

The host fixture passed for denied publication, descriptor aliases, stale
identities, replacement, retirement and exact frame accounting, including a
partial staging allocation failure. A second host fixture passed for
registration-scoped descriptor ownership, commit denial and ordinary read and
write-open behavior. Direct device I/O, authenticated guest publication,
provenance, release shutdown and application regressions have no fresh guest
evidence. Both unchanged ownership guards passed before and after.

The next gate needs a release deployment caller that binds publication
authority to the exact object, destination and authenticated generation,
followed by the generic guest mutation and retirement checks. Then the VFS
needs a bounded frame export and a separate lifetime reference for each
admitted view, with mount and service epoch binding. VM admission must enforce
the read-only ceiling and EOF behavior, retire translations before releasing
references, and qualify rollback and retirement before running Qalculate.
See [QT-14 results](helios-qt-runtime-generation-results.json) and the
[QT-13 ledger](helios-qt-immutable-runtime-mapping-results.json) for the
recorded failures and incomplete gates.
