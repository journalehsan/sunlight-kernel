# HW-USB-11B-2B-3B-3A-2 — OVMF 1 writable contender

One fresh attempt, one successful writer. Original [A2](hw-usb-11b-2b-3b-3a-qualification.md)
remains FAIL. HW-USB-11C, production writable and physical writable readiness remain BLOCKED.

| Gate | Status | Evidence (fresh serial.log lines) |
|---|---|---|
| CONTENDER-HANDSHAKE-ROOT-CAUSE | PARTIAL | Original waiter reached bound polling; no writer execution observed. Missing harness synchronization confirmed; exact cause of missing execution unknown. |
| CONTENDER-READINESS | PASS | Peer (43,92,102) grants 1835–37, launcher exit 0 at 1839, waiter stat 1840, writer PID 44 exec and mounting 2555–57. |
| EXCLUSIVE-OWNERSHIP-BEHAVIOR | PASS | Lease 1 rights 4/8 committed 2613–15, contender 2667, waiter exit 0 at 2696 and writer PASS 3069 prove BUSY, DENIED, DENIED. |
| APPLICATION-VISIBLE-RESULT | PASS | Writer consumed checked result, reopened and verified HELLO.TXT and STRIDE.BIN, exited 0 (5917). |
| RESOURCE-SETTLEMENT | PASS | Grant 7 sealed, revoked, lease released once, clean receipt authenticated and cleared (5897–5904). Shutdown snapshots 5985–90 below. |
| CLEAN-UNMOUNT | PASS | Sync 5896, confirmed withdrawal 5906, mount 9223372041149743107 unmounted 5907, guest ACPI S5 and QEMU exit 0. |
| INDEPENDENT-IMAGE-AUDIT | PASS | Read-only audit matched both FATs, fsck.fat -vn, exact root and four payloads; 520 requests matched CDBs and completions including 58 mutations/flushes attributable to VFS. |
| REQUIRED-REQUALIFICATION-SCOPE | NOT_RUN | Paired acceptance still needs OVMF 1 clean writer plus read-only persistence. Only writer and offline audit in scope here. |

## Original failure and contract

In target/hw-usb-11b-2b-3b-3/ovmf1-clean/serial.log:1835–45 the
launcher returned 0, PID 43 obtained both grants and entered stat request
39. The interval through timeout (3938) contains 922 validated root stat
replies with errno 2 (ENOENT); replies lack individual path/peer tags.
PID 43 exited 1 (3943). No second foreground exec, mount or competing
operation is evidenced. The unchanged image and timeout cannot distinguish
lost input from dispatch failure. No production defect established.

Per [11B-0D](hw-usb-11b-0d-qualification.md), services/sunlightctl/src/usb_storage.rs:201
creates and closes ready after obtaining raw WRITE and FLUSH grants, then
polls bound for 45 s. sunlight-utils/src/bin/storagectl.rs:345 waits up to
30 s for ready before mounting and publishing bound. Only then can the
waiter test exclusive acquisition, WRITE and FLUSH. All three expected
labels are necessary for PASS. It closes result before signaling checked;
the writer reads result at 516. The rejection message alone is unconditional.

tools/test_hw_usb_11a_1.py previously sent consecutive commands without
acknowledgment. The clean writer now requires launcher success (30 s) and
two issues to the same peer followed by that PID's stat (20 s) before typing.
It checks fresh writer exec, mounting and waiter exit separately, retaining
the original PASS and shutdown gates. Signals are inferred from control
flow, not individually traced. A passing replay cannot prove command loss.

## Preservation

Archive target/hw-usb-11b-2b-3b-3a-2/1 with sibling .log, .before.img,
.img and .audit. Fresh copy of the original pristine ovmf1-clean.before.img,
new host record and VARS, same write.iso and QEMU configuration (command.json,
hashes.json). Ran tools/test_hw_usb_11a_1.py with --preflight --writable
--contender --fat-mode write --cpus 1 and audited OVMF pair, then
tools/audit_usb_fat_clean.py on stem 1 with rounds 0. Final SHA-256
6b0495c7df7376aaad4111ec86ec8a2bbb664ed311776c98611a0f16cff1d67b.

Both post-unmount snapshots show zero descriptions/refs, Vacant parent 1,
no lease, pending blocks, transport, mapping users, flush, retained data,
unresolved work or retained DMA. No exact pre-unmount holder census.
[A1](hw-usb-11b-2b-3b-3a-1-qualification.md) remains unresolved: original
EBUSY FAIL and five successful OVMF readbacks preserved. Reboot investigation,
full matrix, detach and HID NOT_RUN. No production changes. Ordinary debug
kernel already restored and verified before and after by SHA-256
701dfd8900f139e8f260811a722cbbcbfd0fd5d8d8e188ea93e55c36408bc3c0.
