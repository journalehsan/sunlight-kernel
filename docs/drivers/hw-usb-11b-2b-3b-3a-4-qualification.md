# HW-USB-11B-2B-3B-3A-4 — SeaBIOS 2 idle grant

Historical A3 FAIL. One fresh replay PASS. HW-USB-11C, production writable
and physical writable readiness remain BLOCKED.

## Historical evidence

target/hw-usb-11b-2b-3b-3/sea2-idle/command.json: default SeaBIOS,
Q35 i8042 off, 1536 MiB, two vCPUs, xHCI 00:04.0, idle removal
without replacement or held file. In serial.log USB claimed and exposed
its endpoint (479–485), discovered source 1 (549), and VFS read sector
zero on connection 3 (1096). Session config and shell registered
(1118, 1567). Launcher exit 0 was not waiter success.

Storage manager logged role 1 issues from provider PID 9 for PID 43:
generation 3 rights 5 (WRITE window 2+4), then generation 4 rights 9
(FLUSH, 131072 blocks), same epoch (1974–81). The second issue is the
last successful authority observation. In services/sunlightctl/src/usb_storage.rs:227
the waiter checks WRITE before requesting FLUSH, then signals ready.
Thus WRITE returned successfully; Denied (1988) localizes to FLUSH grant
setup, before any expected rejection under an exclusive lease. Signal
failure has a different error. Waiter exited 1 (1991–95); storagectl
PID 44 returned -5 before mount (2168–84), consistent with missing ready.
The harness timed out on remove armed. No device_del, settlement proof
or S5; unchanged hash and process reap cannot establish grant retirement.

services/sunlight-sm/src/block.rs:221 logs issuance before reply delivery.
In services/sunlight-usb-mouse/src/storage_ipc.rs:448 a missing accepted
authority reply becomes DENIED. authority_call collapses IPC failure
(including possible timeout) and unexpected label, word or capability
count. The original lacks raw IPC result, reply shape and slot retirement.
Capture those per generation on recurrence. No evidence of an intended
policy refusal, incomplete startup, harness synchronization error or
established production defect. Replay cannot identify the underlying cause.

## Focused replay

Stem target/hw-usb-11b-2b-3b-3a-4/1; references below are serial.log lines.
Fresh disposable copy of sea2-idle.before.img checked with fsck.fat -vn;
starting image and archived write.iso hashes match original hashes.json.
Unchanged tools/test_hw_usb_11a_1.py with --preflight --writable --contender
--fat-mode write --cpus 2 --detach idle. No added waits or retries.

| Gate | Status | Evidence |
|---|---|---|
| DETACH-GRANT-ROOT-CAUSE | PARTIAL | Historical FLUSH setup denial localized; reply failure unresolved. |
| STORAGE-READINESS | PASS | Endpoint 483, session config 1079, VFS sector zero OK 1207, shell 1565. |
| GRANT-LIFECYCLE | PASS | Issues 1926–29; lease 1 committed rights 4/8 (2669–71); independent IDs 5/6 saw exclusive BUSY and mutation denied (2729). After removal fresh grants refused and old lease/write/flush denied (5723–46). |
| APPLICATION-VISIBLE-RESULT | PASS | README and DATA read (2773,3168); HELLO and STRIDE reopened and verified (3519,5696); invalidated access and stale mount rejected (5710–11); storagectl exit 0 (5750). |
| NATIVE-DETACH | PASS | Mount 9223372041149743107 (2668), armed held=None (5697), source 1 removed (5702), authenticated unclean withdrawal with zero handles (5708–09). |
| RESOURCE-SETTLEMENT | PASS | 5829–31: zero descriptions/refs, Vacant parent 1, no commit, lease, pending blocks, transport, mapping users, flush, retained data/DMA or unresolved work. |
| CLEAN-SHUTDOWN | PASS | Guest ACPI S5 write 5834; shutdown.json status 0. |
| INDEPENDENT-IMAGE-AUDIT | PASS | tools/audit_usb_fat_removal.py exit 0 (1.audit): FAT copies, payloads, request trace and read-only fsck passed. FSInfo free count uninitialized; no repair or remount. |
| REQUIRED-REQUALIFICATION-SCOPE | NOT_RUN | Fresh OVMF 2 stress and OVMF 1 clean writer/readback pairs remain required. |

Preserve all [ledger](hw-usb-11b-2b-3b-3-qualification.md) failures,
including EBUSY, handshake, independent OVMF 2 idle-new NamespaceUnavailable
and five HID gaps. Those investigations and full matrix NOT_RUN. Parent
regression gates still apply. No production or harness changes. Ordinary
debug kernel already restored; SHA-256 verified before and after:
701dfd8900f139e8f260811a722cbbcbfd0fd5d8d8e188ea93e55c36408bc3c0.
