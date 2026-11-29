# VFS-C2K7E1: Helios directory enumeration and Btop recovery

**PARTIAL.** Ordinary Helios directory enumeration passed on tmpfs and
persistent FAT. The unchanged bundled Btop rendered its interactive dashboard
after authenticated root login and quit normally with `q`. Btop's own
filesystem-capacity display and a pathname-correlated syscall trace remain open.

The Helios adapter validates write access to the output range and submits a
bounded copied request using the retained descriptor token and registration
epoch. Ring 3 authenticates the description, checks read access, and owns
the shared directory position and entry identities. It stops before an entry
that cannot fit and advances only over complete records. FAT reads the
authenticated directory cluster and uses the existing live object identities;
tmpfs enumerates the retained inode. Helios translates the returned records to
aligned Linux dirent64 entries. No path OPEN or fallback occurs.

Hosted tests establish empty and populated reads, exact short-buffer retry,
long names, types, rename with replacement at the old name, duplicate cursors,
EOF, bad descriptors and backing handle settlement. The guest workload
checks real Linux syscall 217, record alignment, continuation cookies, types,
duplicate and close behavior, small buffers and EOF on `/root` and `/mnt`.
The guest also passes independent authoritative mountinfo and statfs checks,
private mmap, the shared Native/Helios workload and persistent KV.

The [preserved failure](vfs-dual-protected-storage-btop-closure.md) first
reported a theme-directory iterator OPEN error. The subsequent CPL 3 HLT
was reached through abort and produced status 139. C2K7E corrected the OPEN
route; C2K7E1 adds enumeration. In the fresh trusted-state run, the shell
launched Btop as PID 40 and recorded normal status 0. The dashboard capture
shows CPU, memory, and process telemetry and a disk pane with swap only.
The fresh trace does not establish specific calls, flags, errno values, or
live directory contents for `/root/.config/btop/themes`, nor Btop's own
mountinfo and statfs consumption. No termination fault was suppressed.
The 3 MiB per-copy and 6 MiB aggregate executable ceilings remain unchanged.
An exact per-Btop acquisition census was not captured.

The guarded trusted-state run shut down through ACPI S5 with zero open
descriptions, refs, active leases or unresolved parents. The independent
closed-image checks verified both FAT images and the exact expected payloads.
Both parents retained 20,480 bytes of device DMA each. The runner still
reported its missing protected `/boot` assertion while `/state` was
protected. Dual protected storage remains **BLOCKED**; the single-target
contract and historical traces are preserved.

Logs and framebuffer capture: `target/vfs-c2k7e1/guest-trusted` and
`target/vfs-c2k7e1/guest-trusted.log`. Earlier fresh attempts stopped at QMP
socket creation in the sandbox and KV admission in a build without the
existing `SUNLIGHT_TRUST_LEGACY_STATE=1` opt-in, respectively.
See the [results ledger](vfs-helios-directory-enumeration-btop-recovery-results.json)
for the remaining evidence gaps.
