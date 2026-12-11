# HW-USB-11A-2 — Disconnected read-only mount withdrawal

**PASS for the focused native removal objective.** On stock SeaBIOS, one vCPU,
four independent guests removed a mounted FAT device by QMP, released the
original storage lease, and powered off through ACPI S5 (QEMU status 0).
The historical hosted VFS failure remains open. Evidence is under
`target/hw-usb-11a-2/`; each guest has its exact command, serial output,
CDB trace, fixture digest and exit status. Base: `f22b2417b` plus the
uncommitted HW-USB work. Nothing was committed.

| Gate | Status | Evidence |
|---|---|---|
| DISCONNECTED-LEASE-ROOT-CAUSE | PASS | Original removal guest: committed lease 1 with zero descriptions, references, pending blocks and retained data. See the three distinct failure points below. |
| ATTACHMENT-WITHDRAWAL | PASS | Authenticated inventory removal, exact local mount 3 enters Closing, no new path access, withdrawal completes after handles settle. |
| REMOVAL-WITHOUT-OPEN-FILES | PASS | A3: zero handles at disconnect; automatic grant revocation, release and S5. |
| REMOVAL-WITH-OPEN-FILES | PASS | B3: one handle when closing began; application read and new open rejected; ordinary application close, then release. |
| DEFERRED-LEASE-SETTLEMENT | PASS | B3/C4 retained the old attachment across the busy transition. No forced close. |
| EXACTLY-ONCE-LEASE-RELEASE | PASS | One kernel release per lease; C4 rejected old mount unmount after fresh publication without damaging replacement. Hosted duplicate finish and stale revoke leave successor intact. |
| STALE-DESCRIPTOR-REJECTION | PASS | B3 offline; C4 offline and again while source 2 was present. |
| REPLACEMENT-DEVICE-ISOLATION | PASS | No connection-4 data through the old description. Replacement README differs. |
| FRESH-REMOUNT | PASS | C4: fresh SM generation 4, provider grant 75, local mount 11, lease 2; exact replacement payload read and normal unmount. |
| REMOVAL-DURING-OUTSTANDING-READ | PASS | D1: request 27 fetched and asynchronous before removal; emulator cancelled before releasing the held backend; guest returned OFFLINE. |
| DMA-LIFETIME-PRESERVATION | PASS | Focused QEMU scope: controller allocation retained independently; D1 endpoint settlement and slot disable positively acknowledged. No filesystem path reclaims controller memory. Physical or final allocator census NOT_RUN. |
| SHUTDOWN-AFTER-REMOVAL | PASS | A3, B3, C4, D1: all parents Vacant before PM1a 0x604, exit 0. |
| NATIVE-READ-ONLY-MOUNT-REGRESSION | PASS | clean3: pre-login VFS sector zero, list, both exact application payloads, errno 30, normal unmount, S5. |
| HOSTED-VFS-FAILURE | FAIL | Historical, reproduced independently on HEAD sources in both feature configurations. |
| FIXTURE-INTEGRITY | PASS | A and B hashes unchanged. All five traces contain only 00, 12, 1a, 25 and 28 hex. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict and no-growth: zero findings. |

## Where ownership stopped

The Ring 3 controller invalidates the port generation; provider
`Server::idle_wait` removes the exact source via `direct_usb_inventory`.
The original VFS read path already checked the lease's original connection,
so stale reads were fenced. Nothing consumed that inventory change to start
ordinary VFS withdrawal. Even on shutdown, `RetainedStorage::unmount`
moved the backend to a withdrawal work item, then
`DeviceWithdrawal::synchronize -> FatFs::sync_dir -> ensure_healthy`
failed offline before reaching the read-only no-op. The provider also checked
live device equality *before* SM revocation. No release acknowledgment had
been issued. The committed reference belonged to the unfinished attachment,
not to the closed FD, a transport ticket, or DMA.

The VFS service now reconciles the existing namespace against authenticated
per-lease BlockOp 0x110. Only a positive disconnected result starts retirement;
an invalid caller or lease is not a removal receipt. The existing withdrawal
state machine hides Closing mounts before it checks open handles. A busy
provider retains the exact backend in Closing for retry. Read-only retirement
needs no filesystem flush. The USB provider requires its original client,
grant, issuer and device generation, no active transfer and no retained
request on the slot; only VFS read-grant revocation can proceed offline.
SM authenticates and removes the original grant. VFS uses the existing
read-only settle transition (0x106), namespace finish, then release (0x107).
Release clears the active and committed identities only after the ordinary
authority finish check. Uncertain revocation does not count as acknowledgment.

The first fixed guest exposed a third independent problem:
`shutdown_inventory` required `transport_idle()`, which for this direct
provider means *the original device is still present*. Even a Vacant lease
could never satisfy that. Successful offline finish now retires that direct
parent. Shutdown still checks every lease, reference, outstanding request
and unresolved binding; retired direct parents no longer require live media.
Controller retirement, fences, DMA ownership and writable barriers are unchanged.

## Native evidence and accounting

Common initial mount: service epoch 1, local 3, external
`9223372041149743107`, source/parent 1, connection 3, controller 1, lease 1
committed. SM granted the mount to VFS (PID 3, incarnation 50, VM 25) via
provider (9,56,36), role 3, SM generation 3. All cases closed with zero
process descriptions and references, no pending kernel blocks or flush,
no retained data and no active/committed lease. Kernel direct-parent
mapping users are **None**, not a measured USB DMA counter.

| Guest | Open handles and work at removal | Release and final identity | Accepted sectors / matching QEMU READ(10) |
|---|---|---|---:|
| A3 | 0; application finished both reads | automatic release 1 | 63 / 63 |
| B3 | 1; read completed before removal; old FD and path failed | application close, automatic release 1 | 71 / 71 |
| C4 | 1; held across replacement, no in-flight read | close and settle 1; source 2/connection 4, external 9223372041149743115, lease 2; release 2 | 82 / 82 |
| D1 | 1 filesystem read and 1 active USB transfer; caller exited on EIO, zero handles at reconciliation | OFFLINE, original grant revoked, release 1 | 24 / 24 |
| clean3 | no removal; normal close and unmount | release 1 | 64 / 64 |

The acceptance LBAs match the CDBs **in order**. D1's last CDB was submitted,
not successfully read. In D1 the NBD backend held byte offset 1050112,
length 512 (DATA.BIN LBA 2051). The provider dispatched VFS request 27.
QEMU fetched TRB 0x10c7340 with DMA buffer 0x10c7a00 and marked packet
0x7f824c2b1b10 asynchronous. The journal orders hold → outstanding →
QMP-induced SCSI cancellation (tag 54) → backend release. The guest
cancelled the same generation-3 TRB, terminal outcome 3 (OFFLINE);
storagectl returned error -5. Endpoints 1, 3, 4 settled and Disable Slot
returned Ok. All guests reported controller generation 1 retaining one
16-page allocation at 0x10bf000. The filesystem's direct-parent accounting
reported retained/reclaimed DMA 0/0; it does not own those 16 pages. No
extra final provider allocation/quarantine count was directly sampled.

## Reproduction

```sh
D=target/hw-usb-11a-2
SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_USB_VFS_READ=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel "$D/native2.iso"
python3 tools/test_hw_usb_11a_1.py "$D/native2.iso" "$D/A.img" "$D/new-A" --case closed
python3 tools/test_hw_usb_11a_1.py "$D/native2.iso" "$D/A.img" "$D/new-B" --case held
python3 tools/test_hw_usb_11a_1.py "$D/native2.iso" "$D/A.img" "$D/new-C" --case replace --replacement "$D/B.img"
python3 tools/test_hw_usb_11a_1.py "$D/native2.iso" "$D/A.img" "$D/new-D" --case flight
python3 tools/test_hw_usb_11a_1.py "$D/native2.iso" "$D/A.img" "$D/new-clean"
sha256sum -c "$D/before.sha256"
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
```

Both images were freshly created using `truncate -s 64M`, `mkfs.fat -F 32
--invariant` and `mcopy`. Copy the 11A-1 DATA.BIN first (cluster 3), then
its README for A, or the literal `replacement HW-USB-11A-2` plus newline
for B. D's exact range is fixture-specific. The final runs used a tmpfs
copy of the ISO and fresh output directories; logs copied to the evidence
root retain their original paths. SHA-256:

| Artifact | Full digest |
|---|---|
| native2.iso | e84c37c08a631eeb07d5719ab88f14d9e0f6994d59f938876c310f604ce81ea0 |
| A.img | f48d7e01abe6ce9f3a71127cf9ff3aa45839ecae71c5189832352eb0870f2642 |
| B.img | 2514f1f01736c491798499b44cbda7469efc09d2f7de5ce667c151efe0225766 |

## Regressions, failures and scope

Hosted command: `SUNLIGHT_USB_VFS_READ=1 cargo test --offline --target
x86_64-unknown-linux-gnu --lib --no-fail-fast -p sunlight-fs -p
sunlight-vfs-server -p sunlight-sm -p sunlight-usb-mouse`; separate VFS
rerun with `--features vfs-c2e-candidate`. Filesystem 140/140 after adding
the disconnected attachment test, SM 4/4 including duplicate stale revocation,
USB service 50/50. The first filesystem rebuild hit ENOSPC; isolated target
retry passed. The new filesystem test covers busy close, duplicate removal,
retry without finish, duplicate finish after replacement, stale handle,
read-only shutdown and zero final attachments. Native D verifies actual
outstanding-request settlement.

VFS remains 99 passed/1 failed by default and 101/1 with the feature.
The ungated boot-root test calls RESOLVE_PATH, whose dispatch arm requires
vfs-c2e-candidate. Default build returns None at file_channel.rs:108.
With dispatch enabled, line 592 expects ENOENT for /etc/gitconfig but the
committed root seed contains a readable 0644 file, so errno is zero.
The targeted test reproduced both signatures with the VFS, filesystem, IPC
and block sources from HEAD (head-*-retry.log). The initial mixed-manifest
baseline attempt failed Cargo resolution. No assertion or seed was changed.

Ordinary and incumbent one-vCPU regressions used
`tools/test_hw_input_01.py target/hw-usb-08/ordinary-serial.iso --machine
q35 --topology ordinary storage --cpus 1 --out ...`. Storage passed;
ordinary initially timed out entering the desktop, then passed separately.
`tools/test_vfs_protected_boot_poweroff.py target/hw-usb-07/protected-fat.elf
...` initially timed out during boot, then passed S5 and both closed-image
checks. These are reruns of established regression binaries, not newly
built ordinary/protected binaries. The new candidate's boot and native
shutdown were directly exercised in all five focused guests.

First candidate A/B released the lease but failed the final offline
shutdown check. First C attempted remount before release acknowledgment
and failed errno -5. The fixture now synchronously requests old unmount
after close; stale duplicate submission cannot withdraw the fresh mount.
A2/B2/C2 did not complete boot qualification during host filesystem
pressure. C3 verified replacement but its runner waited for an automatic
reaper log even when explicit unmount completed first; C4 checks the actual
replacement verification and S5. Original 11A-1 evidence remains intact.
Physical USB, writable support and the wider firmware/CPU matrix: NOT_RUN.

Files changed for this milestone: `kernel/src/arch/x86_64/syscall.rs`,
`kernel/src/vfs_n1j_test.rs`, `services/vfs_server/src/main.rs`,
`services/vfs_server/src/directory/attachment/native.rs`,
`services/sunlight-usb-mouse/src/storage_ipc.rs`,
`services/sunlight-sm/src/block.rs` (test), `sunlight-fs/src/vfs.rs` (test),
`sunlight-fs/src/vfs/attachment.rs`, `sunlight-utils/src/bin/storagectl.rs`,
`tools/test_hw_usb_11a_1.py`, `tools/usb_read_gate.py`, and this report.
