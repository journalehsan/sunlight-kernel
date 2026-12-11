# HW-USB-10C — Native cache synchronization

The opt-in Ring 3 provider can issue SCSI SYNCHRONIZE CACHE (10) on the
provisioned Q35 fixture. The 09F, 10A and 10B evidence and failed attempts
remain in their original reports. Production publication and physical
mutation remain blocked.

## Authorization and ordering

The host-only fw_cfg record adds assertion bit 6 for whole-device
synchronization of this exclusive, disposable, unmounted medium. The existing
storage manager authenticates the provider and recipient and checks the
provisioned attachment, geometry, controller and connection identity, and
authorization epoch. With the assertion, an independent FLUSH grant covers
LBA 0 through the end of this device. A legacy FLUSH grant advertises no
executable whole-device scope. The WRITE grant retains its original LBA and
byte limits. Neither right implies the other. The provider accepts only zero
LBA and zero count for FLUSH. This profile admits no VFS mounts or foreign
owners; a deployment allowing incompatible leases would need independent
device-wide coordination before using this contract.

Acceptance occurs when the provider installs the request with its monotonic
ID. The bounded queue selects the lowest pending ID across clients and
executes a single BOT exchange at a time. New admissions during an active
exchange return Busy. Submission occurs on the CBW transfer; the software
submission marker conservatively means possibly submitted. Completion requires
the tagged CSW and valid signature, length, residue and status. The terminal
label is installed after the exchange and any REQUEST SENSE; STATUS only
observes that retained label. DMA disposition remains separately tracked.
Queued cancellation prevents submission. Late cancellation cannot change the
mutation result. Neither command is replayed. Earlier successful writes on
the same connection precede the barrier; later writes fall outside it. A
flush cannot change an earlier failed or uncertain write result.

## Meaning of success

The 10-byte CDB is `35 00 00 00 00 00 00 00 00 00`: IMMED=0, whole LUN,
no BOT data phase. See the SBC SYNCHRONIZE CACHE (10) command definition.
The 16-byte variant is unnecessary for the supported fixture. WRITE OK means
command completion without a separate synchronization guarantee. FLUSH OK
means the device completed this explicit barrier. Unsupported opcode sense
maps to UNSUPPORTED; established device failure maps to SCSI; lost completion
after possible submission maps to INDETERMINATE (17). Admission failures
return before a request is submitted.

Upstream QEMU `hw/scsi/scsi-disk.c` dispatches SYNCHRONIZE CACHE through
`blk_aio_flush`; `scsi_aio_complete` returns GOOD after checking the
backend result. The fixture uses qcow2 over a local file, with
`cache.direct=off,cache.no-flush=off` on the overlay file node and a
read-only raw base. Flushes are enabled through the block stack. S5 and
reboot evidence cannot establish survival of host crashes, emulator kills,
or physical power loss.

## Reproduction

```sh
D=target/hw-usb-10c
env SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 SUNLIGHT_USB_WRITE_TEST=1 cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel "$D/flush.iso"
python3 tools/test_hw_usb_06.py "$D/flush.iso" "$D/focus" --flush --future --authority --runtime --takeover --cpus 1
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-ipc -p sunlight-sm -p sunlight-block -p sunlight-usb-mouse --lib --features sunlight-usb-mouse/usb_write_test
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
```

The hosted suite passed 311 tests; both VFS guards reported zero findings.
The focused runner uses QEMU 11.1.4, stock SeaBIOS and one vCPU. It keeps
`serial.log`, `commands.trace`, `provision.json`, `fixture-hashes.json`,
`write-verification.json` and the resolved image under the run directory.

## Focused native result

The first focused run passed, including the fresh guest in `focus/reboot`.
SeaBIOS identified itself as Arch Linux 1.17.0-2-2. ISO SHA-256:
`dffc8bbdf15cd7b0e9374ba030623192aaadc461d86940b5bb00e9f1a52ca5a3`.

Controller 1, connection 3: the manager authenticated provider
`Peer(9, 56, 36)`, WRITE recipient `Peer(43, 92, 102)` and FLUSH recipient
`Peer(44, 93, 104)`. Manager grant generations 3 and 4 carried rights 5 and
9 respectively. WRITE request 6 and FLUSH request 8 each reached outcome 0
with DMA settled. The trace recorded tag 0xb (`2a 00 00 00 00 02 00 00 01 00`)
before tag 0xc (`35 00 00 00 00 00 00 00 00 00`), exactly once each.
B rejected both rights (Denied); C rejected both (ReadOnly).

Both guests reached ACPI S5 and QEMU exit 0. Independent native reads of
LBA 1–3 yielded FNV-1a `b4d48dc316d28b25` before WRITE and
`b19e451e52824125` after FLUSH and again after reboot. Host verification
matched the full resolved image; only bytes 1024–1535 changed, all to
`0xa5`. SHA-256:

| Image | Hash |
|---|---|
| A base, before and after | `feb47c8a8a2c0fb94812b82a1993ed70767c03a51342cb7e077db407820ecffa` |
| A resolved, observed and expected | `29d247f046517e079754bc3df9c8ec097193121b4a6bc9412619039371829da7` |
| A modified region | `2ea16988ca9a3b973ff11693e6de4bd078775655cd6715c5a06a120f71b3e827` |
| B base (no new overlay data) | `cd1f99318724cda2b6c9ae16409a80abdd5a584f7f8a1fa7a032e0dfca7fcb2e` |
| C read-only, before and after | `482513134c99a1099ba28ad693432c2d383a138f52ca8227df3736bf5c482c81` |

The independent `--flush-uncertain --future --authority --runtime --takeover
--cpus 1` run reached a real NBD FLUSH (cookie 1). The journal orders
`flush-hold`, `client-indeterminate`, then `flush-failure-reply`. Request 6
returned 17 after a transport timeout with `dma_settled=false`. The trace
contains one SYNCHRONIZE CACHE and zero writes. The same candidate passed the
separate `--write-uncertain` regression: WRITE request 6 returned 17 with
DMA unsettled, once. Neither path reported persistence.
After the failure reply, the NBD peer received a second backend FLUSH
during teardown and rejected it as unarmed. The SCSI trace contains no
second guest SYNCHRONIZE CACHE; the backend journal and guest trace count
different boundaries.

The first OVMF 1-vCPU sweep attempt failed at
`[TTY-IPC] shell cap lookup succeeded` before WRITE or FLUSH.
`matrix-ovmf/1cpu/guest-failure.txt` preserves the primary failure; the runner
printed the subsequent missing expected WRITE trace/image mismatch.
OVMF firmware SHA-256:
`8985ccc0468b62b941acc9162a9088f28b9d5679fffb6c4f31e828d6442b0476`.
SeaBIOS 1 vCPU also passed the multi-block sweep, including closed image
comparison and reboot. See the separate sweep logs for subsequent cells.

## Independent gates

| Gate | Status | Evidence boundary |
|---|---|---|
| NATIVE-SYNCHRONIZE-CACHE | PASS | SeaBIOS 1 vCPU: native CDB and successful device status. |
| FLUSH-AUTHORIZATION | PASS | Independent rights and both medium exclusions in focused run. |
| FLUSH-SCOPE-ENFORCEMENT | PASS | Explicit whole-device grant; ranged request rejected before submission. |
| WRITE-FLUSH-ORDERING | PASS | Focused WRITE completion followed by FLUSH from a different client process; trace agrees. |
| FLUSH-DEVICE-STATUS | PASS | Valid CSW on the focused successful FLUSH. Native negative statuses remain open. |
| FLUSH-FAILURE-HANDLING | PARTIAL | Existing hosted classifier checks; native failure scenarios open. |
| NATIVE-INDETERMINATE-FLUSH | PASS | Genuine held NBD FLUSH, timeout and native status 17. |
| NO-AUTOMATIC-RETRY | PASS | Exactly one CDB in each separate uncertain mutation run. |
| PERSISTENCE-AFTER-S5 | PASS | Full closed resolved image matches. |
| PERSISTENCE-AFTER-REBOOT | PASS | A fresh guest independently authorized and read the same resolved data. |
| ABRUPT-EMULATOR-TERMINATION | NOT_RUN | Separate experiment. |
| PHYSICAL-POWER-LOSS-DURABILITY | NOT_RUN | No physical writes. |
| EXACT-MODIFIED-REGION | PASS | Full image comparison and both exclusion fixtures checked. |
| HID-DURING-WRITE | NOT_RUN | 10B post-operation HID remains distinct. |
| HID-DURING-FLUSH | NOT_RUN | No held operation with acknowledged input. |
| NATIVE-MALFORMED-WRITE | PARTIAL | Hosted tests only; historical crashing scenario not repeated. |
| STALE-WRITABLE-GRANT-MATRIX | NOT_RUN | Six-cell qualification remains open. |
| NATIVE-FIRMWARE-CPU-MATRIX | PARTIAL | Focused cell passed. Extended persistence sweep logs are under `matrix-sea*` and `matrix-ovmf*`; HID overlap and stale grants remain open. |
| DMA-LIFETIME | PARTIAL | Shared lifecycle; physical settlement NOT_RUN. |
| CONTROLLER-FENCING | PASS | Native WRITE and FLUSH timeout runs; physical settlement remains open. |
| ORDINARY-BUILD-WRITE-DISABLED | PARTIAL | Existing compile-time gate; current native ordinary replay open. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict and no-growth both zero. |
| HW-USB-11-VFS-INTEGRATION-READINESS | BLOCKED | Native uncertainty and writable matrix remain open. |
| PRODUCTION-WRITE-READINESS | BLOCKED | Opt-in disposable QEMU fixture only. |
| PHYSICAL-WRITE-READINESS | BLOCKED | No physical mutation or settlement evidence. |

Changed files: `services/sunlight-sm/src/block.rs`,
`services/sunlight-usb-mouse/src/storage_ipc.rs`,
`services/sunlight-usb-mouse/src/usb_mouse.rs`,
`services/sunlight-usb-mouse/src/usb_mouse/storage.rs`,
`services/sunlightctl/src/usb_storage.rs`, `sunlight-block/src/usb_msc.rs`,
`tools/test_hw_usb_06.py`, `tools/usb_read_gate.py`, and this report.
