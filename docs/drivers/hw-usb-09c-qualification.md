# HW-USB-09C — native active-transfer qualification

Cancellation and unplug both reached a real outstanding xHCI data TD with the
independent 09B authority intact. The guest remained interactive while the
read was held. This is Q35/TCG evidence. No physical controller, IOMMU,
platform-wide DMA retirement, writable medium or writable command was tested.

## Previous stall and choice of control

Read both [09A](hw-usb-09a-qualification.md) and [09B](hw-usb-09b-qualification.md).
09B independently passed system-service authorization **and** a pre-login read:
the supervised authorized child verified 512 bytes and its unprivileged
counterpart was denied before credentials were entered. Administrative reads
were a different test.

In `target/hw-usb-09a/held-sea/4cpu`, the final serial record was request 2's
data TRB 0x10ce460 (1024 bytes); the emulator started slot 3 EP 3 and marked
packet 0x7f6b14115f60 async. The parent log recorded a 15-second termination
timeout. The old harness armed blkdebug in the guest emulator, called HMP
wait_break synchronously on the sole QMP stream, then used that same stream
for device_del and resume. It did not journal these calls. There is **no
post-hold measurement** of QMP status, guest timers, keyboard, independent
guest IPC, or interrupt service. Neither a guest interrupt/IPC defect nor an
xHCI, USB MSD or backend deadlock can be assigned from that archive.

The installed QEMU 11.1.4 lists blkdebug, throttle and NBD; qemu-io supports
breakpoints; qemu-storage-daemon is installed; nbdkit was not found. Throttling
does not acknowledge a specific outstanding read. The new harness uses QEMU's
built-in read-only NBD client and a private host Unix socket. Its single-client
fixture server opens the image read-only. It withholds exactly one 1024-byte
reply at offset 512 after arming; unrelated reads before arming pass normally.
Only the host backend worker waits. No production delay or VM pause is used.
The independent watchdog closes the backend on failed release, which is a
failed attempt, never a successful settlement. One guest-emulator process
drives the only xHCI, mouse, keyboard and storage on root ports 1, 2 and 3.

A new failure exposed a specific synchronization hazard: waiting for the
device_del **reply** before releasing the read left QEMU draining the backend.
In remove-02 the reply followed the three-second watchdog. QEMU and HID had
been responsive before removal. This reproduces a limitation of that control
ordering; it does not identify the unjournaled 09A stall. The corrected probe
sends device_del independently, observes the emulator detach/SCSI cancellation
trace while the reply is withheld, releases the backend, and then collects QMP
and guest evidence separately.

## What constitutes a pass

An armed NBD read alone does not qualify. The harness requires a guest
bulk-submit and QEMU fetching that TRB with the target length, its guest
physical data pointer, slot/endpoint start and matching async packet, with no
packet completion. Serial carries SM issuance and caller, provider, request,
controller and connection identities. The backend journal uses monotonic host
nanoseconds and sequence numbers; neither host time nor serial file visibility
is used as a guest hardware clock. One request is active at the provider.

The host sends real button and Shift transitions through the controller before
releasing the read. For client actions a final distinct mouse movement (dx=37)
sets a diagnostic status bit **only during the bulk loop**. The request owner
observes it via ordinary authenticated STATUS. The guest issues the real
operation; the host waits for its acknowledgment before releasing the NBD
reply. The opt-in image also withholds dispatch of a one-block LBA 7 read to
test admission and revocation before submission. Neither control issues grants
or changes the hardware deadline. Ordinary builds omit these behaviors.

Native examples (raw artifacts under `target/hw-usb-09c/`):

- **Cancel, cancel-01/4cpu:** SM generation 2 to (39,88,94), provider
  (9,56,36), local grant 3, request 4, controller 1/connection 3. Guest
  tick 16310: slot 3 EP 3 TRB 0x10ce490. Emulator fetched data pointer
  0x10cf000; packet 0x7f8ac40897d0 async. Journal 2 hold, 3 outstanding,
  4 QMP running, 5 active cancellation and premature RELEASE denied,
  6 backend release. Guest tick 16360: matching 1024-byte completion,
  transport Ok, retained Cancelled. Two further cancels returned OK, STATUS
  remained Cancelled, one RELEASE succeeded and the next was Stale. No
  successful terminal publication replaced the cancellation. The data page
  remains part of the controller arena; this proves reuse after transfer
  settlement, not physical page free.
- **Remove, remove-03/4cpu:** recipient (42,91,100), local grant 3, request 4,
  same controller/connection/slot/endpoint/TRB and data address, packet
  0x7fbb38186e40. Journal 5 device_del sent; 6 emulator entered device_del and
  cancelled SCSI tag 7; 7 backend release; 8 QMP reply; 9 host observed guest
  disconnect. Guest marked the target TD disconnected, published Offline once,
  and completed Disable Slot for generation 3. The same client rejected its old
  grant, obtained local grant 5 for connection 6, and verified request 6's
  1024 bytes (FNV-1a 339f9cbf8622f125). The controller implementation drains
  the event ring after Disable Slot and before clearing per-device memory.
  This validates cancelled old work followed by reuse, not injection of a
  stale hardware event after slot/address reuse.
- **Lifecycle, lifecycle-01/4cpu:** request 4 was admitted, revoked at SM,
  remained Pending, denied a second READ, cancelled before dispatch, released
  and became Stale. No SCSI command in the entire test window. Client exit
  during request 6 preceded backend release; the provider discarded the result
  after transport returned. Request 8 returned Busy for active REVOKE_GRANT;
  revocation succeeded after settlement, a new READ was denied, and the retained
  payload was unchanged. Request 10's client stopped SM through SunlightD; SM
  PID 22 was reaped before release. Both copies of the admitted read had hash
  1541a0a60f4c3b25; a new read on the same grant failed closed.
- **Fence, fence-01/1cpu:** the host held the reply beyond the unchanged
  1000-ms guest deadline. Request 4 returned Timeout; port 3 generation 3 and
  both HID siblings detached with faulted=true. The host then released the
  backend. No fresh controller owner was installed. Fencing preserves the
  retained arena; a timeout or client return does not prove page retirement.

## Gate results

| Gate | Status | Boundary |
|---|---|---|
| PREVIOUS-QEMU-STALL-INVESTIGATION | PARTIAL | Archived last TD known; original blocking call and post-hold liveness unmeasured. |
| NONBLOCKING-TRANSFER-CONTROL | PASS | External reply gate, live QMP, timers, HID and authenticated IPC; independent release during removal drain. |
| ACTIVE-DMA-EVIDENCE | PASS | Guest identities and TD joined to emulator DMA address, packet, async state and backend hold. QEMU only. |
| CANCEL-BEFORE-SUBMISSION | PASS | Queued request 4; no dispatch or SCSI command; retired request stale. |
| CANCEL-DURING-HARDWARE-TRANSFER | PASS | Active receipt and rejected RELEASE before matched TD completion. |
| REPEATED-CANCELLATION | PASS | Two retained acknowledgments, unchanged status, one result retirement. |
| COMPLETION-BEFORE-CANCELLATION | PASS | Fresh authority regression, two Stale cancels preserving retained success after detach. |
| REMOVE-DURING-HARDWARE-TRANSFER | PASS | QMP detach initiated with held async packet, guest Offline, Disable Slot, fresh-grant read. |
| CLIENT-EXIT-DURING-TRANSFER | PASS | Actual client exit before release and provider discard after transport. |
| GRANT-REVOCATION-DURING-TRANSFER | PARTIAL | Actual pre-submit revocation and post-settlement revocation passed. Provider rejects REVOKE_GRANT as Busy while dispatching. Successful SM revocation *during* DMA is BLOCKED by the established route. |
| ISSUER-FAILURE-DURING-TRANSFER | PASS | Supervised issuer stopped/reaped; submitted operation retained, new read denied. |
| DMA-SETTLEMENT | PASS | Matched TD completion on cancellation, completed Disable Slot on removal, retained/fenced arena on timeout. No platform-wide free claim. |
| LATE-COMPLETION-REJECTION | PARTIAL | Old SCSI work cancelled, old generation invalid, replacement read verified. Deliberate post-reuse stale event injection NOT_RUN. |
| CONTROLLER-FENCING | PASS | Native unresolved-TD timeout fenced controller and withdrew siblings. Fresh owner after quarantine NOT_RUN. |
| HID-RESPONSIVENESS | PARTIAL | Real mouse/keyboard acknowledgments during hold, 10-ms ticks; queue capacity and parked IPC waits unchanged. No independent queue high-water or busy-loop CPU measurement during hold. |
| NATIVE-FIRMWARE-CPU-MATRIX | PASS | Active cancellation and removal in all six cells; each historical cell exceeded ten successes per action. |
| BLOCK-AUTHORITY-REGRESSION | PASS | Pre-login positive/negative, admin, cross-process, revoke, issuer stop/restart, retained success, fresh read, read-only enforcement, S5. |
| FIXTURE-INTEGRITY | PASS | Closed fixture SHA-256 feb47c8a8a2c0fb94812b82a1993ed70767c03a51342cb7e077db407820ecffa. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict zero; no growth zero. |
| WRITABLE-STORAGE-PREREQUISITES | BLOCKED | No writable-medium authorization, writable commands or flush qualification. |

## Attempts, repetitions and timings

| Firmware | vCPUs | Qualified active cancellations | Qualified active removals | Failed active attempts |
|---|---:|---:|---:|---|
| Stock SeaBIOS | 1 | 1 | 1 | 0 |
| Stock SeaBIOS | 2 | 1 | 1 | 0 |
| Stock SeaBIOS | 4 | 13 | 12 | 3 removal attempts |
| OVMF | 1 | 12 | 11 | 1 removal attempt |
| OVMF | 2 | 1 | 1 | 0 |
| OVMF | 4 | 1 | 1 | 0 |

Totals: **29 cancellations and 27 removals**. No completion-first race counted.
In addition, one each of queued cancellation/revocation, exit, active revoke
attempt, issuer loss and timeout fencing passed on their own criteria.

- remove-01 (SeaBIOS 4): NBD held the right read, but the serial reader
  matched a partially written line before the TRB identity was available.
  Precondition FAIL; wait now requires the full data length and newline.
- remove-02 (SeaBIOS 4): drain/watchdog failure described above. Guest
  observed Offline and disabled the slot, but replacement READ returned SCSI
  sense 0b0006 after backend termination. Not counted.
- remove-03 and cancel-01 (SeaBIOS 4): one success each.
- historical-sea and historical-ovmf: each initial ten-pair guest completed
  four cancels and three removals. The fourth removal command did not deliver
  a target NBD request before its deadline. No outstanding transfer was
  established for either failure; cause of the lost precondition unresolved.
- repeats-sea and repeats-ovmf: four fresh boots each, two full pairs per boot,
  all eight pairs passed in each configuration. No failed directory reused.
- matrix-sea (1,2) and matrix-ovmf (2,4): one full pair per cell, all passed.
  No ten-repeat claim for these four cells. Active scenarios ended by harness
  teardown; S5 was independently required in the boot and authority regressions.

The replayable audit joins 58 journaled active request rows to SM's issuance
and native TD identity (`target/hw-usb-09c/ledger.json`); the two successful
development runs before the result-row journal existed are reported separately
above. In those 58 windows, 174 keyboard completion-to-router acknowledgments
measured 0–10 ms (median 0) and 147 mouse acknowledgments measured 0–20 ms
(median 0). A zero means same 10-ms guest tick. Button down/up and modifier
down/up preceded transport settlement. The final image logs decoded Shift in
the acknowledged snapshot. The HID sampler's `during` flag requires a
*successful* storage TD completion; on unplug/timeout the separate audit checks
publication before disconnect/fencing instead. No production interrupt-rate,
CPU or physical-latency claim follows from this sample.

## Reproduction and regression evidence

Changed for 09C: `kernel/build.rs` (diagnostic profile invalidation),
`services/sunlight-usb-mouse/src/{main.rs,storage_ipc.rs,usb_mouse/storage.rs}`,
`services/sunlightctl/src/usb_storage.rs`, `tools/test_hw_usb_06.py`,
`tools/usb_read_gate.py`, `tools/audit_hw_usb_09c.py`, and this report. Other dirty files predate 09C.
QEMU direct runs used installed 11.1.4. Archived ordinary/authority regression
images ran with the archived 11.1.3 on PATH. Nothing was committed or pushed.

~~~sh
D=target/hw-usb-09c
SEA=/usr/share/qemu/bios-256k.bin
OVMF=target/hw-usb-08/ovmf-pkg/usr/share/edk2/x64/OVMF.4m.fd
SUNLIGHT_USB_ACTIVE_TEST=1 SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 bash tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel "$D/active3.iso"
python3 tools/test_hw_usb_06.py "$D/active3.iso" "$D/repeats-sea" --active pair --repeats 2 --guests 4 --runtime --takeover --firmware "$SEA" --cpus 4
python3 tools/test_hw_usb_06.py "$D/active3.iso" "$D/repeats-ovmf" --active pair --repeats 2 --guests 4 --runtime --takeover --firmware "$OVMF" --cpus 1
python3 tools/test_hw_usb_06.py "$D/active3.iso" "$D/lifecycle-01" --active lifecycle --runtime --takeover --firmware "$SEA" --cpus 4
python3 tools/test_hw_usb_06.py "$D/active3.iso" "$D/fence-01" --active fence --runtime --takeover --firmware "$SEA" --cpus 1
python3 tools/test_hw_usb_06.py "$D/active3.iso" "$D/matrix-sea" --active pair --runtime --takeover --firmware "$SEA" --cpus 1 2
python3 tools/test_hw_usb_06.py "$D/active3.iso" "$D/matrix-ovmf" --active pair --runtime --takeover --firmware "$OVMF" --cpus 2 4
python3 tools/test_hw_usb_06.py "$D/active3.iso" "$D/final-authority" --authority --issuer-loss --runtime --takeover --cpus 1 --firmware "$SEA"
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-ipc -p sunlight-sm --lib
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
PATH="$PWD/target/hw-usb-08/qemu/usr/bin:$PATH" python3 tools/test_hw_usb_06.py target/hw-usb-09b/qualified.iso "$D/authority" --authority --issuer-loss --runtime --takeover --cpus 1 --firmware "$SEA"
PATH="$PWD/target/hw-usb-08/qemu/usr/bin:$PATH" python3 tools/test_hw_input_01.py target/hw-usb-08/ordinary-serial.iso --out "$D/ordinary" --machine q35 --topology ordinary storage --cpus 1
python3 tools/test_vfs_protected_boot_poweroff.py target/hw-usb-07/protected-fat.elf "$D/fat-retry"
python3 tools/audit_hw_usb_09c.py "$D" > "$D/ledger.json"
~~~

Use a new output directory for active probes. Each guest retains command.json,
topology.json, serial.log, xhci.trace, events.jsonl and closed-image hashes.
The diagnostic ISOs active, active2 and active3 have SHA-256 respectively
55c5c4db0950a4a5dd8751b21a747e4de6e5a2b410fe8299aad1a63d9681636f,
40e9d64511b2b4847d50b667752c5dbcb17bff25b6ab40deb9e0c67cc1f419b7,
e57eef0141304350fb6a74770c326ab6bfc210ce18519a4fd016b7855dc88626.
The first FAT run could not bind QMP in the sandbox; the retry passed S5,
payload comparison and fsck on both closed images. Ordinary and incumbent
storage boots reached the desktop and S5. Hosted IPC (179) and SM (2) passed.
Historical hosted VFS and display IPC failures remain in 09A/08; neither
was reclassified by this run. The authority/issuer regression passed again
on active3.iso, including fresh grant, payload verification and S5. All 22
closed USB fixture files independently matched the expected before/after hash.
