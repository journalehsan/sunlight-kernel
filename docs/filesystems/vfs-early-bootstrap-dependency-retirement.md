# VFS-C2K6D: Early FAT and bootstrap dependency retirement

**PARTIAL overall.** Kernel FAT mount and payload staging are retired.
Strict ownership still **FAILS** (16 → 14). No-growth **PASSES** (0 → 0).
Normal guarded boot remains **BLOCKED**. Both guards and their baseline are unchanged.

The [results ledger](vfs-early-bootstrap-dependency-retirement-results.json)
records every before and after finding. The initial 16 findings split as follows:

| Initial source | Count | Reachability, owner, and disposition |
| --- | ---: | --- |
| `main.rs:2601` | 1 | Early VirtIO FAT mount per candidate. Removed; kernel registers validated extents and selects a unique implicit candidate from partition metadata. Ring 3 validates FAT on authenticated attachment. |
| `main.rs:2657` | 1 | Early FAT mount before device publication and two staged test reads. Removed with the read-only share page and its separate server handle table. |
| `syscall.rs:6471,8405,8694,11804,11847,11888` | 6 | Obsolete runtime fallback for legacy cwd resolution, Helios access and readlink, directory sync, chmod and chown. Reachable dispatch or fallback paths, but their namespace slot is empty. Remain for separate API retirement; runtime filesystem policy belongs to VFS. |
| `main.rs:2280` | 2 | Same empty global slot matched as both namespace reference and type. Retained by the fallback code; no producer populates it. |
| `memory/tmpfs.rs:41` | 1 | Feature-gated kernel tmpfs resource limit fixture. Ordinary boot does not run it. Retained for migration to an isolated service fixture. |
| `storage_partition_test.rs:2,17,71,73,74` | 5 | Historical partition remount and persistence fixture. The file has no module declaration in current kernel source. Retained pending reconciliation of its original coverage with service-owned storage fixtures. |

None of the 16 sites supplies an essential immutable bootstrap image. The
kernel still loads embedded init, VFS and TTY images and maps the existing
Limine resource archive into VFS in compressed builds. Init's protected
attachment and required fstab barriers precede ordinary service admission.
Mutable executable acquisition continues through authenticated VFS. No
additional image or archive is embedded. The retained LBA 0 read preserves
transport diagnostics and the opt-in trusted state label; it does not mount
the filesystem. Configured PARTUUID selection still takes priority. An
ambiguous implicit partition selection now fails closed based on partition
metadata; a disk with multiple candidates needs explicit configuration.

The Phase 3.5 payload and missing-file checks now run through ordinary
authenticated system calls in the protected boot guest. The harness checks
exact payloads, close acknowledgements, shutdown settlement and both closed
FAT images. The historical standalone Phase 3.5 serial recipe still expects
the retired staging markers; use the protected boot workload for current
coverage. Historical logs and fixtures remain available.

Fresh isolated BIOS guests passed at 1, 2 and 4 vCPUs; UEFI passed at 2 vCPUs.
These runs cover authenticated registration, namespace readiness, protected
attachment, fstab, TTY, ordinary login service startup, mutable Native and
Helios executables, inherited stdio, private mappings, file sync and orderly
settlement. The UEFI attempt with a combined ROM created a firmware
`NvVars` file on FAT and failed exact-image comparison. The rerun used a
separate disposable firmware variable store and passed that same comparison.
Persistent trusted KV passed a two-boot recovery and closed-image audit at
1 vCPU. Binding-loss settlement passed at 2 vCPUs.

Compressed optical boot is **PARTIAL** at 2 vCPUs on BIOS and UEFI. Both
guests acquired the Limine archive, initialized the VFS inventory and
reached init's namespace readiness barrier. The broader prototype gate
timed out waiting for its later session service and bundle markers.

Focused hosted filesystem, storage, IPC, VFS, registration and scheduler
checks passed, including 21 parallel descriptor tests. Ordinary, isolated,
service-loss and compressed release builds passed, plus the no-default-features
check. The earlier 94/94 Native C/C++ acceptance and its append and worker
alias evidence are preserved without repeating that matrix. Broader hosted
libc failures and stalls remain unresolved separately.
