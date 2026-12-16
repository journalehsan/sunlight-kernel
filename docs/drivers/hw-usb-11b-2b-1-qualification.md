# HW-USB-11B-2B-1 — Single-vCPU writable USB FAT qualification

**BLOCKED on writable removal under both firmware versions.** Ordinary
supported mutations, bounded stress, clean persistence and the two native
failure regressions passed. None of the six initial writable removal
guests could safely power down. Production and physical writable readiness
remain BLOCKED. No SMP, physical write or physical DMA experiment was run.

| Scenario | SeaBIOS 1 | OVMF 1 | Scope |
|---|---|---|---|
| ORDINARY-FILESYSTEM-MUTATIONS | PARTIAL | PARTIAL | File operations and mkdir passed. Directory removal unavailable. |
| MULTI-CLUSTER-FILE-OPERATIONS | PASS | PASS | Seven-cluster payload and two-cluster temporary file |
| MIXED-MUTATION-STRESS | PASS | PASS | 64 mixed operations per boot |
| FAT-METADATA-INTEGRITY | PASS | PASS | Clean withdrawals only |
| HID-DURING-WRITE | PASS | PASS | Hardware and downstream ACK |
| HID-DURING-FLUSH | PASS | PASS | Hardware and downstream ACK |
| CLEAN-WITHDRAWAL | PASS | PASS | Final flush through clearance |
| REBOOT-PERSISTENCE | PASS | PASS | Baseline, extended and stress |
| IDLE-WRITABLE-REMOVAL | FAIL | FAIL | Lease remains active |
| OPEN-DESCRIPTION-REMOVAL | FAIL | FAIL | Stale access rejected, close succeeded, no release |
| OUTSTANDING-MUTATION-REMOVAL | PARTIAL | PARTIAL | Contained and released once, DMA unresolved |
| NATIVE-DEVICE-ERROR-CONTAINMENT | PASS | PASS | Applied W2050 |
| NATIVE-INDETERMINATE-CONTAINMENT | PASS | PASS | Held W2050 |
| UNEXPECTED-REPLAY-PREVENTION | PASS | PASS | No second command after failed submission |
| PROVIDER-FENCE-RETENTION | PASS | PASS | Quarantined mutations |
| REPLACEMENT-ISOLATION | PARTIAL | PARTIAL | No fresh writable admission demonstrated |
| DMA-LIFETIME-PRESERVATION | PASS | PASS | Retained pins, S5 refusal on unresolved work |
| TERMINAL-SHUTDOWN | PARTIAL | PARTIAL | Timeout passed, physical detach emulation refused |
| RESOURCE-ACCOUNTING | PARTIAL | PARTIAL | Clean and stress passed, idle and held lease unresolved |
| VFS-OWNERSHIP-GUARDS | PASS | PASS | Shared source checks |
| SINGLE-VCPU-WRITABLE-FAT-QUALIFICATION | BLOCKED | BLOCKED | Removal |
| FULL-CPU-GRID-QUALIFICATION | BLOCKED | BLOCKED | 2 and 4 vCPU NOT_RUN |

## Clean results and removal blockers

Both sea-c and ovmf-c completed 648 reads, 84 writes and seven flushes
(final request 744). Both stress runs completed 1698 reads, 245 writes
and 42 flushes (final request 1990). Each used a single attachment,
provider, grant set and lease throughout. All four ended with exactly 27
used clusters, including EMPTY. There were no cross-links, lost chains,
mirror differences, unexpected names or payload differences. The stress
images matched their hashes after fresh read-only reboot and exit 0.
No ring exhaustion, reset or replacement during stress. Hosted tests cover
retired completion rejection. The normal SCSI trace does not expose
every live TRB address.

The following results apply separately to sea and ovmf. Local removal.py
checks the failure evidence and images independently. Its successful
verification of a refusal still means the withdrawal gate failed.

* **detach-closed** read 63 sectors. **detach-held** read 71. Both had
  writable preflight rights 4 and 8 committed, zero writes and flushes,
  byte-identical images and fsck exit 0. Generation 3 left inventory.
  The held client rejected read on the old descriptor and opening a path,
  then closed successfully. Both had zero descriptions and refs at shutdown,
  active parent 1, unresolved lease 1, no release or clean receipt, errno 5.
  Idle stale-grant probing was NOT_RUN. The provider's full retired authority
  state cannot be certified. In sunlight-fs/src/vfs/attachment.rs,
  disconnected_attachment explicitly selects read-only devices. An idle
  writable attachment has no uncertain FAT mutation for is_unclean, and
  normal withdrawal requires synchronization on the now absent device.
* **detach-flight** held the HELLO metadata sector at the NBD server.
  The last WRITE10 CDB tag 0xd7 (215), LBA 2050, corresponds to accepted
  request 114. events.jsonl has write-hold, submitted-before-detach,
  scsi_req_cancel for tag 215, then the backend failure reply. The guest
  cancelled endpoint 3, returned Offline with immutable block outcome 17,
  dma_settled=false and application errno -5, exit 1. The trace ends with
  eight writes and one earlier flush, no later accepted request or replay.
  The closed images matched the indeterminate state including the retained
  unreferenced cluster and intact seeds. Non-writing fsck exited 1.
  Quarantine, authenticated unclean receipt, retained fence and DMA, one
  release, then S5 refusal errno 16. Endpoint retirement and slot disable
  succeeded but do not prove controller settlement. The driver logged
  removed generation=2 faulted=false. terminal_shutdown in
  services/sunlight-usb-mouse/src/usb_mouse.rs requires driver.faulted.
  No terminal reset or pin reclamation was inferred from device removal.

All six shutdown.json statuses are null. The host stopped each guest after
the refusal and 30-second wait. The runner's exit-zero assertion failed
in every case. No uncertain backing image was reattached.

**Writable reconnect attempts** sea-reconnect and ovmf-reconnect used
new writable originals and separate fsck-checked copies of B on a
read-only node. The same provisioning record permits the next connection
generation. Both saw source 1 disappear, rejected access, observed source
2 on connection 4, rejected the old descriptor and path again, and closed
the descriptor. No accepted operation using the old authority against the
replacement, no new writable mount, no controller generation change.
Both pairs stayed byte-identical. Both shutdown assertions failed after
errno 5 with lease 1 unresolved, null exit status and host termination.
SeaBIOS also showed one live description owned by PID 40 at shutdown
entry. OVMF showed zero. Native stale grant and lease replay against a
fresh writable owner remains BLOCKED. No terminally fenced controller
was reactivated.

## Scope and evidence

[1](hw-usb-11b-1-qualification.md), [2A](hw-usb-11b-2a-qualification.md),
[2A-1](hw-usb-11b-2a-1-qualification.md), [2A-2](hw-usb-11b-2a-2-qualification.md)
and [2A-3](hw-usb-11b-2a-3-qualification.md) retain their original scope,
failures and artifacts. [Local evidence](../../target/hw-usb-11b-2b-1/)
is under a new ignored directory. Each run has command.json (including
machine options), serial.log, commands.trace, hashes.json, and shutdown.json
when shutdown was attempted. The sibling .pre records fixture creation,
fsck, listing, byte comparisons and before hashes. Each writable boot had
a new random serial and provisioning record. No repairs, writable retries
on used media, provider restarts, controller recovery or authority changes.

Source was dirty HEAD 4645bf4c8fcd4b4445be034b71e317370b944b89, rustc
1.98.0-nightly (8954863c8 2026-06-05). Only the qualification client
and host tooling changed for this work. The native command dispatch requires
both VFS_READ_PROFILE and WRITABLE_FAT_PROFILE for usb-matrix and usb-stress.
No changes to the kernel, driver, FAT policy, ordinary or physical profiles.

QEMU 11.1.4, Q35 TCG, 1536 MiB, one vCPU. Stock SeaBIOS package 1.17.0-2
(bios-256k.bin SHA-256 b7dea28b1ab93d43f427232f5f6ab07c828fd97765d9b1daaf1b1712b39946e2)
and edk2-ovmf 202611-1 with the exact code and private variables pair
pinned in 2A-3. One xHCI 00:04.0, mouse port 1, keyboard port 2, disk port 3.
Controller-fencing experiments use independent PS/2 without the USB keyboard.
The read-only reboot image is 11B-1-resume readonly-final.iso and the fault
image is 2A-3 fault.iso, both archived. Current read.iso includes preflight.
Build hashes below are SHA-256.

## Native path and independent checks

[storagectl](../../sunlight-utils/src/bin/storagectl.rs) uses sunlight_libc
through the authenticated VFS server. USB attachment ownership stays with
that server and the direct Ring 3 xHCI provider. Reservation precedes legacy
probe, one direct claim, no kernel USB-MSC probe. [Clean audit](../../tools/audit_usb_fat_clean.py)
checks VFS registration against block recipient, accepted client, committed
WRITE generation 6 and FLUSH generation 7 under attachment 7, request IDs,
outcomes and every READ10, WRITE10 and SYNC10 in trace order. Initial audit
development incorrectly matched WRITE acceptance to the attachment generation
and placed receipt confirmation after clearance. Corrected both against the
serial protocol and reran unchanged evidence.

Baseline sea and ovmf each have 462 reads, 56 writes and two synchronizations.
The initial mutation sequence is W2050 W1 W7 F W32 W1041 W2068 W2068 W2050.
Request 75 creates HELLO, 105 flushes after FSInfo invalidation and 114
publishes the data. STRIDE spans LBAs 2069–2075. The final baseline SYNC10
is 525. Example CDBs follow.

```text
2a 00 00 00 08 02 00 00 01 00
35 00 00 00 00 00 00 00 00 00
```

Before S5 the audit requires final sync, seal, grant revocation, exactly
one release, clean receipt, authentication and only then clearance. Expected
zero descriptions and refs, no active lease, blocks, transport or flush
pending, retained data or unresolved binding. No claim of allocator-wide
accounting. The provider retains its 16-page DMA arena. ReplacementRings
has 28 one-KiB banks, four per retired binding, seven allocations total.
Live ring circulation within a binding consumes no replacement banks.

Closed 64 MiB images have 512-byte clusters. The audit compares both FATs
(1009 sectors each at 32 and 1041), exact root names, all bytes from
mtype, non-writing fsck.fat -vn and image equality after inspection.
README.TXT and DATA.BIN keep their original 24 and 8192 bytes. HELLO.TXT
contains 41 bytes and STRIDE.BIN contains 3073 bytes generated from
(37i + 19 floor(i/512)) mod 256. The baseline uses 26 clusters. FSInfo
free count is uninitialized, accepted by fsck. Fresh guests reopen both
files, recheck both seeds and reject mkdir with the backing node read-only.
This tests remount across boots. Same-session writable reattachment was
NOT_RUN.

**Failed extended attempts** sea-m and ovmf-m completed one file round
and mkdir. Both reported rmdir=Err(Failed) then failed explicit dir_sync,
exited 1 and were stopped by the runner without S5. Both closed images
passed fsck with 27 clusters. The ordinary rmdir client uses unlink and
sunlight-fat/src/fat/write.rs rejects directories with IsDirectory.
kernel/src/arch/x86_64/syscall.rs sys_dir_sync returns ERR_EIO on a valid
path. Neither is counted as a success. The clean client retains EMPTY,
uses file_sync and relies on the mandatory metadata sync at withdrawal.

Each successful round creates TEMP.BIN exclusively, writes 512 bytes
equal to the round number, extends by 19 of round+1, closes, reopens and
overwrites the first seven with round+2, synchronizes, closes, renames
to MOVED.BIN, reopens and verifies all 531 bytes and EOF, truncates with
O_TRUNC, verifies EOF on a new description and unlinks. Eight rounds
give 64 operations even excluding opens, closes and verification reads.

## HID coexistence

sea-hid and ovmf-hid each passed the same 520-request audit. The host NBD
gate held the first metadata WRITE and first FLUSH separately before
successful replies. For each, events.jsonl records five ordered RX and PUB
pairs before release. Both serial logs have ten hid-completion-during-bulk
records in slot order 1,1,2,1,2 twice. Mouse x +23 and left button 0→1→0
have ack=true. Shift down and up each get keyboard snapshot ACK (the PUB
site follows USB_SNAPSHOT_ACK). Subsequent lowercase shutdown succeeded.
The profile does not print the acknowledged modifier bitmap. Compositor
visibility was NOT_RUN on the text console. Equal clock ticks cannot
establish absolute zero latency.

## First-failure containment

[Original audit](../../tools/audit_usb_fat_failure.py) passed sea-media-error,
ovmf-delayed-media-error, sea-retry-indeterminate and ovmf-indeterminate.
All have 100 reads, eight writes and one earlier flush ending at the same
W2050 (114). The gate applied the final metadata sector before EIO in the
first pair. Status 10 had settled DMA. In the timeout pair it withheld the
reply through status 17 and never applied that sector. Cluster 20 retained
the payload and EOC in both mirrors. The whole-image comparison excludes
only the HELLO modification timestamp. Device error fsck exited 0 with
19 clusters. Timeout exited 1 with one unused 512-byte cluster. All failure
images are retired. The two denied NBD op=3 teardown requests in each
journal have no corresponding guest CDB.

No accepted post-failure operation, replay, compensating write, successful
competing owner or fresh writable admission. Matching unclean receipt and
one release with fence retained. Device error also denied independent
online operations after retirement. Timeout was offline. The latter retained
all 16 pages through the terminal stop, reset and 64 slot disables, with no
restart, doorbell or transfer. Status stayed 17 after DMA settlement.
Both firmware pairs reached guest S5 and exit 0.

**Failed audits** sea-indeterminate, ovmf-media-error, ovmf-retry-media-error
and ovmf-second-media-error reached S5 but had one description and reference
at shutdown entry, zero at pre-S5. The existing assertion requires zero at
entry. These attempts remain failed. The successful OVMF device-error
rerun waited one host second after client exit before typing shutdown.
No guest guard or checker changed.

## Regression controls

Read-only mount and closed disconnect passed under both firmware versions
(read, disconnected, ovmf-mount, ovmf-closed), 64 and 63 sector reads.
sea-replace and ovmf-replace passed with 82 reads, distinct mounts,
connections 3→4, leases 1→2, denied stale descriptor and old unmount,
verified replacement payload, unchanged original and replacement hashes.
These are read-only controls. The replacement copied 11A-2 B.img with
verified SHA-256 2514f1f01736c491798499b44cbda7469efc09d2f7de5ce667c151efe0225766.
They do not authorize reuse of a quarantined medium or prove a fresh
writable grant. Protected FAT on read.elf passed guest poweroff and both
closed-image checks under both firmware versions. The OVMF copy of the runner adds only Q35 and the split firmware pair. Ordinary boot, desktop and orderly shutdown passed with the default PC SeaBIOS machine and OVMF Q35.

hosted.log records three controller ownership passes, 25 FAT, 143 filesystem,
six storage manager, 69 USB and 101 VFS passes. Both delivered=true and
delivered=false quarantine IPC timeouts, lost withdrawal messages, stale
authority, retired ring and reuse error controls passed. Historical VFS
boot_root_seed_precedes_registration_and_writable_service_publication
remains FAIL. Both VFS guards reported zero references and zero growth.

## Commands and reproducibility

These are the recorded invocations in abbreviated loops. Use a new directory
and unique stems on rerun. The wrappers in the evidence directory retain
the exact environment, preflight, firmware and build options. prepare.sh
and build-profile.sh are the 2A-3 scripts with the output directory changed.
The initial write and matrix builds preceded the client changes described
above. run invokes prepare.sh then the runner below, adding the OVMF pair
for ovmf-prefixed names. The runner creates a private variables file.
The archived fault and reboot images were hash checked. The delayed variant
uses the same runner with a one-second sleep before typing shutdown.

```bash
d=target/hw-usb-11b-2b-1
bash "$d/build-profile.sh" write
bash "$d/build-profile.sh" matrix
bash "$d/build-profile.sh" clean
for f in sea ovmf; do
  bash "$d/run" "$f"
  ISO=matrix bash "$d/run" "$f-m" --matrix matrix
  ISO=clean bash "$d/run" "$f-c" --matrix matrix
  bash "$d/run" "$f-hid" --hid
  python3 tools/audit_usb_fat_clean.py "$d/$f" 0
  python3 tools/audit_usb_fat_clean.py "$d/$f-hid" 0
  python3 tools/audit_usb_fat_clean.py "$d/$f-c" 1
  bash "$d/reboot" "$f"
  bash "$d/reboot" "$f-c"
  ISO=clean bash "$d/run" "$f-stress" --matrix stress
  python3 tools/audit_usb_fat_clean.py "$d/$f-stress" 8
  ISO=clean bash "$d/run" "$f-detach-closed" --detach closed
  ISO=clean bash "$d/run" "$f-detach-held" --detach held
  ISO=clean bash "$d/run" "$f-detach-flight" --detach flight --ps2-shutdown
done
bash "$d/failures"
bash "$d/retry"
ISO=fault bash "$d/run" ovmf-second-media-error --fat-fault media-error
PYTHONPATH=tools ISO=fault bash "$d/delay" ovmf-delayed-media-error --fat-fault media-error
for n in sea-media-error ovmf-delayed-media-error sea-retry-indeterminate ovmf-indeterminate; do
  mode=media-error
  if [[ $n == *indeterminate ]]; then mode=indeterminate; fi
  python3 tools/audit_usb_fat_failure.py "$d/$n" "$mode"
  fsck.fat -vn "$d/$n.img"
done
bash -x "$d/hosted.sh"
bash -x "$d/regress.sh"
bash -x "$d/controls"
bash "$d/prepare.sh" disconnected
python3 tools/test_hw_usb_11a_1.py "$d/read.iso" "$d/disconnected.img" "$d/disconnected" --preflight --case closed --cpus 1
python3 tools/audit_hw_usb_11a_3.py "$d/disconnected" closed
```

For example, the expanded writable command after fresh fixture preparation is

```bash
python3 tools/test_hw_usb_11a_1.py "$d/clean.iso" "$d/ovmf-c.img" "$d/ovmf-c" \
  --preflight --writable --contender --fat-mode write --cpus 1 --matrix matrix \
  --ovmf /usr/share/OVMF/x64/OVMF_CODE.4m.fd --ovmf-vars /usr/share/OVMF/x64/OVMF_VARS.4m.fd
```

The build uses cargo build --offline -p sunlight-kernel with these environment
variables set to 1, followed by SUNLIGHT_INPUT_CAPTURE=usb
SUNLIGHT_INPUT_CAPTURE_SERIAL=1 tools/make_hybrid_iso.sh on the kernel ELF.

```text
SUNLIGHT_USB_DIRECT_QEMU SUNLIGHT_USB_FIRMWARE_QEMU SUNLIGHT_USB_RUNTIME
SUNLIGHT_USB_VFS_READ SUNLIGHT_INPUT_DIAGNOSTICS SUNLIGHT_USB_PROVISION
SUNLIGHT_USB_VFS_PREFLIGHT SUNLIGHT_USB_WRITE_TEST SUNLIGHT_USB_VFS_CONTENDER
SUNLIGHT_USB_VFS_WRITABLE_FAT
```

The fault ISO additionally sets SUNLIGHT_USB_VFS_FAULT_PROBES.
The hosted and control scripts run

```bash
rustc --edition=2021 --test kernel/src/usb_direct_grant.rs -o "$d/controller"
"$d/controller"
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-fat -p sunlight-fs -p sunlight-usb-mouse -p sunlight-sm -p sunlight-vfs-server --lib -- --test-threads=1 --nocapture
python3 tools/test_vfs_protected_boot_poweroff.py "$d/read.elf" "$d/protected-new"
python3 tools/test_hw_input_01.py "$d/current.iso" --out "$d/current" --cpus 1 --topology ordinary
```

Additional recorded commands used separate copies of the verified B image.

```bash
for f in sea ovmf; do
  bash "$d/reboot" "$f-stress"
  cp --reflink=auto target/hw-usb-11a-2/B.img "$d/$f-reconnect-B.img"
  fsck.fat -vn "$d/$f-reconnect-B.img"
  ISO=clean bash "$d/run" "$f-reconnect" --detach reconnect --replacement "$d/$f-reconnect-B.img"
done
python3 tools/test_hw_input_01.py "$d/current.iso" --out "$d/current-ovmf" --cpus 1 --topology ordinary --machine q35 --ovmf /usr/share/OVMF/x64/OVMF_CODE.4m.fd --ovmf-vars /usr/share/OVMF/x64/OVMF_VARS.4m.fd
python3 "$d/protected-ovmf.py" "$d/read.elf" "$d/prot-ovmf"
python3 "$d/removal.py"
python3 "$d/summary.py"
```

## Build identities

```text
df9170cc42038c0ba19d948aab31a52ad9f53b532a1f381af570d8cded929c24  target/hw-usb-11b-2b-1/current.iso
4a639004dbef3fc5b3727440e5729c56866365192f0d4a74dd3b112c5e869b17  target/hw-usb-11b-2b-1/clean.iso
3d3fc1dce395d3adffac303f1c0e554782acfd8e7d32725d42f602e7f5c39d2d  target/hw-usb-11b-2b-1/matrix.iso
77c425621b3b6d01afbbb9948015a8af03d8da41242c616a02357546dea36e87  target/hw-usb-11b-2b-1/write.iso
6e798c46b9c01bd59309d91dbe3d9ddb9bb8486c85a3674aa280dbdb66796733  target/hw-usb-11b-2b-1/read.iso
87f6a1e62d709e6f1a1f004c300577c0b97a2081bb7950e453eb9915e48ddd70  target/hw-usb-11b-2b-1/fault.iso
5ad07c3189c6f8c93a567550168b0ff66b87517fcf152e0ddbd16df55ae71f52  target/x86_64-unknown-none/debug/sunlight-kernel
a8668d2b6d7393aea4ea5c863313b4062742b8c1d2848d99eca563129f57ab35  target/hw-usb-11b-1-resume/readonly-final.iso
6303f41a857daf0dbd39b55b90d47be36b1ea484c46c94e64ec2905efb2e026c  kernel ELF from build.log
1223e02f6b8ff122581a4dfd8b51f694fa4b4634d323532f7de26e5405b9f3a8  kernel ELF from matrix.build
d9c7bc82b119c855057e547fa606efa27069ff9383925d238a37ad0aba1f5d2c  kernel ELF from clean.build
656af8251266551aacba493ffad327a2145db600b9bd3aef8abd961b999feba8  read.elf
```

## Fixture SHA-256

Reboots use the corresponding closed hash unchanged. The separate B hash is above. Each row links to the local record.

| Run | Before | Closed |
|---|---|---|
| [disconnected](../../target/hw-usb-11b-2b-1/disconnected/hashes.json) | `53cd1ca48f7904feabb1ab3aa64106f9aed6b711739c0c44dbcd76e5c829c04e` | `53cd1ca48f7904feabb1ab3aa64106f9aed6b711739c0c44dbcd76e5c829c04e` |
| [ovmf](../../target/hw-usb-11b-2b-1/ovmf/hashes.json) | `697670b79791f69e9844933f5825f6c655f4a2a6357afd51cea336e70a65cddc` | `267ce53a18cf5f2603f6eeeb334286033843da6e11c362a78262fec496b2960f` |
| [ovmf-c](../../target/hw-usb-11b-2b-1/ovmf-c/hashes.json) | `2345806ea3b00bbc24439588c6704debe14d97ad1525f460ec53edbf13f20bd9` | `979db3c9b1999439a81eac0602a234db6bc7c391312ec322902478fd3cf29c76` |
| [ovmf-closed](../../target/hw-usb-11b-2b-1/ovmf-closed/hashes.json) | `35de48ac5e913f89d0b4100d65532499de8afd3c61e2a3d0dc3288217bc740b4` | `35de48ac5e913f89d0b4100d65532499de8afd3c61e2a3d0dc3288217bc740b4` |
| [ovmf-delayed-media-error](../../target/hw-usb-11b-2b-1/ovmf-delayed-media-error/hashes.json) | `045dcd4d325f6c93e1e2d8c86acb38785d1ca3fd7612a7585562e2d0c5f7ddc6` | `7b5d443ca1752e8ff69d5a48de1834a36d261d686809dfd82731d973d5a56a56` |
| [ovmf-detach-closed](../../target/hw-usb-11b-2b-1/ovmf-detach-closed/hashes.json) | `767da388dea5d97432e46e6b44abab3368fe7128b70d938fecdcdcd248eb6ac1` | `767da388dea5d97432e46e6b44abab3368fe7128b70d938fecdcdcd248eb6ac1` |
| [ovmf-detach-flight](../../target/hw-usb-11b-2b-1/ovmf-detach-flight/hashes.json) | `3363be4717b21db0e826bc3affa47651e6fd2b92903a27bd87c3a586bf692826` | `5e6f8fe9197e0addee441f1b41507894788a3d5dc4b1efd53bfad03c5ce1b7e6` |
| [ovmf-detach-held](../../target/hw-usb-11b-2b-1/ovmf-detach-held/hashes.json) | `1548b985662421ed1a3b9ead92f30778674b52f895260d418cd2df78d30f58c8` | `1548b985662421ed1a3b9ead92f30778674b52f895260d418cd2df78d30f58c8` |
| [ovmf-hid](../../target/hw-usb-11b-2b-1/ovmf-hid/hashes.json) | `6a8e57ac5d729eace78748e7441745b0590d9ac160ea630036d89c739b9d1732` | `2572f939f26d64a076a5e78602cbeacb37117322d8356302cb1f0835e1e01dbe` |
| [ovmf-indeterminate](../../target/hw-usb-11b-2b-1/ovmf-indeterminate/hashes.json) | `34c38bad7720b1677375e6ea9eef5d7de6c9b45a3a86e81ce3e93db59235380b` | `c76faaea558fc1d8139aa75f6ba40876dce67fc2a2fdde9a10d7a4a5c7921a4d` |
| [ovmf-m](../../target/hw-usb-11b-2b-1/ovmf-m/hashes.json) | `f3bfcccb28cae280bf2a242a1cc067b0c1d9b3df5a1024882092c1263e91195b` | `1ea39fa14ec20ad7f48a9e9361ea54e2e5dafc2b4c853a42f3fe3b3a605f7fe0` |
| [ovmf-media-error](../../target/hw-usb-11b-2b-1/ovmf-media-error/hashes.json) | `38a4237c887489a4dc8d244a2d6e612baf76059d3d05caaacc18dbe6b776e648` | `2b0370263fa6a37596a398eed229d99f50fdd38d594d337cfe1a3d85a33d746b` |
| [ovmf-mount](../../target/hw-usb-11b-2b-1/ovmf-mount/hashes.json) | `efad61317f462a804d6617cec4fb35869ed4c3ec87bdcb88b8274ae2504bb8e0` | `efad61317f462a804d6617cec4fb35869ed4c3ec87bdcb88b8274ae2504bb8e0` |
| [ovmf-reconnect](../../target/hw-usb-11b-2b-1/ovmf-reconnect/hashes.json) | `e600e12997aca23e96447cc337e4072b214eaf49a768149bb1d7a216cbc6fa35` | `e600e12997aca23e96447cc337e4072b214eaf49a768149bb1d7a216cbc6fa35` |
| [ovmf-replace](../../target/hw-usb-11b-2b-1/ovmf-replace/hashes.json) | `9a170027b8998f9d6a13c657a1c721c078e6b5bbfc458ba21df1f3e73ca3d5b0` | `9a170027b8998f9d6a13c657a1c721c078e6b5bbfc458ba21df1f3e73ca3d5b0` |
| [ovmf-retry-media-error](../../target/hw-usb-11b-2b-1/ovmf-retry-media-error/hashes.json) | `8d2ca6e582dc1e9c20b4cc8d38a4f534748a0c9201334d6ba1cf91b05b9a9c84` | `cc068e38e66f9b8ab617c2479a166833dc63219c21dff2db365cc5c2d27111dc` |
| [ovmf-second-media-error](../../target/hw-usb-11b-2b-1/ovmf-second-media-error/hashes.json) | `19b5501d18fb62c296d7bdb9544cb91cd796b640d48aa29271885ebf554d0a62` | `87dd53a07cf75c8612dd4514818857384c9b4b1fa4e81e8f0270d7f239f3737b` |
| [ovmf-stress](../../target/hw-usb-11b-2b-1/ovmf-stress/hashes.json) | `80ccf1cb914f8f9cfe115d66943faa621f2947c39de45f2c640efe68b9213509` | `965ee6041616feee87eed5061e25718dd1bcd9f42ccb8f4355ee08d82a6326d4` |
| [read](../../target/hw-usb-11b-2b-1/read/hashes.json) | `4b8875c1cab609dcdc74df17acce4aed4cda09dc53c17d7229caa92ff6e2a107` | `4b8875c1cab609dcdc74df17acce4aed4cda09dc53c17d7229caa92ff6e2a107` |
| [sea](../../target/hw-usb-11b-2b-1/sea/hashes.json) | `181d06ab8db75aacf05c2a67e907d148548fccaf5b2851a1bfbdb16d62a5dcab` | `a5d3544a7ace70b6ffad63fc75b3f55650041e1403b2d3c15571fe898453b14c` |
| [sea-c](../../target/hw-usb-11b-2b-1/sea-c/hashes.json) | `e5a069f404bf93b1708fd827cb7d5ba737e942b2b6f989f09663300e41d43a2a` | `e7989cc5c6bf5ddfd104f29b1b8b0ac942f92c777cc4502972a28f953216ff44` |
| [sea-detach-closed](../../target/hw-usb-11b-2b-1/sea-detach-closed/hashes.json) | `80ccf1cb914f8f9cfe115d66943faa621f2947c39de45f2c640efe68b9213509` | `80ccf1cb914f8f9cfe115d66943faa621f2947c39de45f2c640efe68b9213509` |
| [sea-detach-flight](../../target/hw-usb-11b-2b-1/sea-detach-flight/hashes.json) | `72c6d9df16d6de886a3ca6ac2b57b7d3340ed0f122f588abd3d58c025a8e0a5c` | `de6d1539d3962f327a561b211d9295cccb224abe169660651a85b4f177c5c5b4` |
| [sea-detach-held](../../target/hw-usb-11b-2b-1/sea-detach-held/hashes.json) | `e6ea436729c529023eca21b19f85e6fc9af12cc1933407fd8453568fce00aba2` | `e6ea436729c529023eca21b19f85e6fc9af12cc1933407fd8453568fce00aba2` |
| [sea-hid](../../target/hw-usb-11b-2b-1/sea-hid/hashes.json) | `a1fb8f0fa90144bd72989c7cf70f365503e0eb366ada44ed9f61c0edd6a655c9` | `2fd8e8327c7437405e115a2d554ed7daa368a8ae71cc697118abdd61cd28a9c7` |
| [sea-indeterminate](../../target/hw-usb-11b-2b-1/sea-indeterminate/hashes.json) | `abcdc99b306935654dcb4f3a7261630c13d9b5eaac03412e88c7abf8b2c3ee65` | `ef56b4efb470821a763a933485cc086dc43725b9414fe44b6fc63152968e99a7` |
| [sea-m](../../target/hw-usb-11b-2b-1/sea-m/hashes.json) | `3b2e08dab2c9facf4b94221560230a6370e5b5a2e18f781127a28f8926eae6c9` | `3cf54cc7e6eb15e038ab4b93c43daa09783c518b4ae1557c240d45685eb55f1f` |
| [sea-media-error](../../target/hw-usb-11b-2b-1/sea-media-error/hashes.json) | `b10921cec8df6dbdf330fa7db34d6af6969c000ca20696e771e68e108f3356de` | `c2936a2a289af9dc8bf9592b2706b363e16602cdfc937d0dde34dc7a259d9b28` |
| [sea-reconnect](../../target/hw-usb-11b-2b-1/sea-reconnect/hashes.json) | `f7001ae89d9faee886cce7113dd4f9b5b96292d1cf9d00e4893a6f725de53490` | `f7001ae89d9faee886cce7113dd4f9b5b96292d1cf9d00e4893a6f725de53490` |
| [sea-replace](../../target/hw-usb-11b-2b-1/sea-replace/hashes.json) | `e9a986aa41e96dca198c42beed657977b60ff1f7f54120da6b199bc8025faf22` | `e9a986aa41e96dca198c42beed657977b60ff1f7f54120da6b199bc8025faf22` |
| [sea-retry-indeterminate](../../target/hw-usb-11b-2b-1/sea-retry-indeterminate/hashes.json) | `110061be4435f25e75ac1af659a5f49e8a3053bcea19d21dca3105633edea5a2` | `195bcad859468f8942891c33932c6c5bfbccc7a8273878c32f5c9c9b56cc428e` |
| [sea-stress](../../target/hw-usb-11b-2b-1/sea-stress/hashes.json) | `caa8554f32fd5b165a7e95e8b6b50c93bb77ee3008d778442d050f49f701efd6` | `f71b8d50042def92961f8e655356839ffd1c0601c44427e6496527981b13a6d1` |

## Remaining SMP restriction

In [OWNER_TERMINAL_FENCE](../../kernel/src/arch/x86_64/syscall.rs#L15333),
`scheduler.online_cores != 1` returns zero before terminal PCI access.
The scheduler lock is dropped before terminal_pci_fence. Cross-core PCI
configuration serialization and stable owner, pending-call and polling
exclusion through both checks remain unresolved. The guard is unchanged.
The host rejected all ten 2/4-vCPU negative checks for matrix stress,
HID, closed, held and in-flight modes. No SMP guest was launched.
