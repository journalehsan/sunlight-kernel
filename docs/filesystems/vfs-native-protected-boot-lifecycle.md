# VFS-C2J3A-Native: Protected boot filesystem lifecycle

**PARTIAL.** A fresh source-built C2J3A guest published the selected raw FAT
volume, reached the login screen, and powered off through the guest ACPI
path. Both disposable images passed closed-image checks. Ordinary boot FAT
access and ownership settlement at service loss and shutdown remain open.

The original `target/vfs-c2j3a/protected-serial.log` reached login readiness
and normal service activity. It records no poweroff request;
`protected-qemu.log` records termination by host timeout. The fresh run selected
Shutdown in the guest login screen using keyboard input over QMP. TTY,
the native power syscall, and the ACPI S5 write are visible in serial, and QEMU
exited successfully. The evidence supports incomplete orchestration of the
original run; it does not rule out defects in filesystem teardown. The original
traces were preserved.

The run used one vCPU and two isolated 64 MiB VirtIO FAT images. Registration
epoch 1 authenticated before parent 1, source 1, extent `0+131072`, lease 1
committed, before fstab completed. The raw image selected `/boot`. Both images
passed independent `fsck.fat -n`, byte comparison, and exact closed-image
`HELLO.TXT` comparison. That comparison is host evidence. There was no guest
readback of that file, authorized write, or demonstrated independent I/O on
the second parent. An earlier attempt was stopped before boot by the sandbox
denying QMP socket creation; its logs remain in the separate `smoke` directory.

The fresh serial trace accounts for 20,480 bytes retained for the boot transport
at handoff (four queue pages and one bounce page). The shutdown request invokes
ACPI directly. The smoke run does not establish shutdown-time description,
bootstrap reference, active lease, block request, mapping user, or pending
sync counts, nor confirmed transport settlement or DMA reclamation.

Source inspection: the bootstrap read borrows the selected FAT volume and has a
separate read-only boundary. The protected selection is `/boot`, `/state`, or
`/mnt` according to volume kind. Init's handoff takes no caller-supplied source
or target; acquisition checks the request, registration, extent, exact target
and transport state. Protection prevents withdrawal. The transport lease has
read and write rights; protection is not a read-only flag, and ordinary
modification remains subject to filesystem authorization. The service has an
explicit trusted `/state/users` initialization path. Native denial, authorized
updates, alternate placements, stale receipts, failed publication, uncertain
transport, precommit admission and service loss still need direct probes.

Both unchanged ownership gates **FAIL**: 71 references and four additions
against the reviewed baseline. Ordinary guarded boot is **BLOCKED**.

| Source | Current reachability |
| --- | --- |
| `storage::mount` | Legacy manual/fstab fallback. In C2J3A the first VirtIO parent is refused here; other parents are routed to service preparation or rejected, with a second constructor fence in `storage::mount`. Earlier candidates retain legacy boot construction and production retains manual/fstab and boot producers. |
| `linux_procfs::mountinfo_snapshot` | Linux procfs mountinfo uses the kernel graph for legacy callers; admitted routed callers use the service observation path. |
| `sys_linux_statfs` | Routed callers use service capacity; remaining callers resolve against the legacy namespace and sample capacity from the kernel graph. |
| `process::mmap::sys_mmap` | Linux nonanonymous private mmap of a readable kernel VFS description still preloads from the kernel graph; supported service descriptions use the separate eager service path. |

C2J3A excludes the persistent constructor in `init_kernel_vfs` and skips the
legacy partition qualification remount. Its temporary FAT access and Phase 3.5
share do not own the published attachment. Other coordinated feature
combinations without C2J3A still retain eligible legacy boot constructors.
Global retirement requires migration of the remaining manual/fstab and boot
producers, ordinary caller admission, a shared authoritative topology and
capacity view, and migration of remaining kernel-owned regular-file mappings
with descriptor and mapping settlement verified. No production routing was
changed.

See [results](vfs-native-protected-boot-lifecycle-results.json) for the fresh
evidence inventory. Historical C1E10–C1E12 preserved-ELF replays are separate
from a fresh full run of their matrices. The original C2C checksum is **BLOCKED**
pending the original manifest.
