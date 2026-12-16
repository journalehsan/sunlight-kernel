# HW-USB-11B-2B-3B-3A-3 — OVMF 2 idle-new startup

Historical A4 FAIL before disk insertion. One fresh attempt passed.
HW-USB-11C, production writable and physical writable readiness remain BLOCKED.

## Original attempt

In target/hw-usb-11b-2b-3b-3/ovmf2-idle-new/serial.log:102–103,
firmware settled and reserved 00:04.0, the last successful USB gate.
Login appeared at 400. Init requested sunlight-usb-mouse and the ELF
loaded (456–463), but spawn returned NamespaceUnavailable and init
reported failed base service launch (476–477). The intervening PID 8
exit was sunlight-mouse. The sibling .log ends waiting for USB-DIRECT
claim PCI 00:04.0, the first missing gate.

tools/test_hw_usb_11a_1.py:136 requires claim then runtime endpoint
before disk device_add, inventory and sector zero before login automation,
then session and shell readiness before application commands. No disk
insertion, attachment, arming, device_del or replacement occurred.
Both hashes remained unchanged; this proves no resource settlement.

kernel/src/ipc/vfs_registration/ordinary.rs:97 maps multiple errors
including adoption, staging, waiting and publication to the same result.
No stage or underlying error was logged. Capture those with child identity
on recurrence. The guest failure explains the timeout; no synchronization
deficiency or production defect demonstrated. Different outcomes are
consistent with intermittent startup but establish neither race nor rate.

## Fresh evidence

Stem target/hw-usb-11b-2b-3b-3a-3/1; lines below refer to its serial.log.
Same archived write.iso, Q35 i8042 off, 1536 MiB, two vCPUs,
/usr/share/OVMF/x64/OVMF_CODE.4m.fd and fresh OVMF_VARS.4m.fd copy.
command.json matched after path normalization. Fresh copies of original
.before.img and read-only -B.img passed fsck.fat -vn; hashes.json matches
original starting hashes and ISO. Unchanged harness with --preflight
--writable --contender --fat-mode write --cpus 2 --detach idle-new
--replacement 1-B.img (mandatory scenario peer only). No added delays.

| Gate | Status | Evidence |
|---|---|---|
| STARTUP-FAILURE-ROOT-CAUSE | PARTIAL | Guest spawn failed; exact namespace predicate unknown. |
| GUEST-STARTUP | PASS | Session config ready 1119, shell capability lookup 1577. |
| STORAGE-SERVICE-READINESS | PASS | PID 9 claim 478, endpoint 487, source 1 connection 3 at 568, sector zero OK 1210. |
| FILESYSTEM-ATTACHMENT | PASS | Mount 9223372041149743107 and lease 1 rights 4/8 committed 2955–59; HELLO and STRIDE reopened and verified 3786, 6022. |
| NATIVE-DETACH | PASS | Armed held=None 6023, removed 6032, invalidated access rejected 6040, source 2 connection 4 isolated and stale mount rejected 6060–63, storagectl exit 0 at 6106. |
| RESOURCE-SETTLEMENT | PASS | Disconnect and withdrawal with zero handles 6034–39; unclean fence retained without DMA, fresh grants denied 6081. Both snapshots 6176–81: zero descriptions/refs, Vacant parent 1, no lease, pending blocks, transport, mapping users, flush, retained data/DMA or unresolved work. |
| CLEAN-SHUTDOWN | PASS | Guest ACPI S5 write 6183, shutdown.json status 0. Removal itself was unclean. |
| INDEPENDENT-IMAGE-AUDIT | PASS | tools/audit_usb_fat_removal.py exit 0 (.audit): matching FATs, fsck -vn, four exact payloads, 405 reads/56 writes/one sync matched to completions, no post-arm requests. B unchanged and post-check clean (-B.post). |
| REQUIRED-REQUALIFICATION-SCOPE | NOT_RUN | Fresh OVMF 2 stress writer/readback and OVMF 1 clean writer/readback pairs still required. |

A final SHA-256: 5e5d3bff65d6bf611a56c7df630930bb919049263dfe7bc8de2f549e61398de2.
FSInfo free count uninitialized; no repair or remount.
Preserve all [ledger](hw-usb-11b-2b-3b-3-qualification.md) failures,
including earlier interruptions, socket and hosted failures, A1 EBUSY,
A2 handshake, independent A3 SeaBIOS 2 grant failure and five A5 HID
gaps. Their investigations and full matrix NOT_RUN here. Parent regression
requirements still apply to production changes. No code changes.
Ordinary debug kernel already restored; SHA-256 verified before and after:
701dfd8900f139e8f260811a722cbbcbfd0fd5d8d8e188ea93e55c36408bc3c0.
