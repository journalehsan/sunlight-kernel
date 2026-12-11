# HW-USB-11B-0B: exclusive writable storage lease

**Partial. HW-USB-11B-1 remains blocked.** The Ring 3 USB provider can reserve
a whole device for an existing SM-authorized diagnostic writer. This reserves
mutation authority; it does not enlarge the writer's granted LBA range or
confer a barrier right. There is no writable USB FAT mount.

The provider stores the reservation in its authenticated client slot. The
slot binds PID, incarnation, address space, SM endpoint/issuer, SM grant
generation, and device (port, USB ID, serial, connection/controller
generations and geometry). SM checks the trusted disposable-medium epoch.
The provider issues a separate nonreused reservation ID from its checked
sequence. It checks compatibility synchronously on the IPC service thread
before creating a request. An idle raw grant does not prevent acquisition;
any retained request for that device does. An active dispatch, including
its reentrant IPC callback, prevents acquisition. Independent raw readers
remain compatible. Independent WRITE/FLUSH and filesystem attachments are
incompatible. The same mount's file descriptions are not storage clients.

VFS uses the kernel attachment lease and its prepare/publish/withdraw
transaction; protected FAT uses that lease for block operations. Read-only
USB additionally obtains role 3's SM grant and revokes it during withdrawal.
The reservation here is bound to the provider grant, not yet to that VFS
transaction. The direct Q35 controller path excludes the incumbent; the
diagnostic grant requires the provisioned nonboot medium. No incumbent
lease takeover, additional inventory, or kernel capability change.

Release requires the same client and reservation ID and no retained request;
release discards the client slot. Dead clients are reaped after active
transport and DMA settlement. Reaping an idle disconnected reservation
clears its ID. Issuer authentication and current-device checks still apply
to operations. An unsuccessful possibly submitted exclusive mutation closes
new mutations and acquisition for the lifetime of the provider. This is
conservative and separate from the existing FAT namespace containment.
Provider restart, filesystem-to-provider quarantine notification, and
persistent recovery are not qualified. Never automatically reuse an uncertain
fixture; start with a fresh disposable copy or verify a clean image. Production
needs a durable recovery decision before readmission.

| Gate | Status | Evidence boundary |
|---|---|---|
| EXCLUSIVE-WRITABLE-LEASE | PARTIAL | Provisioned diagnostic owner; no writable VFS binding. |
| LEASE-COMPATIBILITY-CONTRACT | PARTIAL | USB slot policy; no cross-service writable attachment transaction. |
| ATOMIC-LEASE-ACQUISITION | PARTIAL | Serialized provider admission. |
| PREEXISTING-GRANT-ENFORCEMENT | PASS | Diagnostic contender held WRITE before acquisition. |
| OUTSTANDING-REQUEST-SETTLEMENT | PARTIAL | Active or retained requests block commit; no new DMA release path. |
| RAW-WRITE-BYPASS-REJECTION | PASS | Contender received DENIED at provider. |
| UNAUTHORIZED-FLUSH-REJECTION | PASS | Independent provisioned barrier received DENIED. |
| CONFLICTING-OWNER-REJECTION | PASS | Second authenticated writer received BUSY. |
| EXACTLY-ONCE-LEASE-RELEASE | PARTIAL | Read-only releases audited; writable exit/failure matrix incomplete. |
| OWNER-EXIT | NOT_RUN | Exclusive owner death during active I/O. |
| DEVICE-REMOVAL | PARTIAL | Fresh read-only withdrawal and replacement. |
| STALE-LEASE-REJECTION | PARTIAL | Owner slot and unique reservation generation checked. |
| QUARANTINE-REACQUISITION-REJECTION | PARTIAL | Provider latch and hosted FAT containment; no integrated writable attachment. |
| NATIVE-LEASE-ENFORCEMENT | PARTIAL | Diagnostic profile only. |
| FRESH-BUILD-FAT-REGRESSION | PASS | Protected FAT, read-only mount and replacement guests. |
| ORDINARY-S5-SHUTDOWN | PASS | All three fresh FAT regression guests. |
| VFS-OWNERSHIP-GUARDS | PASS | Zero references; zero growth. |
| PERSISTENT-QUARANTINE-READINESS | BLOCKED | Neither restart recovery nor persistent quarantine. |
| HW-USB-11B-1-ADMISSION | BLOCKED | Trusted VFS WRITE/FLUSH and attachment integration incomplete. |

Changed here: `ipc/src/usb_storage.rs`,
`services/sunlight-usb-mouse/src/{lib,lease,storage_ipc}.rs`,
`services/sunlightctl/src/usb_storage.rs`, and this report. Prior 0A
worktree edits were retained. Host FAT and filesystem suites: 21 and 141
passed. Historical hosted VFS failure and unexplained cycle-14 mount stress
failure remain open; neither was rerun. Native malformed writes and physical
writes NOT_RUN. No production write admission.

Fresh evidence is under `target/hw-usb-11b-0b` (D). With
`SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_INPUT_DIAGNOSTICS=1`
and `SUNLIGHT_USB_VFS_READ=1`, built with `cargo build --offline -p sunlight-kernel`
and packaged with `SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 tools/make_hybrid_iso.sh`.

```sh
python3 tools/test_vfs_protected_boot_poweroff.py "$D/read.elf" "$D/protected"
python3 tools/test_hw_usb_11a_1.py "$D/native.iso" "$D/A.img" "$D/mount" --cpus 1
python3 tools/test_hw_usb_11a_1.py "$D/native.iso" "$D/A.img" "$D/replace" --cpus 1 --case replace --replacement "$D/B.img"
python3 tools/audit_hw_usb_11a_3.py "$D/mount" mount
python3 tools/audit_hw_usb_11a_3.py "$D/replace" replace
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
```

Protected parents 1/2 settled before S5; both closed disks passed fsck,
file extraction and byte comparison. Fresh read-only guests observed 64/82
sectors and only opcodes 00/12/1a/25/28. Mount released lease 1; replacement
released leases 1 and 2. Pre-S5 parents Vacant, no descriptions, references,
pending blocks, flush, retained data or unresolved binding. Mapping users
unreported for direct USB. Authenticated mount recipient Peer(3,50,25),
provider Peer(9,56,36), controller 1, port 3, initial connection 3.
A/B were disposable copies with baseline SHA-256 f48d7e01abe6ce9f3a71127cf9ff3aa45839ecae71c5189832352eb0870f2642
and 2514f1f01736c491798499b44cbda7469efc09d2f7de5ce667c151efe0225766.

For the focused native guest substitute SUNLIGHT_USB_WRITE_TEST=1 for
SUNLIGHT_USB_VFS_READ, package lease.iso and run:

```sh
python3 tools/test_hw_usb_06.py "$D/lease.iso" "$D/focus" --reconnect --future --authority --runtime --takeover --cpus 1
```

PASS, stock SeaBIOS. Peer(42,91,100) acquired with provider grant 3.
Peer(43,92,102) held provider WRITE grant 4 before commitment. Its second
acquisition, independent WRITE and FLUSH (grant 6) were rejected. Request
7 wrote one sector at LBA 2 for the owner. Explicit release succeeded and
duplicate release was stale. Peer(44,93,104) submitted barrier 10 after
release. After reconnection 3 → 6 old grants 8 and 9 returned Offline;
fresh exclusive owner grant 13 rejected the old release, wrote request 15
and released; barrier 17 completed independently. Guest exited via S5.
The stale mutation grant at reconnect had been reissued after release;
removal *while committed* was not exercised by this writable guest.

The entire mutation trace was 2a/35/2a/35, each WRITE(10) exactly
`2a 00 00 00 00 02 00 00 01 00`; all four reported DMA settled.
Both closed overlays matched their respective originals except bytes
1024..1536 (a5 and 5a). First resolved SHA-256
29d247f046517e079754bc3df9c8ec097193121b4a6bc9412619039371829da7.
Base images unchanged. Commands, serial, CDBs and comparisons are under
`focus/1cpu`. The hosted USB library suite passed 51 tests, including the
provider admission predicate; it does not exercise IPC authentication.
Exclusive issuer failure, provider failure and controller-fence fault
injection: NOT_RUN. No failed guest attempt recorded in these four runs.
