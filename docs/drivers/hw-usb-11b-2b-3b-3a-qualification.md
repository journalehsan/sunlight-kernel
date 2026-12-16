# HW-USB-11B-2B-3B-3A — Final matrix failure triage

**HW-USB-11C admission, production writable readiness and physical writable
readiness remain BLOCKED.** All nine failures stand. No production defect
or harness defect is established by these records.

Archive: `target/hw-usb-11b-2b-3b-3/`. Stems below identify the sibling
`.log`, `.audit` where present, and directory containing `serial.log`
(line numbers below). Preserve the [original ledger](hw-usb-11b-2b-3b-3-qualification.md),
including earlier socket failures, successes, historical interruptions and
hosted failure. No replay, repair, remount or source change. The ordinary
debug kernel was already restored: verified SHA-256 against ordinary-final's
recorded build in the ledger:
`701dfd8900f139e8f260811a722cbbcbfd0fd5d8d8e188ea93e55c36408bc3c0`.

## A1 — OVMF 2 vCPU, ovmf2-stress-reboot: unresolved

Expected first UNMOUNT success, failed subsequent README lookup and S5.
Mount 9223372041149743107 (1831) verified HELLO and STRIDE (2393, 2661)
and both seeds (2742, 3119); actual -16 at 3122, PID 42 exited 1 and
was reaped only afterwards. No successful withdrawal or S5. The passing
ovmf2-stress.audit and unchanged digest establish image evidence only.

In sunlight-utils/src/bin/storagectl.rs:276,411,541 the successful
verification path checks closes before UNMOUNT. No intentional survivor
or skipped file close is apparent. A successful close alone cannot
account for other owners, directory references or pending backend release.
sunlight-fs/src/vfs/attachment.rs:307 can refuse nonzero open_handles or
an incompatible attachment state. Separately, services/vfs_server/src/directory/attachment/native.rs:727
returns 16 on **any** read-only USB revoke error after returning the
withdrawal for retry. No successful revoke marker or failing stage identifies
which occurred. Neither legitimate protection, incomplete probe cleanup nor
a leaked reference is proved. Separate settlement probes cannot decide it.

Next: capture the first refusal with mount state, handle/token owners,
pending releases and raw revoke result. Attribute live holders before
changing cleanup; require balanced releases and first withdrawal success.
Minimum: OVMF 2 readback on a disposable copy of verified stress output,
unchanged digest and S5; retain the original retired. Require a fresh
stress/readback pair for paired acceptance.

## A2 — OVMF 1 vCPU, ovmf1-clean: evidence gap

Missing USB-CONTENDER result=PASS. Launcher exit 0 (1834–35) precedes
two authority issues for PID 43 (1837,1843). The detached waiter reached
the 45 s stat timeout (3938), implying ready creation/close succeeded.
No second storagectl execution, mounting marker or bound observation is
recorded. stat retries every error; absence and lookup failure are
indistinguishable. No reboot; unchanged image (all-fixtures.tsv:13–14).

tools/test_hw_usb_11a_1.py:158,233 types successive commands without
confirming shell readiness between them. storagectl.rs:345 waits up to
30 s for ready, mounts, creates bound and later reads checked/result.
services/sunlightctl/src/usb_storage.rs:179,201 requires bound before
exclusive BUSY, WRITE DENIED and FLUSH DENIED. None of these outcomes
was observed. This is a coordination timeout; command loss, application
failure and ownership violation cannot be inferred from launcher success.

Next: acknowledge launcher return and writer exec, log each signal and
lookup errno, require all three replies under the committed lease.
Minimum: fresh OVMF 1 clean pair with audit and read-only persistence.

## A3 and A4 — Independent detach prerequisites

tools/test_hw_usb_11a_1.py:333 requires armed before device_del, then
inventory withdrawal and rejection of the invalidated attachment. Neither
attempt issued that removal. Matching A hashes (all-fixtures.tsv:76–77,
186–187) do not prove grant, lease or DMA settlement. Neither qualifies
shutdown or removal auditing. No demonstrated common cause.

* **SeaBIOS 2 vCPU, sea2-idle — unresolved.** Claim and retained DMA
  (479–480), source 1 (549), authority issues (1975,1981), then Denied
  (1988) and detached PID 43 exit 1 (1991–95). The launcher returned 0.
  Quarantine waiter setup checks WRITE then FLUSH before ready
  (usb_storage.rs:227); authority issuance does not prove grant delivery.
  PID 44 failed -5 before mounting and was reaped (2168–84), consistent
  with ready timeout. Missing remove armed. Process reap does not prove
  provider cleanup. Trace each grant decision, ready and retirement.
  Requalify only fresh SeaBIOS 2 idle through withdrawal, stale access
  rejection, resource settlement, S5 and removal audit.
* **OVMF 2 vCPU, ovmf2-idle-new — unresolved.** Expected USB-DIRECT
  claim PCI 00:04.0. Firmware settled and reserved it (102–103), but
  USB service loading (456–463) ended in Spawn Failed: NamespaceUnavailable
  and base service failure (476–477). The interleaved PID 8 exit belongs
  to sunlight-mouse. No USB claim, attachment or replacement; no evidence
  of a live USB DMA allocation to retire. The spawn failure explains
  the missing claim; its exact namespace predicate is unknown. Trace
  spawn registration in kernel/src/ipc/vfs_registration/ordinary.rs.
  Requalify only fresh OVMF 2 idle-new through the same idle checks plus
  distinct source 2, old attachment isolation and both image checks.

## A5 — HID overlap evidence

Each row is an **evidence gap**, failed at tools/audit_usb_fat_clean.py:99.
Re-extracted both windows independently from each stem's serial.log,
accepted request to matching operation result, using events.jsonl request
IDs. Each requires exactly 11212. The first short sequence explains
each assertion; the reason individual markers are missing is unproved.

| Firmware / vCPU | Stem | WRITE10 75 | SYNC10 105 | Failed window |
|---|---|---|---|---|
| SeaBIOS 1 | sea1-hid-socket | 11212 | 1212 | SYNC |
| SeaBIOS 2 | sea2-hid-socket | 12 | 11212 | WRITE |
| SeaBIOS 4 | sea4-hid-socket | 1212 | 11212 | WRITE |
| OVMF 1 | ovmf1-hid-socket | none | 11212 | WRITE |
| OVMF 4 | ovmf4-hid-socket | 212 | 11212 | WRITE |

All ten windows contain all five recorded RX/publication pairs; each
completion note precedes its host success reply. OVMF 4 line 2863 is
outside request 75 (3378–3406) and cannot fill a gap. OVMF 2 control
has both exact sequences. The trace in services/sunlight-usb-mouse/src/usb_mouse/storage.rs:576
requires a matching saved completion inside bulk handling. RX/publication
alone does not establish that path. tools/test_hw_usb_11a_1.py:358
matches mouse acknowledgments but keyboard attached=true does not encode
Shift direction or consumer receipt. Neither lost input nor full delivery
is established. The assertion stops before subsequent audit checks.

For each row independently, correlate edge, TRB, slot, request, bulk
dispatch and publication; check keyboard state at the receiver. Requalify
only that firmware/vCPU HID profile on fresh media with both held operations,
exact sequences, edge checks, successful replies, shutdown and complete
image audit. Do not count unrelated markers or relax ordering.

These are independent diagnostic milestones. A later production change
still requires the parent ledger's full provenance and regression gates.
