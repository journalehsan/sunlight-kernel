# HW-USB-11B-2A — native writable FAT failure containment

Native end-to-end FAT mutation failure containment now has real evidence
through the ordinary writable USB VFS path. An unmodified native application
created `HELLO.TXT`, and the host-side fixture held the directory-entry
WRITE that publishes the allocated cluster. One run applied that sector and
returned a SCSI medium error; a second run held it and returned a timeout
after the command had been submitted. In both runs the application received
an error, the FAT mount latched containment, the provider quarantined the
lease, no compensating cluster release or replayed WRITE/FLUSH reached the
medium, and every writable path was refused afterwards.

The safety result is PASS. Full writable FAT qualification, production
writable readiness and physical writable readiness remain **BLOCKED**.
Ordinary S5 after the failure was not reached: the device-error case was
refused by VFS with `failed lease=5`, and the indeterminate case fenced the
controller and detached the USB keyboard before any shutdown could be typed.
Both outcomes are preserved rather than forced.

## 1. Baseline and scope

Read and preserved: `docs/drivers/hw-usb-11b-1-qualification.md` (including
its closed-image audit and the preserved first failed boot in
`target/hw-usb-11b-1-resume/first/`), `hw-usb-11b-0a-qualification.md`,
`hw-usb-11b-0d-qualification.md`, `hw-usb-11b-0e-qualification.md` and
`hw-usb-11b-0f-qualification.md`. The successful HW-USB-11B-1 ordinary
writable path was not reopened as a hypothesis; this milestone adds failure
containment on top of it.

Source baseline is `f2e6d07d9` (`feat(usb): support safe withdrawal of
writable FAT volumes`) plus the uncommitted harness changes listed in §11.
Stock SeaBIOS, Q35, one vCPU and one `qemu-xhci` controller were used for
every native run. No firmware or CPU matrix was expanded.

## 2. What changed

No production failure hook was added. The guest executes the ordinary
`storagectl usb-write-fat` path: VFS mounts the writable FAT attachment,
FAT allocates a cluster, writes the data sector, and publishes the short
directory entry through the authenticated block provider, the Ring 3 xHCI
driver and a real SCSI WRITE(10). Fault injection lives entirely on the host
side of the emulated disk, in the existing NBD gate.

- `tools/usb_read_gate.py`: new `fat_fault=(root_lba, name, mode)` mode. It
  selects the first directory-sector WRITE whose short entry carries both the
  allocated cluster and the final size, then either applies the sector and
  returns EIO (`media-error`) or holds it without applying and returns EIO
  after release (`indeterminate`). Flushes succeed; any other mutation is
  logged as `unexpected-mutation` and denied.
- `tools/test_hw_usb_11a_1.py`: `--fat-fault`, fresh NBD-backed fixture,
  wait for the held directory update, `outcome=17 dma_settled=false` for the
  indeterminate case, and waits for every containment marker.
- `sunlight-utils/src/bin/storagectl.rs`: `usb_fault_containment()` runs only
  under `SUNLIGHT_USB_VFS_FAULT_PROBES=1` after a failed writable mutation.
- `services/sunlightctl/src/usb_storage.rs`: `vfs-contender-quarantine`,
  `vfs-contender-quarantine-wait` and `usb future quarantine` probes.

## 3. Experiment design

Both cases select the same boundary as HW-USB-11B-0A: cluster 20 is allocated
in both FAT copies, the 41-byte payload is written to LBA 2068, and the root
directory sector at LBA 2050 is about to publish `HELLO   TXT` with cluster
20 and size 41. The harness holds that specific WRITE before releasing it.

- `media-error`: the gate writes the directory sector, `fsync`s it, then
  returns NBD EIO. The device error therefore follows a confirmed media
  modification.
- `indeterminate`: the gate holds the submitted WRITE, never applies it, and
  returns EIO after the guest has already reported the request as
  `PossiblySubmitted` with outcome 17 and `dma_settled=false`.

A fresh, independently verified image was prepared for each case with
`mkfs.fat -F 32 -s 1`, `fsck.fat -vn`, `mdir` and byte comparison of both
seed files. The HW-USB-11B-1 fixture was not reused.

## 4. Native evidence — device error after metadata modification

Evidence: `target/hw-usb-11b-2a/media-error-4-native/`. Kernel SHA-256
`f025cf65760cdcdf276400f015a34145da5fcd03b43c24d41e44a8c931136eda`, ISO
SHA-256 `8517dc871267c0f9092eb363f8018d2a85cdd80ada7c593b3faafd506b4e35cd`.

Identities: VFS `Peer(3, 50, 25)`, provider `Peer(9, 56, 36)`, independent
contender `Peer(43, 92, 102)`; controller 1, connection 3, lease 1, mount
`9223372041149743107`, source 1, parent 1. The attachment committed child
generations 6 (WRITE) and 7 (FLUSH) before the application ran, and the
contender's pre-quarantine acquisition returned BUSY with WRITE and FLUSH
DENIED.

Correlated trace:

```text
[USB-FAT] mount=9223372041149743107 source=1
[USB-BLK] accepted request=113 client=(3, 50) controller=1 connection=3 grant=7 lba=2050 bytes=512
[USB-BLK] accepted request=114 client=(3, 50) controller=1 connection=3 grant=6 lba=2050 bytes=512
[USB-BLK] WRITE10 request=114 grant=7 connection=3 controller=1 lba=2050 bytes=512 submission=PossiblySubmitted result=Err(Sense(Sense { key: 11, asc: 0, ascq: 6 })) outcome=10 dma_settled=true
[USB-ATTACH] quarantined lease=1 grant=7 client=(3, 50) connection=3
[USB-FAT] provider quarantine latched for uncertain mutation
[USB-FAT] write /mnt/HELLO.TXT error=Failed
```

Request 114 was admitted through the authenticated WRITE child grant 6 and
dispatched on provider grant 7. The SCSI trace ends with
`tag=0xd7 data=2a 00 00 00 08 02 00 00 01 00` — WRITE(10), LBA 2050, one
block — and contains no CDB after it. The gate recorded
`write-hold`, then `modified-before-eio`, then `write-failure-reply` for
LBA 2050, so the directory sector was on the medium when the error returned.
The application's `write` call returned `Failed`; it never reported success.

Independent host audit of `media-error-4.before.img` →
`media-error-4.img` (`4c4067c6…` → `c08c4f4d…`) found exactly six changed
sectors:

| LBA | Change |
| --- | --- |
| 1, 7 | FSInfo bytes 488–495 set to the invalid free-count marker |
| 32, 1041 | FAT mirror bytes 80–83: cluster 20 entry `0x00000000` → `0x0ffffff8` |
| 2050 | Root directory offset 96: `HELLO   TXT`, attr 0, cluster 20, size 41 |
| 2068 | Cluster 20 payload, 41 bytes |

Both FAT mirrors are byte-identical and retain the allocation. There is no
compensating release, no second directory update and no data-sector rewrite.
`fsck.fat -vn` exited 0 and reported four files, 19/129022 clusters, with the
free-cluster summary uninitialized. `mdir` lists `HELLO.TXT` at 41 bytes and
`mtype` returns the exact payload; `README.TXT` and `DATA.BIN` are unchanged.

## 5. Native evidence — indeterminate filesystem write

Evidence: `target/hw-usb-11b-2a/indeterminate-3-native/`. Same kernel and
ISO hashes as §4.

```text
[USB-BLK] accepted request=114 client=(3, 50) controller=1 connection=3 grant=6 lba=2050 bytes=512
[USB-BLK] WRITE10 request=114 grant=7 connection=3 controller=1 lba=2050 bytes=512 submission=PossiblySubmitted result=Err(Timeout) outcome=17 dma_settled=false
[USB-HW-INPUT] time=29710 bar=0xfebd4000 port=3 gen=3 slot=3 detach portsc=0xe03 faulted=true
[USB-MSC-R3] removed generation=3 faulted=true
[USB-ATTACH] quarantined lease=1 grant=7 client=(3, 50) connection=3
[USB-FAT] provider quarantine latched for uncertain mutation
[USB-FAT] write /mnt/HELLO.TXT error=Failed
[USB-FAT] post-fault read denied error=Failed
[USB-FAT] post-fault mkdir denied error=Failed
[USB-BLK-CLIENT] quarantine fresh grants write=3 flush=3
[USB-FAT] fresh grants denied
[USB-BLK-CLIENT] quarantine contender lease=1 write=1 flush=1 result=PASS
[USB-FAT] quarantine contender result=PASS
[USB-FAT] post-fault unmount denied error=-16
[USB-FAT] post-fault mount denied error=-2
```

Outcome 17 is `INDETERMINATE` for a possibly-submitted WRITE, and
`dma_settled=false` records that the transport still owned the DMA. The
timeout fenced the controller: the xHCI port detached with `faulted=true`,
the mass-storage device left inventory, and the keyboard and mouse detached
with it. The provider quarantined lease 1 before the FAT caller returned.
The gate's event log shows `write-hold` followed by `client-indeterminate`
and `write-failure-reply` with no applied write, so the held directory sector
was never modified.

Independent host audit of `indeterminate-3.before.img` →
`indeterminate-3.img` (`ca0d7611…` → `686bd3d0…`) found six changed sectors:
FSInfo at 1 and 7, both FAT mirrors at 32 and 1041, the initial zero-length
`HELLO.TXT` entry at 2050 offset 96, and the 41-byte payload at 2068.

| Item | Before | After |
| --- | --- | --- |
| FAT cluster 20, both mirrors | `0x00000000` | `0x0ffffff8` (EOC) |
| Root entry `HELLO.TXT` | absent | name present, start 0, size 0 |
| LBA 2068 | zeros | 41-byte payload |

The allocation is retained in both FAT copies and the directory update that
would have referenced it was never applied, so the cluster is orphaned.
`fsck.fat -vn` exited 1 and reported `Reclaimed 1 unused cluster`; it also
said `Leaving filesystem unchanged`, and no repair was performed. The image
is retained as an uncertain-mutation fixture and retired from reuse.

## 6. Containment verification

Both runs executed the same native probes after the failure. Results:

| Probe | media-error | indeterminate |
| --- | --- | --- |
| Application result | `Failed`, exit 1 | `Failed`, exit 1 |
| FAT first-failure latch | `provider quarantine latched` | `provider quarantine latched` |
| Post-fault read of `/mnt/README.TXT` | denied | denied |
| Post-fault `mkdir /mnt/AFTER` | denied | denied |
| Fresh WRITE/FLUSH grant request | `write=1 flush=1` (DENIED) | `write=3 flush=3` (OFFLINE) |
| Held-grant contender after quarantine | lease 1 / write 1 / flush 1 → PASS | same |
| `UNMOUNT` of the affected mount | denied `-16` (Busy) | denied `-16` |
| Remount of the same source | denied `-5` | denied `-2` |

The contender is a separately authenticated native process that acquired
independent raw WRITE and FLUSH grants before VFS committed its attachment.
Before quarantine it was rejected with BUSY/DENIED; after quarantine its
`ACQUIRE_EXCLUSIVE`, WRITE and FLUSH all returned DENIED. Fresh grants were
DENIED in the device-error case and OFFLINE in the indeterminate case, where
the controller had been fenced and the device removed from inventory. Neither
outcome admits a writable path.

No accepted block request exists after request 114 in either serial log, and
the SCSI traces end at the failed CDB. The only post-containment host-side
events are two `unexpected-mutation` flush attempts at QEMU teardown, which
the gate denied with status 5; they come from the emulator closing its own
backing node, not from guest I/O.

## 7. Withdrawal and shutdown

`media-error`: the harness typed ordinary `shutdown`. VFS entered settlement,
found `parent=1 status=Active committed=Some(1) active_lease=true
unresolved=true`, and refused with `[VFS-SHUTDOWN] failed lease=5`. No clean
receipt, no fence clearance and no S5 followed; `shutdown.json` is
`{"status": null}`. QEMU was terminated by the harness and logged
`Failed flush for 'fixture' during close: Input/output error`.

`indeterminate`: the controller fence detached the USB keyboard, so no
ordinary native shutdown could be typed. QMP `system_powerdown` did not
produce a VFS settlement either. No PM1 event or power-button handler exists
in the kernel or `/sbin/powerd`, so the emulated power-button event has no
consumer; the guest stayed up and the harness terminated QEMU.
`shutdown.json` is `{"status": null}`.

In both cases the lease stayed retained, the mount stayed quarantined, and no
resource was force-released to reach S5. Exactly-once logical release was
therefore not reached for the affected lease; it was also not fabricated.
DMA was not reclaimed: the indeterminate request reports `dma_settled=false`
and the provider never reported settlement.

## 8. Regressions

All runs used fresh images except where noted.

| Gate | Result | Evidence |
| --- | --- | --- |
| Ordinary writable FAT create/sync | PASS | `ordinary2-native/`, 56 WRITE(10) and 2 SYNCHRONIZE CACHE, seal → revoke → receipt → clearance, S5, QEMU exit 0 |
| Authenticated mutated withdrawal | PASS | same run: `confirmed writable USB withdrawal lease=1`, one release |
| Read-only USB FAT mount | PASS | `readonly-mount4/`, four files read, mutation rejected errno 30, image unchanged, no `2a`/`35` CDB, S5 |
| Protected FAT | PASS | `tools/test_vfs_protected_boot_poweroff.py` on the archived 0B `read.elf`: guest ACPI poweroff and both closed-image checks |
| VFS ownership guards | PASS | `--check` and `--no-growth`: 0 references, 0 new |
| Hosted FAT/FS/USB/SM suites | PASS | 25 FAT + 142 filesystem + 63 USB service + 5 storage manager |
| Direct-grant controller tests | PASS | 2/2 |

Quarantine IPC-loss regressions and provider-fence retention after unclean
retirement remain covered by the hosted suites in this run
(`host-2a.log`), which include the original two loss scenarios and the
20-denial admission matrix from 0E/0F.

## 9. Status

| Gate | Status | Evidence |
| --- | --- | --- |
| NATIVE-FAT-METADATA-FAILURE | PASS | Real cluster allocation plus directory-entry publication through VFS/FAT/provider/xHCI/SCSI, failed at LBA 2050 in both runs |
| DEVICE-ERROR-AFTER-METADATA-MODIFICATION | PASS | Directory sector applied and fsynced, then sense 0xB/0/6; host audit confirms the entry on the medium |
| NATIVE-INDETERMINATE-FILESYSTEM-WRITE | PASS | `PossiblySubmitted`, outcome 17, `dma_settled=false`, quarantine, no replay, full post-fault probe set |
| FAT-FIRST-FAILURE-LATCH | PASS | `provider quarantine latched` before the application saw `Failed` |
| PROVIDER-QUARANTINE | PASS | `[USB-ATTACH] quarantined lease=1 grant=7` in both runs |
| UNSAFE-ROLLBACK-PREVENTION | PASS | No compensating FAT write, no cluster release, no second directory update |
| CLUSTER-RETENTION | PASS | Cluster 20 EOC in both mirrors in both images |
| POST-FAILURE-IO-REJECTION | PASS | Read, mkdir, unmount and remount denied; no accepted request after 114 |
| NO-AUTOMATIC-REPLAY | PASS | SCSI trace ends at the failed CDB; gate logs no replayed WRITE |
| COMPETING-WRITER-REJECTION | PASS | Pre-quarantine BUSY/DENIED; post-quarantine lease/WRITE/FLUSH DENIED |
| WRITABLE-LEASE-REACQUISITION-REJECTION | PASS | Held-grant contender PASS; fresh grants DENIED or OFFLINE |
| UNCLEAN-WITHDRAWAL-FENCE-RETENTION | PASS | Unmount denied, remount denied, VFS refused clean settlement, no fence clearance |
| DMA-LIFETIME-PRESERVATION | PARTIAL | `dma_settled=false` and controller fencing preserved the transport; no settlement or reclamation observed. Physical DMA and an explicit settlement audit remain unqualified |
| LOGICAL-LEASE-SETTLEMENT | PARTIAL | No premature or duplicate settlement; the retained lease was never released because its obligations never settled |
| INDEPENDENT-IMAGE-AUDIT | PASS | Six changed sectors each, FAT mirrors compared, root entry and payload decoded, `fsck.fat` read-only |
| SHUTDOWN-AFTER-MUTATION-FAILURE | PARTIAL | Device error: native shutdown refused with `failed lease=5`, no S5. Indeterminate: fenced controller detached the keyboard, so ordinary shutdown could not be initiated |
| ORDINARY-WRITABLE-FAT-REGRESSION | PASS | `ordinary2-native/` |
| VFS-OWNERSHIP-GUARDS | PASS | 0 existing, 0 new |
| FULL-WRITABLE-FAT-QUALIFICATION | BLOCKED | Fault containment is qualified; recovery, persistent quarantine, physical media and broader matrices are not |

## 10. Commands

```sh
bash target/hw-usb-11b-2a/build-profile.sh fault
bash target/hw-usb-11b-2a/prepare.sh media-error-4
python3 tools/test_hw_usb_11a_1.py target/hw-usb-11b-2a/fault.iso \
  target/hw-usb-11b-2a/media-error-4.img target/hw-usb-11b-2a/media-error-4-native \
  --preflight --writable --contender --fat-mode write --fat-fault media-error --cpus 1
bash target/hw-usb-11b-2a/prepare.sh indeterminate-3
python3 tools/test_hw_usb_11a_1.py target/hw-usb-11b-2a/fault.iso \
  target/hw-usb-11b-2a/indeterminate-3.img target/hw-usb-11b-2a/indeterminate-3-native \
  --preflight --writable --contender --fat-mode write --fat-fault indeterminate --cpus 1
python3 target/hw-usb-11b-2a/audit-fat.py IMAGE.before.img IMAGE.img 20 HELLO
fsck.fat -vn IMAGE.img
mdir -i IMAGE.img ::/
mtype -i IMAGE.img ::/README.TXT
mtype -i IMAGE.img ::/DATA.BIN
bash target/hw-usb-11b-2a/build-profile.sh writable
bash target/hw-usb-11b-2a/prepare.sh ordinary2
python3 tools/test_hw_usb_11a_1.py target/hw-usb-11b-2a/writable.iso \
  target/hw-usb-11b-2a/ordinary2.img target/hw-usb-11b-2a/ordinary2-native \
  --preflight --writable --contender --fat-mode write --cpus 1
python3 tools/test_hw_usb_11a_1.py target/hw-usb-11b-2a/readonly-prov.iso \
  target/hw-usb-11b-2a/ordinary2.img target/hw-usb-11b-2a/readonly-mount4 --preflight --cpus 1
python3 tools/test_vfs_protected_boot_poweroff.py target/hw-usb-11b-0b/read.elf \
  target/hw-usb-11b-2a/protected-2a
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-usb-mouse \
  -p sunlight-fat -p sunlight-fs -p sunlight-sm --lib -- --test-threads=1 --nocapture
rustc --edition=2021 --test kernel/src/usb_direct_grant.rs \
  -o target/hw-usb-11b-2a/controller && target/hw-usb-11b-2a/controller
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
```

The read-only regression used a provisioned read-only profile
(`SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_VFS_PREFLIGHT=1` without
`SUNLIGHT_USB_WRITE_TEST` or `SUNLIGHT_USB_VFS_CONTENDER`), kernel SHA-256
`8be5f0a1c28f9a69e76761fee769ba759d4fec7fb8edfecfb8d75500b5399137`, ISO
SHA-256 `1cae55c1726abb5ec4a0a54cc584239cf327f006c724e02d6b3aff15df258ce4`.

## 11. Changed files

- `tools/usb_read_gate.py`
- `tools/test_hw_usb_11a_1.py`
- `sunlight-utils/src/bin/storagectl.rs`
- `services/sunlightctl/src/usb_storage.rs`
- `docs/drivers/hw-usb-11b-2a-qualification.md` (this report)

No production FAT, VFS, provider, lease or kernel code changed. Nothing was
committed or pushed.

## 12. Failed attempts (retained)

- `target/hw-usb-11b-2a/media-native/`: first fault run aborted before QEMU
  because the NBD Unix socket bind returned `PermissionError: [Errno 1]
  Operation not permitted`. The image hash was unchanged.
- `target/hw-usb-11b-2a/applied/`: earlier device-error run with an older ISO;
  request 114 sense 0xB/0/6, quarantine and `failed lease=5` reproduced, but
  the probe set predates the quarantine-aware fresh-grant check.
- `target/hw-usb-11b-2a/media-error-2-native/`: quarantine and contender
  PASS, but the application read the wrong contender result file and failed
  with `errno=-5`.
- `target/hw-usb-11b-2a/indeterminate-native/`: first indeterminate run
  reached outcome 17 and quarantine, then the fenced controller detached the
  keyboard and the harness could not type the follow-up probes.
- `target/hw-usb-11b-2a/indeterminate-2-native/`: outcome 17 and quarantine
  reached, then `sunlightctl usb future denied` returned OFFLINE and aborted
  the probe chain. That run motivated the quarantine-aware probe.
- `target/hw-usb-11b-2a/readonly-native/`, `readonly-mount/`,
  `readonly-mount2/`, `readonly-mount3/`: read-only attempts that failed
  because the non-provisioned or contender-enabled profile could not
  identify or admit the fixture. `readonly-mount4/` is the valid run.
- Historical HW-USB-11B-1 failures, including the first boot that entered the
  device-removal branch before any mutation, remain in
  `target/hw-usb-11b-1-resume/` and its report.

## 13. Exclusions

No persistent filesystem quarantine, automatic repair, FAT journaling,
firmware or CPU matrix expansion, stress matrix, Sunlight Files UI change,
production writable storage, physical USB write, controller ownership
handoff, retired-ring reclamation or removal of the incumbent kernel USB
storage path was implemented. Affected images are retired from reuse.
