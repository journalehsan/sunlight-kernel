# VFS-C2J1A: Independent VirtIO parent bindings

**PARTIAL.** The candidate kernel and service implement independent
bindings for eligible registered VirtIO parents. Hosted tests verify
concurrent N1D attachments and independent settlement. The physical
two-parent guest acceptance criterion remains unqualified.

The opt-in `SUNLIGHT_VFS_C2B_PCI` allowlist accepts comma-separated PCI
functions. The PCI addresses are used only at boot to limit probing to
disposable devices. The existing checks exclude the boot function and
conflicting BARs, and require a disposable marker, 512-byte geometry,
write support and flush support. Candidate parents and aliases are
registered before resolving configured PARTUUIDs. Each parent independently
selects one configured extent or one eligible manual raw/MBR/GPT extent.
Multiple configured extents on the same parent and ambiguous PARTUUIDs
are refused.

The former single queue slot now holds one transport binding per reserved
parent. Each binding holds the registered parent and extent, the existing
media and lease authority for that queue, the authenticated registration,
and its preparation, active lease and settlement state. StorageCtl resolves
the source against the registered extent; replies, publication and
cancellation correlate registration, caller and cookie. A globally unique
opaque wire generation routes block syscalls to the active lease for the
authenticated service image. The internal lease still belongs to its
original authority and media generation. Geometry, reads, writes and flush
revalidate the selected registry extent, and sector requests are bounded to
that extent. Withdrawal and exact-image retirement walk the affected
bindings and preserve the existing settlement or fencing rules. Reserved
parents and aliases remain unavailable to the legacy constructor on service
loss.

The service now retains multiple preparations by caller and cookie.
Publication and withdrawal use the existing N1D mount identifiers and
transactions. Configured readiness checks every required configured mount.
There is no automatic mount publication.

Hosted coverage includes two configured registered parents and two
authenticated FAT images mounted at once. The latter test checks distinct
mount identities, foreign lease and session rejection, distinct file
payloads, single-parent withdrawal, stale lease rejection after reattachment,
and independent settlement. These tests do not exercise PCI transport or
kernel syscall dispatch. The existing isolated C2B harness and verifier
exercise one disposable disk; no two-parent guest case was run. Closed-image
checks for both parents, guest service retirement with two live leases,
and measured retained DMA per transport and in aggregate are **NOT_RUN**.
The candidate logs queue and bounce addresses and totals for installed
bindings; those counters do not cover rejected probes or establish DMA
reclamation. The historical 20 KiB observation applies only to the single
C2B transport.

The corrected C2J1 withdrawal acknowledgement ordering, unchanged verifier,
and both prior FSInfo passes remain recorded in the
[C2J1 report](vfs-c2j1-withdrawal-regression.md). The original rejected
C2B results remain in the [C2J results](vfs-runtime-fat-backend-retirement-results.json).
Historical C2C checksum verification is **BLOCKED** because the original
manifest was not found.

The unchanged ownership gates still report 71 references and four
findings. No constructor caller or inventory reference was retired:

| Finding | Remaining dependency |
| --- | --- |
| `storage::mount` | Legacy StorageCtl still constructs FAT for supported USB and unreserved media. |
| `linux_procfs::mountinfo_snapshot` | Legacy mount topology remains reachable. |
| `sys_linux_statfs` | Legacy capacity remains reachable. |
| `process::mmap::sys_mmap` | Legacy readable descriptions remain reachable. |

The boot FAT probe, persistent boot FAT constructor, and partition remount
qualification constructor remain. The ordinary boot guard stopped before
QEMU. Production defaults are unchanged.
