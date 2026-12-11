# HW-USB-09 — PARTIAL

Native writes remain disabled. The independent issuer and the two prerequisite
guest lifecycle qualifications are unfinished. No fixture was opened for write.
The [HW-USB-08 report](hw-usb-08-qualification.md) retains the firmware, input,
fencing, regression and physical diagnostic evidence, including the historical
display IPC and desktop reactivation failures.

## Two archived failures

Both guests used QEMU 11.1.3, Q35 TCG, 1536 MiB, SATA CD, no i8042,
xHCI 00:04.0 and mouse/keyboard/disk on ports 1/2/3. Exact invocations and
enumerations are in command.json and topology.json beside each serial.log.

- Stock SeaBIOS 1.17.0 (SHA256 b7dea28b1ab93d43f427232f5f6ab07c828fd97765d9b1daaf1b1712b39946e2),
  target/hw-usb-08/router/4cpu: data TRB 0x10ce400 submitted at 90130 ms,
  completed with 1024 bytes at 90170 ms. The client reported error=Offline.
  Observing a submission in a serial file does not hold the device in flight
  until device_del. This trace does not qualify removal during the data TD.
- OVMF 202608-1 (SHA256 2a489a243844bc210f46c6d2093766830a97763ee1456ef83f8b3ae033f41f4c),
  target/hw-usb-08/ovmf/1cpu: data TRB 0x116e400 submitted and completed
  at 67510 ms, then cancel returned Stale. The guest clock resolves 10 ms.
  A warm-up read does not establish that the next command remains in flight.
- Both archived media-hashes.json files record the same before/after SHA256:
  feb47c8a8a2c0fb94812b82a1993ed70767c03a51342cb7e077db407820ecffa.
  No fresh guest measurements or grant identities were obtained.

## Production changes and limits

In services/sunlight-usb-mouse/src/storage_ipc.rs completion of an authenticated
read publishes copied bytes and a terminal result after storage_read returns.
Previously STATUS/CHUNK could rewrite OK to Offline after removal or report
Pending during another request. The retained result now stays with the original
client and request until expiry or release. New operations still need a valid
grant. Repeated CANCEL of a retained cancelled request now acknowledges the
same cancellation. A late CANCEL leaves a completed read alone. The active
request remains pinned until the transport returns; that return alone does
not prove DMA settlement. Request acceptance, dispatch, cancellation receipt
and normal terminal publication have diagnostic markers. ipc/src/usb_storage.rs
exposes PID and incarnation for correlating these records.

The current kernel caller check requires both the live controller owner and a
live UID 0 recipient session. LIST still creates the read handle in the USB
server. The deviced registry's driver metadata is insufficient evidence for
grant issuance. There is no independent authenticated grant, no media policy
and no verified revocation/settlement transaction. No write CDB was added.

| Milestone | Status | Boundary |
|---|---|---|
| USB-LIFECYCLE-FAILURE-AUDIT | PARTIAL | Archived TD ordering established; cancellation receipt and DMA settlement absent in historical traces. |
| USB-SEABIOS-4CPU-REMOVAL | FAIL | Original assertion; no synchronized rerun. |
| USB-OVMF-1CPU-CANCELLATION | FAIL | Original assertion; no synchronized rerun. |
| BLOCK-CAPABILITY-ISSUER | NOT_RUN | Independent issuer not implemented. |
| BLOCK-SERVICE-IDENTITY | PARTIAL | Existing authenticated interactive caller only. |
| BLOCK-GRANT-REVOCATION | NOT_RUN | No independent grants. |
| BLOCK-DISPOSABLE-MEDIUM-AUTHORIZATION | BLOCKED | No trusted provisioning binding. |
| USB-SCSI-WRITE / USB-SCSI-FLUSH | BLOCKED | Safety gates open. |
| USB-WRITE-DATA-INTEGRITY / USB-WRITE-PERSISTENCE / USB-UNCERTAIN-WRITE | NOT_RUN | No writes or flushes. |
| USB-MIXED-STRESS / USB-HID-DURING-WRITE / USB-HID-DURING-FLUSH | NOT_RUN | No writable guest run. |
| USB-HID-LATENCY-MATRIX / USB-IDLE-CPU | NOT_RUN | Prior measurements remain in HW-USB-08. |
| USB-RESOURCE-SETTLEMENT | PARTIAL | Read lifecycle changed; no fresh hardware evidence. |
| USB-CONTROLLER-FENCING / USB-STANDARD-FIRMWARE-REGRESSION | NOT_RUN | No new guest run. |
| INCUMBENT-STORAGE-REGRESSION / PROTECTED-FAT-SMOKE | NOT_RUN | Previous passes retained. |
| VFS-OWNERSHIP-GUARDS | PASS | Fresh strict and no-growth checks returned zero. |
| HOSTED-VFS-BASELINE-FAILURE | FAIL | Historical independent failure; not rerun. |
| PHYSICAL-DIAGNOSTIC-ISO | PARTIAL | HW-USB-08 physical.iso retained; no new image tested. |
| PHYSICAL-QUALIFICATION | NOT_RUN | T440p and ProDesk checklists in HW-USB-08; no hardware evidence. |
| USB-LIVE-HANDOFF | BLOCKED | No replacement-owner admission or platform settlement. |

Fresh checks:

~~~sh
cargo check --offline -p sunlight-usb-mouse
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-usb-mouse -p sunlight-block --lib
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
~~~

The library checks do not exercise the server IPC dispatch in a guest.
