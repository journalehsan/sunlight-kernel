# VFS-C2J2A authenticated USB storage ownership

**PARTIAL** overall. The isolated mixed USB and VirtIO guest passed explicit
service-owned publication and persistent FAT I/O with both FSInfo
variants. The unchanged ownership gates still block ordinary guarded
boot. USB auto-publication remains deferred to C2J2B.

## Ownership and transport

USB mass storage already enumerated a dedicated high-speed xHCI root device
at LUN 0, registered its physical disk and aliases, checked SCSI readiness
and implemented 512-byte reads, writes and SYNCHRONIZE CACHE. BOT checks
the CSW tag, status and length, and xHCI polls transfer completions by
endpoint and TRB pointer. The missing pieces were an authenticated binding
for the registered USB parent, registry invalidation and a terminal
controller acknowledgement before returning USB DMA.

The candidate kernel takes an exact controller BDF through
`SUNLIGHT_VFS_C2J2A_USB_PCI`. It also requires a disposable marker at byte
400 of sector zero, a unique eligible raw volume or partition and a
successful cache synchronization. It checks eligibility during boot before
runtime FAT construction. A designated controller that fails qualification
has its physical and alias rows removed and cannot fall back to legacy FAT.
A configured USB UUID is ineligible in this milestone. The implicit
VirtIO producer excludes USB rows. Production ownership defaults stay in
place when the opt-in is absent.

The selected disk moves directly into the existing per-parent binding
table. The legacy USB disk slot receives no handle to it. The binding
registers a fresh media token and uses the same authenticated service
registration, epoch, opaque wire generation, whole-parent exclusive lease
and StorageCtl preparation and publication receipts as VirtIO. It then
bounds authenticated I/O to the exact registered source extent. The
physical alias and all sibling aliases remain unavailable to kernel FAT.
The source check and checked sector arithmetic apply before submission.

The USB adapter moves the disk handle out of the binding while polling.
That closes concurrent submission without holding the binding table,
registry, lease, namespace or scheduler locks across BOT commands. The
authority retains the operation buffer and xHCI retains its controller
bounce area. The syscall copies a successful read back only after the
authenticated completion. A cancelled preparation can suppress the reply
while the command remains accounted for. A successful SCSI synchronization
settles the flush, and the existing withdrawal transaction finishes the
lease only after its release barrier and namespace acknowledgement.

The controller checks the port's connection and enable status and the
latched connect-change bit. A disconnect or failed runtime command
invalidates the physical row and all aliases and closes the old media
token. Idle polling also catches disconnect without a new service
command. After invalidation, terminal xHCI reset verifies halt, reset
completion and controller readiness before returning the five DMA pages
and clearing the exact command or flush slot. Reset confirms controller
settlement only. An ambiguous write or flush leaves the lease fenced,
even after DMA returns. If reset cannot be confirmed, DMA and the pending
transport slot stay retained. Registration IDs are monotonic through
registry slot reuse. The driver currently discovers fresh incarnations
at boot. Same-boot USB replacement is fenced rather than enumerated.

## Qualification

| Case | Result |
| --- | --- |
| Explicit publication, USB MBR extent and independent VirtIO lease | **PASS**, both FSInfo variants. Kernel FAT was constructed only for the protected boot disk. |
| Parent and alias fencing, checked reads/writes, foreign caller, substituted generation and stale lease | **PASS**, native fixture. |
| SCSI flush, ordinary withdrawal, new lease, exact payload readback, and exact service image retirement | **PASS**, native fixture. Both images passed independent closed-image `fsck.fat -n`, exact payload checks and changed-sector verification. The read-only boot image digest matched. |
| USB removal and physical replacement while the old lease is active | **PASS**, separate QMP disconnect and disconnect/reconnect runs. Both removed the old parent and alias, rejected old descriptor I/O, returned the five USB DMA pages after reset and preserved independent VirtIO I/O and withdrawal. The replacement image stayed byte-for-byte unchanged. |
| Registry slot reuse and old aliases, failed BOT completions, abandoned data and uncertain flush settlement | **PASS**, hosted registry, BOT and lease tests. |
| USB raw/GPT publication and same-boot readmission of a replacement | **NOT_RUN**. Native USB publication used MBR. The existing driver discovers new media at boot. |
| Forced in-flight xHCI data/flush timeout and unconfirmed reset | **NOT_RUN**. The QMP fixture supports real disconnect and reconnect. It has no controller timeout or reset fault injector. |
| Ordinary guarded boot | **BLOCKED**, unchanged gate failures. |
| Historical C2C checksum | **BLOCKED**, original manifest unavailable. |

In the mixed fixture, xHCI was at `00:0b.0`, root port 1, slot 1,
interface 0, LUN 0, transport incarnation 1, physical parent 1 and MBR
alias 2. The alias spans LBAs 2048–131071. Service epoch 1 used wire
leases 1, 3 and 5 on USB. VirtIO was independently registered at
`00:0c.0`, parent 4, alias 5, with leases 2, 4 and 6. These IDs are
specific to each isolated boot.

USB independently measured a 224-byte transport object and a contiguous
20,480-byte xHCI allocation at `0x10bf000`, including the bounce page at
`0x10c3000`. Ordinary USB withdrawal and service retirement retained the
controller allocation for reuse, with zero command and mapping users.
The different VirtIO allocation was 20,480 bytes at `0x10ca000` with its
bounce page at `0x10ce000`. Exact image retirement ended with zero
active leases, global service descriptions and description references.
The disconnect run observed zero retained USB DMA after reset, while
preserving the removed-media fence.

The focused block, VirtIO transport, FAT, filesystem and IPC suites passed
420 tests, including 13 USB BOT tests. Service and settlement passed 98,
registration passed 121, candidate routing passed 3, and the parallel
descriptor suite passed 21 with eight test threads. Production, candidate
and compressed-resource kernel release builds passed. Fresh native
C2J1B automatic VirtIO, C2J1A physical multi-VirtIO and C2B replays passed.
C2B exercised the corrected withdrawal acknowledgement ordering and
C1E10–C1E12 publication, persistence, private mmap and settlement. Earlier
failed runs remain indexed with their serial output.

## Ownership gates and remaining constructor paths

The final-removal and no-growth gates both **FAIL** before and after.
Their complete output is identical, with 71 references and the same four
historical findings. There are zero new or removed inventory references.
The retired caller is the eligible USB runtime mount dispatch through
`legacy_storage_ctl` to `storage::mount`. Its service transaction no
longer reaches that constructor. The constructor source site remains.

| Historical finding | Remaining scope |
| --- | --- |
| `storage::mount` | Legacy USB raw, MBR and GPT media outside the reservation, unreserved VirtIO manual and fstab calls, and the early fencing probe. |
| `linux_procfs::mountinfo_snapshot` | Legacy Linux topology. The service-owned path uses the existing authoritative inventory. |
| `sys_linux_statfs` | Legacy Linux capacity. The service-owned path uses the existing authoritative capacity routing. |
| `process::mmap::sys_mmap` | Legacy readable descriptions. Existing service-backed private mappings are a separate path. |

The immutable FAT share still depends on a borrowed bootstrap FAT object.
The persistent boot FAT namespace mount still depends on the kernel
constructor for the existing `/boot`, `/state` or legacy `/mnt` route.
No persistent boot FAT ownership changed.

## Reproduction

Use the C2J1A isolated service and kernel fixture, without the automatic
publication feature. Build the embedded service and StorageCtl using the
existing fixture procedure. Set the following environment when building
the kernel and run the native fixture with both FSInfo variants.

```bash
SUNLIGHT_VFS_C2J2A_USB_PCI=00:0b.0 SUNLIGHT_VFS_C2B_PCI=00:0a.0,00:0c.0 \
    SUNLIGHT_VFS_N1J_ELF=/absolute/path/to/c2j1a-service.elf \
    cargo build -p sunlight-kernel --features vfs_c2j1a_native_test
python3 tools/test_vfs_n1h.py --c2j2a-usb --fsinfo unknown \
    --kernel target/x86_64-unknown-none/debug/sunlight-kernel
```

Use `SUNLIGHT_VFS_C2J2A_USB_UNPLUG=1` when building the isolated
`vfs-c2j1a-native-test` service for the `--c2j2a-usb-unplug` and
`--c2j2a-usb-replace` runs. The runner attaches a disposable USB2-only xHCI fixture. It does not invoke or
modify the ordinary boot workflow. The [results index](vfs-authenticated-usb-storage-ownership-results.json)
lists the qualification logs and preserves earlier attempts.
