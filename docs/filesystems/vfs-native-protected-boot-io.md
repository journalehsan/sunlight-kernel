# VFS-C2J3A-Native-IO protected boot filesystem access

**PASS** on the source-built candidate in run 8. Native and Helios file
assertions, eight service close acknowledgements, and the pre-poweroff checks
all completed before init requested ACPI S5. [Guest serial](../../target/vfs-native-protected-boot-io/run-8/serial.log#L410) ·
[Runner result](../../target/vfs-native-protected-boot-io/run-8.log)

The isolated qualification uses two disposable 64 MiB raw FAT32 images on
independent VirtIO PCI functions. Init publishes protected `/boot` through the
authenticated N1D transaction. After fstab, init starts the native `cat`
fixture through the existing C2D utility admission and waits for the reserved
success exit status. The fixture uses native pathname and descriptor syscalls.

## File access and write policy

The native consumer enumerates `/boot/PROBE`, resolves and stats
`/boot/PROBE/DATA.TXT`, opens it, checks descriptor metadata, reads all 46 bytes
and verifies EOF. It seeks to offset 2, verifies four bytes, closes the
description, and checks that the descriptor slot is gone. The kernel records
the installed service handle and the service acknowledges close. The legacy
kernel namespace reports zero persistent `/boot` attachments.

The native `ReadDir` and `ReadDirFrom` syscalls now use a bounded copied
directory request for callers already routed to the service. The request
uses the caller's retained namespace receipt and credentials. The service
checks directory permissions and enumerates under the same namespace lock.
The route retains the caller, receipt, path, offset and count across the
syscall continuation.

The existing `can_write` policy classifies `/boot` as protected, including
for UID 0. The service now applies that policy to a writable open of an
existing file on the protected `/boot` attachment, in addition to the
existing create and truncate checks. The fixture asserts `EACCES` on a plain
writable open of `/boot/PROBE/WRITE.TXT` and verifies that file's original
payload. This configuration exposes ordinary read-only access to `/boot`.
The lease's block transport retains its existing read, write and flush rights.

## Simultaneous mounts and shutdown

The protected extent committed as parent 1, source 1, epoch 1, wire lease 1.
The existing `storagectl` capability authenticated the separate N1D publication
of parent 2, source 2, wire lease 2 at `/mnt`. The ordinary consumer wrote and
read back all 16 bytes of `/mnt/OTHER.TXT`, reread both protected fixture files,
and checked pathname isolation. Init compared the same protected mount ID,
source and protection bit during coexistence and after withdrawal. The
withdrawal synchronized and released lease 2, then an ordinary consumer
verified pathname absence and read both protected fixture files again.

The Helios ELF entered via ordinary spawn with a committed inherited
namespace. It exercised Linux `newfstatat`, `openat`, `read`, `lseek` and
`close` on the protected file. It verified the complete payload and the same
selected range. The kernel installed a service description for the Helios
caller. Linux directory enumeration remained outside the file probe.

Immediately before requesting poweroff, init observed zero installed service
descriptions and references and eight successful service close acknowledgements.
There were zero outstanding block requests, transport requests, mapping users,
retained command data or pending flushes on either parent.

| Parent | Confirmed state before ACPI S5 | Retained DMA |
| --- | --- | ---: |
| Boot | Active, committed wire lease 1 and authority generation 3 | 20,480 bytes |
| Non-boot | Vacant after explicit withdrawal and release of wire lease 2 | 20,480 bytes |

QEMU exited successfully after the guest's ACPI S5 write. The host then ran
`fsck.fat -n` and checked exact payloads on both closed images. The boot image
was byte-identical. The whole-image comparison of the non-boot image found
only the replacement of the 16-byte test payload. FAT allocation, directory
metadata and boot sectors were byte-identical.
[Boot image verification](../../target/vfs-native-protected-boot-io/run-8/boot-fsck.log) ·
[Non-boot image verification](../../target/vfs-native-protected-boot-io/run-8/other-fsck.log)

## Ownership inventory

Both unchanged gates **FAIL**. The final removal gate inventories 71
references, comprising 51 kernel-global namespace references, 15 backend
construction references and five namespace construction references. The
no-growth gate reports the same four historical findings.

| Finding | Remaining dependency |
| --- | --- |
| `storage::mount` | Legacy kernel FAT construction remains reachable in eligible manual, fstab and non-candidate boot flows. |
| `linux_procfs::mountinfo_snapshot` | Legacy Linux callers still observe kernel mount topology. |
| `sys_linux_statfs` | Legacy Linux callers still obtain capacity from the kernel mount graph. |
| `process::mmap::sys_mmap` | The legacy private file mapping path still preloads from a readable kernel-owned description. |

Guarded ordinary boot and historical C2C checksum verification are
**BLOCKED**. The original C2C manifest was unavailable. Publication failure
compensation, service loss and shutdown-time ownership settlement are
**NOT_RUN**. The guest's pre-poweroff snapshot and ACPI exit are separate
observations. [Final inventory](../../target/vfs-native-protected-boot-io/ownership-final-confirmed.log) ·
[No-growth inventory](../../target/vfs-native-protected-boot-io/ownership-no-growth-confirmed.log)

## Regression and retained attempts

The host libraries passed 486 tests across the block layer, FAT, filesystem,
IPC and VFS service. The coordinated VFS service feature set passed 100 tests.
VirtIO passed 33, registration passed 121, and all 21 descriptor tests passed
with eight test threads. Production, C2J3A and compressed-resource C2J3A
kernel release builds passed. The 32 KiB kernel stack is unchanged.
[Host suites](../../target/vfs-native-protected-boot-io/host-final.log) ·
[Candidate service](../../target/vfs-native-protected-boot-io/candidate-host.log) ·
[Parallel descriptors](../../target/vfs-native-protected-boot-io/descriptor-final.log)

| Attempt | Status | Observed boundary |
| --- | --- | --- |
| 1 | **FAIL** | The admitted native utility reached legacy `ReadDir` and exited before the file assertions. |
| 4 | **FAIL** | Native file I/O passed. The Helios replacement image exited at its first `newfstatat` check after ordinary `exec`. |
| 5 | **FAIL** | Native boot and non-boot I/O passed and the non-boot lease was released. The subsequent broad StorageCtl inventory scan stopped at an error after the removable attachment had gone. |
| 6 | **FAIL** | File syscalls, ACPI shutdown and closed-image checks passed. The host verifier observed six of eight service close acknowledgements before shutdown. |
| 7 | **FAIL** | All eight service close acknowledgements arrived. The optional missing-path Helios synchronization request missed the probe's exact errno expectation, so the consumer acknowledgement was withheld. |

Init withheld poweroff on attempts 1, 4, 5 and 7. The runner preserved all
images and serial traces. Builds 2 and 3 were interrupted before candidate
artifacts were produced. The final fixture uses ordinary spawn for the Helios
ELF so its inherited receipt commits before execution. It verifies withdrawal
through the settled lease and ordinary pathname absence, and rechecks the
specific boot mount record.

## Reproduction

Run from the repository root with the existing Limine ISO and BIOS installer
in `target/`. Choose a fresh evidence directory for each guest run.

```sh
CARGO_NET_OFFLINE=true SUNLIGHT_VFS_C2B_PCI=00:0b.0 \
  cargo build --offline -p sunlight-kernel --release --features vfs_c2j3a_native_io_test
python3 tools/test_vfs_protected_boot_io.py \
  target/x86_64-unknown-none/release/sunlight-kernel \
  target/vfs-native-protected-boot-io/reproduction
```

The runner retains the ISO, both image snapshots, serial and QEMU logs,
and independent `fsck.fat -n` output. The [results index](vfs-native-protected-boot-io-results.json)
records the qualification status, exact observations and failed attempts.
