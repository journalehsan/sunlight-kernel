# HW-USB-09A — PARTIAL

The completed-result repair passed in six fresh native guests. Cancellation
and removal during a hardware-owned transfer are **not qualified**. Historical
evidence and outstanding writable-storage, issuer and authorization limitations
remain as recorded in [HW-USB-09](hw-usb-09-qualification.md).

## Native results

Evidence root: `target/hw-usb-09a`. Each USB guest has its own command.json,
serial.log, topology.json (after enumeration), and media-hashes.json. All use
Q35 TCG, 1536 MiB, SATA boot CD, no i8042, one xHCI at 00:04.0, mouse,
keyboard and read-only disk on ports 1, 2 and 3. The installed emulator is
11.1.4; native USB runs selected the archived 11.1.3 binary. Stock SeaBIOS
1.17.0 SHA256 b7dea28b1ab93d43f427232f5f6ab07c828fd97765d9b1daaf1b1712b39946e2;
OVMF 202608-1 SHA256 2a489a243844bc210f46c6d2093766830a97763ee1456ef83f8b3ae033f41f4c.
Fresh diagnostic ISO SHA256 18924c940f490fdcef6a092b98dde2ed73694dbc0e29cb88e51fe560f250e39f.

| Attempt | Outcome |
|---|---|
| Archived ISO and original harness, SeaBIOS 4, once | Old assertion passed this time. TD 0x10ce400 got a disconnect diagnostic. No hold or authenticated request-to-TD settlement proof. Original failure stands. |
| Archived ISO and original harness, OVMF 1, once | FAIL before storage test: root login succeeded, shell capability lookup failed before shell registration. Historical Stale not reproduced. |
| Fresh retained test, SeaBIOS 4 then 1 and 2; OVMF 1 then 2 and 4 | All six first attempts passed; one retained read and one replacement read per configuration. No retries. |
| Fresh held removal, SeaBIOS 4, once | FAIL. Final guest marker was request 2's 1024-byte data doorbell, TRB 0x10ce460, port 3 generation 3. Final emulator records were slot 3 endpoint 3 start and async, transfer 0x7f6b14115f60. No verified removal, terminal result or settlement. QEMU failed to terminate normally and required SIGKILL. |

In the two historical configurations the authenticated process was (40,89),
controller generation 1. Request 2, grant 1, connection 3 completed with
1024 bytes, FNV-1a 339f9cbf8622f125. At SeaBIOS guest time 17050 ms
TRB 0x10ce460 completed; OVMF at 17310 ms completed TRB 0x116e460.
The native probe waited for INFO Offline after QMP device_del, required READ
Offline, twice required CANCEL Stale and re-read STATUS and all copied chunks.
After RELEASE it required STATUS, CANCEL and RELEASE Stale before signaling
device_add. Old grant READ then returned Stale; request 4 on grant 3 and
connection 6 returned the same payload. The harness required one terminal
publication for the original ID and a successful independent client exit.

## Synchronization and limits

The original harness polls a serial file (100 ms normally, 5 ms in selected
windows), finds the first result then a later byte-count marker, and sends
device_del on a different channel. Guest IPC cancellation also follows a warm-up
read rather than a handshake. The doorbell precedes bulk-submit logging;
neither file visibility nor a rate limiter acknowledges that QEMU still owns
the TD. QMP replies do not acknowledge guest removal processing. Serial delivery
and host observation are asynchronous; their individual delays were not
measured. Guest ticks are 10 ms; same-tick submit and completion are ordered
by the event stream and do not establish zero absolute latency.

The retained probe uses causal guest/host handshakes across a retained result
and device generations. The separate experimental held test inserts a read-only
blkdebug node, arms read_aio before command submission, requests wait_break,
and enables emulator xHCI tracing. Capability probes: HMP qemu-io rejected
the standalone tool's -r option; breakpoint text on stdout also broke the
ordinary JSON-only QMP reader. The experimental reader separates recognized
breakpoint lines. With the in-process breakpoint the guest reached a real
async TD, but the control sequence did not complete. The first run did not
journal individual monitor acknowledgments and its teardown timeout masked
the original exception. It cannot distinguish a wait_break stall from a
device_del/drain stall. Subsequent harness cleanup bounds termination and
preserves the original exception. This does not prove a USB cancellation bug
or that every native backend is unsuitable. An independently controllable
backend plus a journal of backend, QMP and USB events is still needed.

READ acceptance installs the pending request before replying. run_next pins
one slot; transport publishes the TRB and rings the doorbell. Successful
transfer completion matches the event and copies data; only after transport
returns does the service copy the read into client storage and publish OK.
CANCEL changes a pending outcome, not device ownership; selection skips
already cancelled requests, STATUS on the active slot stays Pending, and
the active slot is excluded from reaping. After transport return a dead
client is discarded or a retained cancellation is preserved. Completed
results survive generation loss, while new operations validate grants.
Expiry or explicit release retires a result. Disconnect detection is not
equivalent to Disable Slot completion, and transport return is not evidence
that DMA pages were reclaimed. Timeout fences the controller in source.

| Gate | Status | Evidence boundary |
|---|---|---|
| HARNESS-RACE-AUDIT | PASS | Independent asynchronous observation and action identified. |
| DETERMINISTIC-TRANSFER-SYNCHRONIZATION | PARTIAL | Completed boundary works; outstanding action not qualified. |
| NATIVE-COMPLETED-RESULT-PRESERVATION | PASS | Six retained probes. |
| NATIVE-REPEATED-CANCELLATION | NOT_RUN | Repeated Stale against success does not test retained Cancelled. |
| CANCEL-BEFORE-SUBMISSION | NOT_RUN | No independent queued case. |
| CANCEL-DURING-HARDWARE-TRANSFER | NOT_RUN | Zero synchronized attempts. |
| COMPLETION-BEFORE-CANCELLATION | PASS | Two late cancels and unchanged payload for each retained request. |
| REMOVE-DURING-HARDWARE-TRANSFER | BLOCKED | One failed SeaBIOS attempt, zero OVMF attempts, zero qualified repetitions. |
| REMOVE-AFTER-COMPLETION | PASS | Physical QMP detach and guest generation loss. |
| CLIENT-EXIT-DURING-TRANSFER | NOT_RUN | No synchronized exit. |
| DMA-SETTLEMENT | PARTIAL | Completed read TD and successful Disable Slot after completion; held case unsettled. |
| LATE-COMPLETION-REJECTION | NOT_RUN | Replacement isolation tested only after completed read. |
| SEABIOS-4CPU-REGRESSION | PARTIAL | Retention passed; held removal blocked. |
| OVMF-1CPU-REGRESSION | PARTIAL | Retention passed; in-flight cancellation not qualified. |
| NATIVE-LIFECYCLE-MATRIX | PARTIAL | Six completion cases; ten-repeat cancellation/removal requirement unmet. |
| HID-RESPONSIVENESS-REGRESSION | PARTIAL | Native keyboard login, pointer motion, button transitions and hotplug passed; no fresh held-transfer router-ack proof. |
| FIXTURE-INTEGRITY | PASS | All nine USB guest fixture before/after SHA256 feb47c8a8a2c0fb94812b82a1993ed70767c03a51342cb7e077db407820ecffa. |
| CONTROLLER-FENCING | NOT_RUN | No new timeout or replacement-owner qualification. |
| ORDINARY-BOOT | PASS | Archived ordinary image, one vCPU, fresh desktop and orderly shutdown both with and without incumbent storage. |
| PROTECTED-FAT | PASS | Archived protected ELF, fresh ACPI shutdown and both closed-image checks. Boot SHA256 c5a43a8a306a5bf43c2f7141242f85887edcdf1fccd4b835c987a0fe9de48a6f; second fd49e6c76479c042243d5bf3e2b6a22cf7d3f9dbd9f71fd22a4d4284af813e0b. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict and no-growth checks each returned zero. |

Concurrent clients not retested. No changes to production execution, fencing,
authority or writable storage. Historical hosted VFS and display IPC failures
remain recorded in HW-USB-08.

## Reproduction

Changed for 09A: services/sunlightctl/src/usb_storage.rs (runtime diagnostic
client), tools/test_hw_usb_06.py (opt-in probes and bounded teardown), and
this report. Use new output directories per attempt; the harness creates
the fixture and logs there.

```sh
export PATH="$PWD/target/hw-usb-08/qemu/usr/bin:$PATH"
D=target/hw-usb-09a
SEA=/usr/share/qemu/bios-256k.bin
OVMF=target/hw-usb-08/ovmf-pkg/usr/share/edk2/x64/OVMF.4m.fd
SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 bash tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel "$D/router.iso"
python3 tools/test_hw_usb_06.py target/hw-usb-08/router.iso "$D/replay-router" --runtime --takeover --cpus 4 --firmware "$SEA"
python3 tools/test_hw_usb_06.py target/hw-usb-08/router.iso "$D/replay-ovmf" --runtime --takeover --cpus 1 --firmware "$OVMF"
python3 tools/test_hw_usb_06.py "$D/router.iso" "$D/retained-sea" --runtime --retained --takeover --cpus 4 1 2 --firmware "$SEA"
python3 tools/test_hw_usb_06.py "$D/router.iso" "$D/retained-ovmf" --runtime --retained --takeover --cpus 1 2 4 --firmware "$OVMF"
python3 tools/test_hw_usb_06.py "$D/router.iso" "$D/held-sea" --runtime --held-remove --takeover --cpus 4 --firmware "$SEA"
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
python3 tools/test_hw_input_01.py target/hw-usb-08/ordinary-serial.iso --out "$D/ordinary" --machine q35 --topology ordinary storage --cpus 1
python3 tools/test_vfs_protected_boot_poweroff.py target/hw-usb-07/protected-fat.elf "$D/protected-fat"
```
