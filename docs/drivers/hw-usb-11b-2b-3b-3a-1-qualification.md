# HW-USB-11B-2B-3B-3A-1 — Reboot unmount

**Unresolved intermittent failure.** The [original A1](hw-usb-11b-2b-3b-3a-qualification.md)
remains FAIL. HW-USB-11C, production writable and physical writable
readiness remain BLOCKED.

| Gate | Status | Evidence |
|---|---|---|
| REBOOT-EBUSY-REPRODUCTION | PARTIAL | 0/5 reproduced; stopped at five. |
| ROOT-CAUSE | BLOCKED | No refusal with attributed holder or raw provider status. |
| RESOURCE-LIFETIME | PARTIAL | Five settled before S5; no exact refusal snapshot. |
| UNMOUNT-PROTECTION | PARTIAL | Guards intact; correctness of original refusal unknown. |
| CLEAN-UNMOUNT | PASS | Fresh readbacks only: 5/5 first withdrawal, failed subsequent README open, storagectl exit 0, guest S5 and QEMU status 0. |
| INDEPENDENT-IMAGE-AUDIT | PASS | 5/5 unchanged and independently checked after shutdown. |
| REQUIRED-REQUALIFICATION-SCOPE | NOT_RUN | Fresh paired OVMF 2 stress writer and reboot still required for paired acceptance. |

## Replay and preservation

Original archive D = `target/hw-usb-11b-2b-3b-3/`. Preserved
`ovmf2-stress-reboot/` and retired original media. New evidence:
`target/hw-usb-11b-2b-3b-3a-1/`, stems 1 through 5, each with its
own .img, .audit, .log and directory (command, serial, hashes, shutdown).
Used QEMU 11.1.4 q35 i8042 off, 1536 MiB, xHCI 04.0, port 3 read-only
USB storage, fresh VARS per guest. Both OVMF hashes matched the
[parent ledger](hw-usb-11b-2b-3b-3-qualification.md).

Ran `python3 tools/test_hw_usb_11a_1.py D/readback.iso N.img N --fat-mode readback --cpus 2 --ovmf /usr/share/OVMF/x64/OVMF_CODE.4m.fd --ovmf-vars /usr/share/OVMF/x64/OVMF_VARS.4m.fd`
with N the new stem. ISO SHA-256
`18ae13870403b321873665e9cb7f252ff32ad2356d5fece7f646d8cea74ad881`.
Each fresh copy of D/ovmf2-stress.img matched
`491ff525fc80256af5f84e23c9a1f39bec2db8059bfb50f75071f3fb3f9aeb93`.
Checked byte equality, both FAT copies, fsck.fat -vn, mdir exact root
and empty EMPTY directory, and mtype against the four expected payloads
from tools/audit_usb_fat_clean.py. No repair or writable remount.

## Boundary evidence

Original serial.log:1831 onward: source 1, mount 9223372041149743107,
enumeration, seed reads, mutation rejected (30), HELLO and STRIDE
verified, seeds rechecked. Terminal request 169 outcome 0 preceded
DATA verification (3119), then -16 (3122), then PID 42 exit 1 and reap.
No successful revoke or S5. The completed read does not prove CLOSE delivery.

sunlight-utils/src/bin/storagectl.rs:276,411,541 checks file closes
before its single UNMOUNT. No intentional survivor or skipped close
identified. No contemporaneous FD/token inventory, shared table participant
list, pending filesystem operation or queued CLOSE counts establish who
still held references. sunlight-fs/src/vfs/attachment.rs:307 can refuse
open handles or incompatible state; services/vfs_server/src/directory/attachment/native.rs:727
also maps any read-only revoke error to 16 before synchronization.
Neither attachment state nor raw revoke result was captured. Legitimate
protection, incomplete probe cleanup and production defect are all unproved.

Each replay logged lease 1 revoked then the same mount unmounted,
implying successful synchronization and withdrawal through the normal path.
Later pre-S5 records show zero descriptions and refs, Vacant parent 1,
no lease, pending blocks, transport, mapping users, flush, retained data,
unresolved work or retained DMA. These later counters cannot identify
the original holder. On recurrence capture the above owner/queue state,
mount handle count and exact failing stage including raw revoke status
at first refusal, before process exit.

No production or harness change. Hosted regressions and both ownership
guards NOT_RUN; no production change triggered them. Ordinary debug
kernel remained restored throughout; verified before and after SHA-256
`701dfd8900f139e8f260811a722cbbcbfd0fd5d8d8e188ea93e55c36408bc3c0`.
