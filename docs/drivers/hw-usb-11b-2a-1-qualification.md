# HW-USB-11B-2A-1 — Safe unclean withdrawal and shutdown after FAT mutation failure

## Retained lease

In the preserved device-error run, `[VFS-SHUTDOWN] failed lease=5` printed **errno 5 (EIO)** in a field named `lease`. The outstanding lease was **1**. The kernel inventory showed parent 1 Active with committed generation 1 and zero descriptions, references, pending blocks, pending flushes and retained request data. The authenticated VFS shutdown request reached attachment preparation. Preparation closed the mount to new work and rejected its writable FAT quarantine with `FsError::Io` before it could obtain a withdrawal transaction. This was an intentionally retained lease. The clean-only path offered neither a legal FLUSH nor an unclean retirement transition. [Original serial log](../../target/hw-usb-11b-2a/media-error-4-native/serial.log) · [Original qualification](hw-usb-11b-2a-qualification.md)

The baseline FAT first-failure containment and pre-existing IPC-loss probes are preserved. The shutdown coordinator now accepts a quarantined work item after the existing file-description barrier. The attachment owner verifies zero open handles and the exact mount incarnation. VFS sends a distinct unclean retirement request to the authenticated `usbblk` owner. The provider checks the original client (PID, incarnation and address space), its parent and lease, committed child scopes, quarantined reservation and original manager identity. The manager authenticates the existing VFS → provider → manager call chain and revokes the parent and both children together. It retains a revocation result for retries bound to the exact parent grant, peers and medium generations.

The provider removes the live attachment slot and preserves the reservation and quarantine independently of the slot. The unclean receipt and its status query use the original client, provider grant ID and lease. The stored parent carries the original manager and device identities. An absent request has no receipt. A lost acknowledgment can be resolved by a status query or duplicate request. A stale key or client cannot target a replacement. Manager revocation failure, unconfirmed receipt or outstanding logical work keeps the lease retained. The clean synchronization receipt and fence clearance operations remain distinct. The normal unmount command continues to use the clean path.

With an unclean receipt, VFS acquires the original kernel lease's release pin, retires the mount incarnation and commits one release with the existing `0x106` and `0x107` operations. The kernel's copied direct-USB lease is read-only at that boundary, so its release pin issues no hardware FLUSH. All filesystem mutations still run through the Ring 3 provider's authenticated child grants. The resulting unclean withdrawal certifies retirement and fence retention only.

## DMA and platform decision

The provider requires accepted operations to reach a terminal outcome before attachment retirement. On the fenced path, it moves the terminal request to provider-owned quarantine while retaining the outcome and DMA disposition. The provider requires closed mutation admission and the original medium to be unavailable before separating unsettled DMA from its live slot. The existing xHCI fault latch and port retirement stop further submission. The boot controller grant pin remains independent of the VFS lease. Both guests logged generation 1, base `0x10bf000`, 16 retained pages. The pre-S5 kernel field `retained_dma=0` for direct USB describes the fixture lease inventory. The controller's pinned allocation is tracked separately.

The existing kernel shutdown path requires VFS settlement and then checks descriptions, committed leases and kernel transport obligations before the ACPI S5 write. ACPI shutdown itself does not establish that the faulted direct controller has stopped accessing its rings or bounce pages. The unclean receipt reports whether the provider retained unsettled DMA. VFS remembers that disposition across shutdown retries and refuses S5 on this profile while the hardware invariant is unresolved. The boot-loaded trusted VFS service owns that acknowledgment. Existing ACPI, controller ownership, DMA allocation and physical teardown code was left intact. [Kernel shutdown](../../kernel/src/arch/x86_64/syscall.rs) · [Lease inventory](../../kernel/src/vfs_n1j_test.rs) · [Direct DMA grant](../../kernel/src/usb_direct_grant.rs)

## Results

| Gate | Status | Evidence |
| --- | --- | --- |
| RETAINED-LEASE-ROOT-CAUSE | PASS | Errno 5 at clean-only preparation. Lease 1 remained Active in the original run. |
| AUTHENTICATED-UNCLEAN-WITHDRAWAL | PASS | Both native faults received the new provider receipt through ordinary shutdown. Lost request and acknowledgment covered by hosted state tests. |
| EXACTLY-ONCE-LOGICAL-LEASE-SETTLEMENT | PASS | One release per native fault boot, including two shutdown attempts in the fenced case. Hosted release rejects a duplicate and retains a pending request. |
| PROVIDER-FENCE-RETENTION | PASS | Both native receipts record `fence=retained`. Hosted admission denies mutation with the live slot absent and the separate quarantine latch disabled. |
| NO-FALSE-CLEAN-WITHDRAWAL | PASS | Neither fault emits a clean receipt, a clearance or a post-fault FLUSH. Hosted clean and clearance operations reject the unclean reservation. |
| DEVICE-ERROR-WITHDRAWAL | PASS | Original mount and lease retired with settled request DMA. |
| INDETERMINATE-WRITE-WITHDRAWAL | PASS | Original mount and lease retired with outcome 17 and separately retained DMA. |
| DMA-QUARANTINE-PRESERVATION | PASS | Native qualification profile retains the terminal request and the pinned controller allocation. Physical DMA settlement was NOT_RUN. |
| INDEPENDENT-SHUTDOWN-CONTROL | PASS | Existing PS/2 keyboard entered ordinary `shutdown` twice after xHCI fencing. PM1 power-button support was outside scope. |
| DEVICE-ERROR-S5-SHUTDOWN | PASS | Kernel pre-S5 check saw lease 1 Vacant and QEMU exited 0 after the guest ACPI write. |
| INDETERMINATE-WRITE-S5-SHUTDOWN | BLOCKED | No hardware settlement proof. Both guest attempts returned errno 16, with no S5. The harness later terminated QEMU. |
| FRESH-WRITABLE-OWNERSHIP-REJECTION | PARTIAL | Hosted post-retirement WRITE/FLUSH and lease denial, plus native post-fault contention. Native fresh grants were offline after indeterminate retirement. The device-error guest powered off after release, and native post-retirement reacquisition was NOT_RUN. |
| NO-POST-FAILURE-MUTATION | PASS | Both native CDB traces end at the failed WRITE. No accepted block operation, SYNC CACHE, replay or metadata compensation followed. |
| INDEPENDENT-IMAGE-AUDIT | PASS | Expected whole-image deltas match both closed fixtures, excluding four volatile directory timestamp bytes. Original fixture payloads compare byte for byte. |
| CLEAN-WRITABLE-WITHDRAWAL-REGRESSION | PASS | Native creation, reopen/readback, synchronous withdrawal, one release, clean receipt and clearance, S5. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict and no-growth checks both report zero Ring 0 ownership references and zero growth. |
| HW-USB-11B-2B-ADMISSION | BLOCKED | Indeterminate S5 remains blocked and native post-retirement authority probes are incomplete. Full writable FAT and physical write readiness remain blocked. |

## Native observations

Source baseline `4645bf4c8` plus the changes below. The final fault-profile kernel SHA-256 was `aad00b7e98d5a4dd44bf597d48d97b00d9a39a83eec811acfda1063ccfbf9e4f`. ISO SHA-256 was `5de0f31cb5b27097d40729b3f2eb9b2c5d5555aae97a2665fbceef55506cc593`. Both fault boots used stock SeaBIOS, Q35 and one vCPU with fresh 64 MiB one-sector-cluster FAT32 images. The second boot enabled the emulated i8042 and omitted the USB keyboard. The resulting storage connection generation was 2 instead of 3, so its boot provisioning record used generations 2 and 3. The native shell path stayed the same.

Both runs used source 1, mount `9223372041149743107`, kernel lease 1, provider parent grant 7, manager parent generation 5 and children 6 (WRITE) and 7 (FLUSH). The VFS peer was `Peer(3, 50, 25)`, provider `Peer(9, 56, 36)` and the independent contender `Peer(43, 92, 102)`. The provider owned controller generation 1. Competing raw WRITE/FLUSH were rejected before the failure. After quarantine both boots rejected the held contender's lease/WRITE/FLUSH with `1/1/1`. New WRITE/FLUSH grants returned `1/1` for the device error and `3/3` (offline) after controller fencing. Remount returned `-5` and `-2` respectively. The existing clean unmount probe returned `-16` in both boots. [Device-error serial log](../../target/hw-usb-11b-2a-1/media-error/serial.log) · [Indeterminate serial log](../../target/hw-usb-11b-2a-1/indeterminate/serial.log)

| Evidence | Device error | Indeterminate WRITE |
| --- | --- | --- |
| Last accepted request | 114, WRITE child 6, LBA 2050, 512 bytes | Same request ID, scope and extent |
| Transport disposition | PossiblySubmitted, SCSI sense `0xB/0/6`, outcome 10, DMA settled | PossiblySubmitted, timeout, outcome 17, DMA unsettled, storage detached with `faulted=true` |
| NBD gate | Held WRITE, applied directory update, replied EIO | Held WRITE until status 17, replied EIO with no application of the held sector |
| Logical retirement | One unclean provider retirement and one kernel release | One unclean provider retirement and one kernel release across two shutdown attempts |
| Shutdown | Zero descriptions/refs, Vacant and no unresolved kernel lease or transport obligations, PM1a `0x604`, S5 `0x2000`, QEMU exit 0 | Terminal request/DMA retained, S5 refused twice, `shutdown.json` reports null |
| Before SHA-256 | `7b0f30cd4b5e3720d26d0657a3679e853f0a4f893502f77cfe91551801203664` | `20d0f3471118d982e0e6a57f84ed0452cd70f30b21ba164241fc22aa80636776` |
| Closed SHA-256 | `2d70029bfb45fa83d2293b3b72b61f749e649c53ef15eeee265e53542a6f9308` | `2b2e775a098abcfb1f27e90a77b51d085c33558b0bf00ca2d66e47c36d970570` |

Both SCSI traces contain eight WRITE(10) and one SYNCHRONIZE CACHE(10), ordered as `W2050 W1 W7 F W32 W1041 W2068 W2068 W2050`. Request 105 supplied the pre-failure barrier. Both traces also contain 100 READ(10), 101 TEST UNIT READY and one each of INQUIRY, MODE SENSE(6) and READ CAPACITY(10). The two NBD `unexpected-mutation` events in each run are emulator backing-node FLUSH attempts at teardown. The gate rejected them, and no corresponding guest CDB was emitted. [Device-error CDBs and NBD](../../target/hw-usb-11b-2a-1/media-error/) · [Indeterminate CDBs and NBD](../../target/hw-usb-11b-2a-1/indeterminate/)

The independent whole-image comparison constructed the expected image from its before image and the previously qualified failure state. Six sectors changed in both boots. FSInfo counters at LBAs 1 and 7 were invalidated, both FATs (32 and 1041) retained cluster 20 as EOC, and LBA 2068 retained all 41 payload bytes. The root entry at LBA 2050 had start cluster 20 and size 41 after the device error. The indeterminate image retained the old zero-length entry with no cluster pointer. `fsck.fat -vn` exited 0 for the device error and 1 for the indeterminate image, reporting one orphaned cluster and leaving the image unchanged. `mdir` and `mtype` independently verified directory contents and the original README/DATA payloads. Both failure images are preserved separately and retired from use. [Device-error image audit](../../target/hw-usb-11b-2a-1/media-error.audit.log) · [Indeterminate image audit](../../target/hw-usb-11b-2a-1/indeterminate.audit.log)

## Commands and regressions

Evidence root `target/hw-usb-11b-2a-1/`. The evidence-local build and fixture scripts were copied from 2A with a new output root. The fault build uses `SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_USB_VFS_READ=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_VFS_PREFLIGHT=1 SUNLIGHT_USB_WRITE_TEST=1 SUNLIGHT_USB_VFS_CONTENDER=1 SUNLIGHT_USB_VFS_WRITABLE_FAT=1 SUNLIGHT_USB_VFS_FAULT_PROBES=1`, `cargo build --offline -p sunlight-kernel` and `tools/make_hybrid_iso.sh` with USB input diagnostics.

```sh
d=target/hw-usb-11b-2a-1
bash "$d/build-profile.sh" fault-qualified
for mode in media-error indeterminate clean; do bash "$d/prepare.sh" "$mode"; done
python3 tools/test_hw_usb_11a_1.py "$d/fault-qualified.iso" "$d/media-error.img" "$d/media-error" \
  --preflight --writable --contender --fat-mode write --fat-fault media-error --cpus 1
python3 tools/test_hw_usb_11a_1.py "$d/fault-qualified.iso" "$d/indeterminate.img" "$d/indeterminate" \
  --preflight --writable --contender --fat-mode write --fat-fault indeterminate --ps2-shutdown --cpus 1
python3 tools/test_hw_usb_11a_1.py "$d/fault-qualified.iso" "$d/clean.img" "$d/clean" \
  --preflight --writable --contender --fat-mode write --cpus 1
python3 "$d/check-fault.py" media-error
python3 "$d/check-fault.py" indeterminate
python3 target/hw-usb-11b-2a/audit-fat.py IMAGE.before.img IMAGE.img 20 HELLO
fsck.fat -vn IMAGE.img
mdir -i IMAGE.img ::/
mtype -i IMAGE.img ::/README.TXT
mtype -i IMAGE.img ::/DATA.BIN
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-fat -p sunlight-fs \
  -p sunlight-usb-mouse -p sunlight-sm -p sunlight-vfs-server --lib -- --test-threads=1 --nocapture
rustc --edition=2021 --test kernel/src/usb_direct_grant.rs -o "$d/controller"
"$d/controller"
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
```

The four core hosted suites passed 238 tests (25 FAT, 142 filesystem, 65 USB, six manager). The VFS suite passed 100 tests including the new authenticated lease settlement probe and failed the historical `boot_root_seed_precedes_registration_and_writable_service_publication` case. A repeat with `--features sunlight-vfs-server/vfs-c2e-candidate` passed the same 238 core tests and 102 VFS tests, with the boot-root seed case still failing. Both original quarantine notification loss cases ran and preserved the production fence-denial assertions. Both standalone controller tests passed. Hosted message-loss cases omit request delivery or ignore the first receipt in the production state transitions. Native packet-loss injection was NOT_RUN. [Hosted default](../../target/hw-usb-11b-2a-1/hosted.log) · [Hosted candidate](../../target/hw-usb-11b-2a-1/hosted-candidate.log)

The clean writable guest reopened the 41-byte HELLO and 3073-byte STRIDE files. The trace contains 56 WRITE(10) and two SYNCHRONIZE CACHE(10) CDBs. The final successful SYNC10 was request 525, followed by sealing, revocation, release, clean receipt, fence clearance and S5. Closed-image validation passed `fsck.fat -vn` and independent byte comparisons of all four files. The native competing writer was rejected on the clean and fault profiles. [Clean serial log](../../target/hw-usb-11b-2a-1/clean/serial.log) · [Clean image audit](../../target/hw-usb-11b-2a-1/clean.audit.log)

The current-source read-only build used the first seven USB environment variables listed above, ending with `SUNLIGHT_USB_VFS_PREFLIGHT=1`. Its kernel SHA-256 was `e5178741454c51c681c4a11ffc9c5c7c41739998a449191b90c5f60c0b3061fc`, and the ISO SHA-256 was `052469fcd3261e9f795623a50400e6b908e92ae78484fc67a801a1768a47f620`. The read-only mount guest verified both fixture files, unmounted, released lease 1 and reached S5. The disconnected guest observed zero handles at removal, withdrew the mount automatically, released lease 1 once and reached S5. Both whole-image hashes stayed unchanged and both traces contained only discovery and READ commands. The protected FAT harness also passed both closed-image checks and guest S5 on this current-source ELF. Its pre-S5 inventory recorded both VirtIO parents Vacant and retained 20,480 DMA bytes per parent with zero reclaimed. The earlier ELF replay passed separately. [Read-only mount audit](../../target/hw-usb-11b-2a-1/readonly-mount.audit.log) · [Disconnected audit](../../target/hw-usb-11b-2a-1/readonly-disconnect.audit.log) · [Protected FAT log](../../target/hw-usb-11b-2a-1/protected-current/serial.log)

```sh
SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 \
  SUNLIGHT_USB_VFS_READ=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 SUNLIGHT_USB_PROVISION=1 \
  SUNLIGHT_USB_VFS_PREFLIGHT=1 cargo build --offline -p sunlight-kernel
cp --reflink=auto target/x86_64-unknown-none/debug/sunlight-kernel "$d/readonly.elf"
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 \
  tools/make_hybrid_iso.sh "$d/readonly.elf" "$d/readonly.iso"
bash "$d/prepare.sh" readonly-mount
bash "$d/prepare.sh" readonly-disconnect
python3 tools/test_hw_usb_11a_1.py "$d/readonly.iso" "$d/readonly-mount.img" "$d/readonly-mount" --preflight --cpus 1
python3 tools/test_hw_usb_11a_1.py "$d/readonly.iso" "$d/readonly-disconnect.img" "$d/readonly-disconnect" --preflight --case closed --cpus 1
python3 tools/audit_hw_usb_11a_3.py "$d/readonly-mount" mount
python3 tools/audit_hw_usb_11a_3.py "$d/readonly-disconnect" closed
python3 tools/test_vfs_protected_boot_poweroff.py "$d/readonly.elf" "$d/protected-current"
python3 tools/test_vfs_protected_boot_poweroff.py target/hw-usb-11b-0b/read.elf "$d/protected"
```

The ordinary build used no USB profile overrides. Its kernel SHA-256 was `b0c4083fe593c9bdbb5101f02bd065720485bce0c8f9a36e1440e2f86b7ac521`, and the ISO SHA-256 was `a2c727df46aa75915efc78f7d7f2bf36855807aa196e195f9b95c420410eab53`. The unmodified input harness passed stock SeaBIOS boot, desktop login, PS/2 session switching, ordinary shell shutdown and QEMU exit 0. A concurrent evidence-local rerun waiting for the earlier sunshell registration marker also passed. [Ordinary host log](../../target/hw-usb-11b-2a-1/ordinary.host.log) · [Ordinary serial log](../../target/hw-usb-11b-2a-1/ordinary/1cpu-ordinary/serial.log)

An additional indeterminate replay used a fresh fixture and the same final ISO. The evidence-local harness typed the existing `sunlightctl usb future quarantine` command after both shutdown refusals and the one original lease release. Fresh WRITE and FLUSH grants both returned OFFLINE, and the diagnostic exited 0. Its image SHA-256 went from `d2119d885a949d8e901ce35b1e3ffed4204d234f7d21a1fd2d6a972786509b16` to `fd650423ee619614eeaa9e3e48cc7142ced014360336012b3a4d8fbc2b55d025`. The independent audit again found one release, the expected closed-image delta and no accepted block operation after request 114. [Post-retirement serial log](../../target/hw-usb-11b-2a-1/indeterminate-post-retirement/serial.log) · [Post-retirement audit](../../target/hw-usb-11b-2a-1/indeterminate-post-retirement.audit.log)

```sh
cargo build --offline -p sunlight-kernel
tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel "$d/ordinary.iso"
python3 tools/test_hw_input_01.py "$d/ordinary.iso" --out "$d/ordinary" --cpus 1 --topology ordinary
bash "$d/prepare.sh" indeterminate-post-retirement
PYTHONPATH=tools python3 "$d/post-retirement.py" "$d/fault-qualified.iso" \
  "$d/indeterminate-post-retirement.img" "$d/indeterminate-post-retirement" \
  --preflight --writable --contender --fat-mode write --fat-fault indeterminate --ps2-shutdown --cpus 1
python3 "$d/check-fault.py" indeterminate-post-retirement
```

## Attempts retained

- The original 2A device-error shutdown refusal and the original USB-keyboard/QMP shutdown limits remain in their preserved evidence. Earlier attempts remain in the [2A](hw-usb-11b-2a-qualification.md), [11B-1](hw-usb-11b-1-qualification.md), [0E](hw-usb-11b-0e-qualification.md) and [0F](hw-usb-11b-0f-qualification.md) qualification records.
- `media-first/` was the initial implementation replay. It passed device-error unclean retirement, S5 and the closed-image audit before the separately retained DMA request and retryable manager revocation were added.
- `build-final-failed.log` records Rust E0061 at the existing unacknowledged-publication compensation call after the internal withdrawal signature changed. The call site was updated and subsequent builds succeeded.
- `indeterminate-first/` used PS/2 successfully for login and shell, then failed before mutation. Omitting the USB keyboard shifted the disk's connection generation from 3 to 2, which the first host record did not authorize. The harness timed out waiting for the NBD WRITE; the fresh image remained unchanged. The final PS/2 run used a corresponding provisioning record and a separate fresh fixture.
- `hosted.log` and `hosted-candidate.log` retain the VFS boot-root seed failures. The default failed while unwrapping the file-channel result. The candidate reached the `/etc/gitconfig` assertion and returned 0 where the test expects errno 2.
- QEMU after the two intentional indeterminate shutdown refusals was terminated by the harness. That exit is excluded from S5 qualification.

## Changed files

- `ipc/src/{block_grant,usb_storage}.rs` define the unclean revocation, retirement and status operations.
- `services/sunlight-sm/src/block.rs` adds parent/child revocation and an authenticated idempotent retry result.
- `services/sunlight-usb-mouse/src/{lease,request_outcome,storage_ipc,quarantine_tests}.rs` retain protected admission and terminal request ownership and test the state boundaries.
- `services/vfs_server/src/{directory/attachment/native,device_lease/settlement_tests,usb_volume}.rs` authenticate withdrawal, settle the existing logical lease, preserve the shutdown DMA disposition and exercise the release lifecycle.
- `sunlight-fs/src/vfs/attachment.rs` adds quarantined withdrawal for the trusted shutdown coordinator.
- `tools/test_hw_usb_11a_1.py` adds the existing PS/2-only keyboard topology for the fenced case and checks two ordinary shutdown refusals.
- This qualification report.

The milestone leaves the writable profile opt-in and limited to disposable QEMU fixtures. No physical WRITE, provider replacement, DMA reclaim or persistent quarantine was attempted. Nothing was committed or pushed.

## Independent rerun of the staged implementation

The working tree already contained the production changes, qualification ISO, earlier runs and draft report. This rerun used the same SHA-256 verified fault-qualified ISO and two newly formatted images. The additional files changed were `sunlight-fs/src/vfs/storage_tests.rs` and `tools/audit_usb_fat_failure.py`. The former exercises actual shutdown preparation with an outstanding description, closure, failed clean commit, return to Closing after missing confirmation, unclean commit and duplicate rejection. It counts device writes and flushes through backend drop. The latter makes the closed-image and trace checks available outside the evidence directory and matches the unclean receipt to the quarantined client, grant, connection and lease.

```sh
d=target/hw-usb-11b-2a-1
for mode in media-error indeterminate; do
  n=$mode-review
  bash "$d/prepare.sh" "$n"
  extra=()
  if [[ $mode == indeterminate ]]; then extra+=(--ps2-shutdown); fi
  python3 tools/test_hw_usb_11a_1.py "$d/fault-qualified.iso" "$d/$n.img" "$d/$n" \
    --preflight --writable --contender --fat-mode write --fat-fault "$mode" "${extra[@]}" --cpus 1
  python3 "$d/check-fault.py" "$n"
  python3 tools/audit_usb_fat_failure.py "$d/$n" "$mode"
  sha256sum "$d/$n"{.before,}.img
  fsck.fat -vn "$d/$n.img"
  for f in README.TXT DATA.BIN; do mtype -i "$d/$n.img" "::/$f" | cmp - "$d/$f"; done
done
```

Both runs repeated request 114, parent grant 7, client (3, 50), controller 1, the CDB sequence above and one release of lease 1. Both independent comparisons passed. No further accepted operation or clean receipt appeared. The device-error guest reached S5 and exited 0. The PS/2 guest refused S5 twice with DMA retained and was terminated by the harness. The orphan remained on disk. See `media-error-review.checked.log`, `indeterminate-review.checked.log` and the corresponding serial, fsck and NBD logs under the evidence root.

| Fixture | SHA-256 before | SHA-256 after |
| --- | --- | --- |
| media-error-review | 55614dc2ddd5e82b9bd51c7f9a7d6152133d679916c5a0775abbe0bba23f41bc | 56be6ce6060fa7c1d390ea3ddf6e8a2b34852ae3f1387d9e1d731989ca9164d7 |
| indeterminate-review | 31f6b232aea8b3e0bda6c1813ad138e105bafb6e421cb476c308ce119d6b8a76 | 6c4bf0280e3d6fa667550132f4fe1e71d782507418d39105bfff33ca7b41f04a |

The default hosted command above passed 239 core tests including the new shutdown test. VFS again passed 100 and failed the boot-root seed test at file_channel.rs line 108 (`review-hosted.log`). Both controller tests and both ownership checks passed again (`controller-review.log`, `review-check.log`, `review-no-growth.log`). Clean, protected, read-only and ordinary boot results above come from the earlier preserved milestone runs.
