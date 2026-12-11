# HW-USB-11A-1 — First native read-only USB FAT mount

**The native mount and application reads passed.** Stock SeaBIOS, one vCPU,
one xHCI with a mouse, keyboard and a read-only FAT32 superfloppy.
The separate device-removal experiment fenced the old attachment, including
after reconnect. Its shutdown could not retire the disconnected lease.

| Gate | Status | Native evidence |
|---|---|---|
| NATIVE-BUILD | PASS | Previous build completed; incremental final candidate `native5/native.iso`. |
| NATIVE-VFS-SERVICE-AUTHORIZATION | PASS | SM (PID 25) issued role 3 to registered VFS PID 3/incarnation 50/VM 25 through the direct provider PID 9/incarnation 56/VM 36. |
| PRE-LOGIN-BLOCK-ACCESS | PASS | Before login, grant 1, request 2, LBA 0, 512 bytes, signature 55 aa. VFS accepted only CAN_READ. |
| STORAGE-INVENTORY-PUBLICATION | PASS | Direct owner published source 1, 131072 sectors, port 3, controller 1, connection 3. Application found the device using StorageCtl INVENTORY. |
| VFS-ATTACHMENT | PASS | Authenticated prepare acquired lease 1, registration epoch 1; mount 9223372041149743107 committed for source 1. |
| READ-ONLY-FAT-MOUNT | PASS | Existing FAT backend and VFS published /mnt after checking the root. |
| NATIVE-APPLICATION-FILE-READ | PASS | Native storagectl listed both entries and opened, read to EOF, and closed both files via libc. |
| FILE-CONTENT-INTEGRITY | PASS | All 24 text bytes and 8192 binary bytes matched the expected data in the guest; independent host extraction hashes below. |
| NO-KERNEL-USB-DATA-PATH | PASS | Exclusive claim before attachment; all 64 READ(10) LBAs matched Ring 3 provider acceptances in order in the mount guest. |
| READ-ONLY-ENFORCEMENT | PASS | Application mkdir rejected; VFS logged errno 30 (EROFS), native libc reported Failed. No mutation or barrier CDB. |
| CLEAN-UNMOUNT | PASS | After close, StorageCtl unmounted the exact ID; subsequent open failed. |
| STORAGE-LEASE-SETTLEMENT | PASS | Normal unmount revoked the provider grant and released lease 1. Pre-S5 status Vacant, zero references, outstanding work and retained data. |
| MINIMAL-DEVICE-REMOVAL | PARTIAL | Old FD and new open rejected offline and after genuine replacement. Inventory withdrew; the committed offline mount did not settle. |
| FIXTURE-INTEGRITY | PASS | Host SHA-256 remained identical; both traces contained only INQUIRY, TUR, READ CAPACITY, MODE SENSE and READ(10). |
| ORDINARY-S5-SHUTDOWN | PASS | Clean-mount guest wrote ACPI S5 to PM1a 0x604; QEMU exited 0. Separate shutdown after removal failed. |
| VFS-OWNERSHIP-GUARDS | PASS | Both unchanged guards reported zero findings. |

### Reproduction and evidence

Evidence root: `target/hw-usb-11a-1`. Base commit
`f22b2417bf6516a6622d9930434714f4835f40f4`, with existing uncommitted
USB work. Final ISO SHA-256:
`df5572311a104a67fbb3c10d92b8a3e5f62aff75862a822a209dcce78b336422`.
Fixture preparation and independent SHA-256 values are preserved in the
historical discovery section below.

```sh
D=target/hw-usb-11a-1
SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_USB_VFS_READ=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel "$D/native5/native.iso"
python3 tools/test_hw_usb_11a_1.py "$D/native5/native.iso" "$D/fixture.img" "$D/mount3"
python3 tools/test_hw_usb_11a_1.py "$D/native5/native.iso" "$D/fixture.img" "$D/removal1" --removal
```

Use fresh output directories for reruns. Each contains the exact QEMU
command, guest serial log and QEMU CDB trace. The runner attaches storage
only after firmware settlement, PCI reservation, direct controller claim
and endpoint readiness. Login follows the VFS sector-zero check. The shell
then invokes `storagectl usb-read` or `storagectl usb-remove`. StorageCtl
requests an attachment; VFS itself obtains the grant. The provision profile's
separate role-2 block probe does not supply the filesystem grant or any
of the application bytes.

In `mount3`, SM generation 3 corresponds to provider grant 5 for the
mount. The application uses libc directory, open and read calls. VFS
resolves the mount and its FAT backend obtains sectors via the authenticated
provider. Every row below is a one-sector read by VFS (3,50) on controller
1/connection 3. Provider terminal outcome was zero for each; the QEMU tag
is independent of the provider request ID.

| Data | Provider request | LBA | QEMU tag |
|---|---:|---:|---:|
| README.TXT | 17 | 2051 | 0x22 |
| DATA.BIN first sector | 27 | 2052 | 0x36 |
| DATA.BIN last sector | 64 | 2067 | 0x80 |

The guest compared every byte, then reported FNV-1a64
`f230b3d8dbfc106b` and `4a275d4d2552d325`, respectively. Host
`mtype` and SHA-256 independently verified both fixture files. Full image:
`a8a9149755a13ce1728b92c63755d5212f95065a18f9bbe9700e371debfd4a60`.
In `removal1` all 68 traced sector reads likewise match the provider
acceptances in order. No WRITE or SYNCHRONIZE CACHE occurred in either guest.

### Removal boundary and failed attempts

QMP removed the mounted port-3 device while the application held a file
description, after completed reads. Inventory removed source 1. Both reading
the old description and opening the old path failed. QMP attached a new USB
device using the read-only backing; it received source 2/connection 4.
Both stale operations again failed and the application closed the description.
No additional file-data CDB was issued after replacement. No DMA was reclaimed.
Removal during an outstanding transfer and general hotplug are NOT_RUN.

Post-removal shutdown is **FAIL**: the old namespace attachment is unavailable
but still committed. `RetainedStorage::unmount` requires
`DeviceWithdrawal::synchronize` and a successful grant revocation. The
offline FAT device fails its health check and the provider will not revoke an
offline generation through the normal online request. A retirement receipt
for the original generation, independent of its online device handle,
is missing; full offline settlement is **BLOCKED**. Never treat the replacement
as satisfying this obligation.

Preserved attempts: original discovery below; `native1` proved the
pre-login read; `native2/build.log` recorded the lease rights visibility
compile failure. `mount1` failed creating a new mountpoint before preparation.
`mount2` used the existing /mnt, passed the file reads and shutdown;
`mount3` also established explicit grant revocation and EROFS.
The first hosted filesystem run exposed a poisoned-handle error regression;
after correction all 139 sunlight-fs tests passed. The separate hosted VFS
library suite still fails
`boot_root_seed_precedes_registration_and_writable_service_publication`
in its file-channel helper (99 passed without extra features, 101 passed
with vfs-c2e-candidate). It is not reported as passing. See
`host.log`, `host-retry.log`, and `host-vfs-feature.log`.

Files changed for this milestone (prior authorization work is retained):
`ipc/src/usb_storage.rs`, `kernel/src/{arch/x86_64/syscall,storage,vfs_n1j_test}.rs`,
`services/sunlight-usb-mouse/src/storage_ipc.rs`,
`services/vfs_server/src/{lib,main,runtime,usb_volume,device_lease,device_lease/admission,directory/attachment/native}.rs`,
`sunlight-block/src/lib.rs`, `sunlight-fs/src/vfs.rs`,
`sunlight-utils/src/bin/storagectl.rs`, `tools/test_hw_usb_11a_1.py`,
and this report.

### Historical discovery attempt (before integration)

**PARTIAL.** The existing opt-in build booted with stock SeaBIOS and one
vCPU. VFS registered and the exclusive Ring 3 xHCI owner discovered the
read-only FAT fixture. No mount was published and no native application
read succeeded.

| Gate | Status | Evidence |
|---|---|---|
| NATIVE-BUILD | PASS | Previous build finished in 2m 04s; reused its kernel. |
| NATIVE-VFS-SERVICE-AUTHORIZATION | NOT_RUN | VFS registration verified, but VFS did not request a USB grant. |
| PRE-LOGIN-BLOCK-ACCESS | NOT_RUN | Pre-login device discovery is not a VFS sector read. |
| STORAGE-INVENTORY-PUBLICATION | BLOCKED | Provider discovery has no publication into the StorageCtl device registry. |
| VFS-ATTACHMENT | BLOCKED | Retained preparation only acquires a kernel block lease. |
| READ-ONLY-FAT-MOUNT | BLOCKED | No USB-backed device in the retained FAT attachment path. |
| NATIVE-APPLICATION-FILE-READ | NOT_RUN | No mount identity or application descriptor. |
| FILE-CONTENT-INTEGRITY | NOT_RUN | Independent host extraction matches; no guest bytes. |
| NO-KERNEL-USB-DATA-PATH | PARTIAL | Controller reserved before legacy probe; no filesystem reads to correlate. |
| READ-ONLY-ENFORCEMENT | NOT_RUN | Host block nodes were read-only; no filesystem mutation tried. |
| CLEAN-UNMOUNT | NOT_RUN | No mount to withdraw. |
| STORAGE-LEASE-SETTLEMENT | NOT_RUN | No VFS storage lease acquired. |
| MINIMAL-DEVICE-REMOVAL | NOT_RUN | Requires a separate mounted-device run. |
| FIXTURE-INTEGRITY | PASS | Image SHA-256 unchanged across this discovery run. |
| ORDINARY-S5-SHUTDOWN | NOT_RUN | Host QMP quit ended this discovery run. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict and no-growth checks reported zero findings. |

The prior build log is `target/hw-usb-11a/build.log`. The matching Cargo
fingerprint records `SUNLIGHT_USB_RUNTIME=1` and `SUNLIGHT_USB_VFS_READ=1`
with the USB WRITE test unset. The ELF timestamp matches the completed
build. The ISO and exact QEMU command are in `target/hw-usb-11a-1/`;
the ISO SHA-256 is
`f44383e35a4565a4e0174734ecaf56f79574822015a227ef8e415c816e4ddaf5`.

```sh
D=target/hw-usb-11a-1
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel "$D/baseline.iso"
printf 'SunlightOS HW-USB-11A-1\n' > "$D/README.TXT"
python3 -c 'import sys; sys.stdout.buffer.write(bytes((i*29+i//512*17)&255 for i in range(8192)))' > "$D/DATA.BIN"
truncate -s 64M "$D/fixture.img"
mkfs.fat -F 32 -i 110A0001 --invariant "$D/fixture.img"
mcopy -m -i "$D/fixture.img" "$D/README.TXT" "$D/DATA.BIN" ::/
sha256sum -c "$D/fixture-before.sha256"
mtype -i "$D/fixture.img" ::README.TXT | sha256sum
mtype -i "$D/fixture.img" ::DATA.BIN | sha256sum
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
git diff --check
```

| Artifact | SHA-256 |
|---|---|
| FAT image, before and after | `a8a9149755a13ce1728b92c63755d5212f95065a18f9bbe9700e371debfd4a60` |
| README.TXT | `ca2ea1d74f172109f53fc5e5785b713d126412539907e466e23f97c0bf8c6fab` |
| DATA.BIN (8192 bytes) | `ec0b7b0c08f59cca20bbe3d82d7279a51833ec3459075d08f981267bfa122539` |

Serial records firmware preparation settled, PCI 00:04.0 reserved before
the legacy probe, authenticated VFS registration status, and a Ring 3 claim
by PID 9, incarnation 56, VM 36, controller generation 1. After those
markers, QMP `device_add` attached `disk` at port 3. Ring 3 bound slot 3
at connection generation 3 and discovered 131072 sectors of 512 bytes.
`commands.trace` records INQUIRY, TEST UNIT READY, READ CAPACITY and MODE
SENSE only. It contains no READ(10), WRITE, or SYNCHRONIZE CACHE.
No authenticated VFS-to-SM grant or mount identity was recorded.

The attachment blocker is `prepare_retained` in
`services/vfs_server/src/directory/attachment/native.rs`: it calls
BlockOp `0x10a` to acquire the retained kernel lease, and
`Device::read_block` uses BlockOp `0x101` for data. The USB provider's
`REQUEST_VFS_READ` is not called by this path. In addition,
`kernel/src/storage.rs::service_mount_extent` requires a registry extent
with FAT32, READ, WRITE and FLUSH. The missing production dependency is a
read-only source in the same inventory and attachment transaction whose
lease binds the attested VFS to the SM grant and provider generation.
That attachment also needs an invalidation path into VFS: the provider
can reject stale sector requests, but that alone does not make cached FAT
state or namespace entries unavailable.

The only file changed in this attempt is this qualification report.
The attempt ended at provider discovery; the mount, file reads, removal,
and guest shutdown remain unqualified. Authorization code and earlier
qualification evidence were preserved.
