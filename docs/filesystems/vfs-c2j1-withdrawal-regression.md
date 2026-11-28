# VFS-C2J1: C2B withdrawal regression

The C2B regression passes with both FSInfo variants. The C2J1 per-parent
ownership and automatic publication work is incomplete.

The two original C2J failures remain recorded in
`vfs-runtime-fat-backend-retirement-results.json`. Both guests reported
the expected live Linux mount identity and FAT capacity. Native StorageCtl
withdrew the attachment, settled the lease, and recovered the exact mmap
payload after reattachment. The Linux fixture already checked for both
the absent mountinfo row and the withdrawn file's statfs error. However,
the native fixture could reattach or terminate the service without waiting
for Linux to observe the withdrawn state. The verifier correctly rejected
the missing evidence.

The Linux fixture now acknowledges withdrawal only after the existing
checks pass. The native fixture waits for that acknowledgement after the
first successful withdrawal and before reattachment. No kernel storage
transaction or verifier was changed.

| FSInfo | Result | Fresh artifacts |
| --- | --- | --- |
| Unknown | PASS | `target/vfs-c2j1/native-unknown.log`, `target/vfs-n1o-qemu-6b9d0gv8/serial.log` |
| Populated | PASS | `target/vfs-c2j1/native-populated.log`, `target/vfs-n1o-qemu-qs5dq3kt/serial.log` |

Both runs used the unchanged isolated `--c2b` harness, one vCPU, a
read-only boot image and disposable MBR storage. Both passed the
closed-image checks and emitted exactly one Linux withdrawal confirmation.
Each retained 20,480 bytes for its single qualified transport. Multi-device
retention and aggregate accounting are NOT_RUN.

Both unchanged source audit modes fail before and after. The inventory
remains at 71 references, with four sites outside the migration baseline:

- `storage::mount`: Still reachable through legacy StorageCtl for unreserved
  VirtIO and USB; the reservation check also exercises this entry point.
- `linux_procfs::mountinfo_snapshot`: Legacy topology remains reachable.
- `sys_linux_statfs`: Legacy capacity remains reachable.
- `process::mmap::sys_mmap`: Legacy readable descriptions remain reachable.

No constructor caller was retired. Boot FAT probing and persistent boot
namespace ownership remain in `kernel/src/main.rs`. The ordinary guest
guard was not bypassed. Raw and GPT qualification, multi-device
qualification, parallel descriptor tests, and the three kernel release
builds are NOT_RUN for this change. Historical C2C checksum verification is
BLOCKED: no original manifest was found.
