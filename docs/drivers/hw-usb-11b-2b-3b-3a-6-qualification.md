# HW-USB-11B-2B-3B-3A-6 — Paired qualification and admission

**PASS for limited HW-USB-11C admission.** Both missing pairs passed on
their first fresh attempt. The [matrix](hw-usb-11b-2b-3b-3-qualification.md)
and [triage](hw-usb-11b-2b-3b-3a-qualification.md) retain their original
results. This review measures coverage across attempts, not an uninterrupted
green matrix or an estimate of failure frequency.

D = target/hw-usb-11b-2b-3b-3; A = D with suffix a-6. A contains
each stem's pristine .before.img, .pre, final .img, .log and -reboot.log
with invocation, guest directories with command.json, serial.log,
hashes.json and shutdown.json, and independent .audit and .post results.
No retry, repair, reuse of retired output or writable remount.

## OVMF-PAIRED-REQUALIFICATION-1 — PASS

ovmf2-stress: two vCPUs, --matrix stress, audit rounds 8. Contender
PASS at writer serial line 3122; all eight rounds (64 operations)
through verify/delete at 14652. Sync, seal, revoke, release, authenticated
receipt, clear and withdrawal at 15330–41; exit 0 at 15351.
1,985 requests including 287 mutations/flushes. Readback verified HELLO
and STRIDE at 2331/2550, rechecked seeds, revoked and unmounted at
2983–85, exit 0 at 2995. Post-write and post-reboot SHA-256:
2885d7481cc013a7e4aee1da62ba715812228ac2551fbcf6300b6b04d45e3c8f.

## OVMF-PAIRED-REQUALIFICATION-2 — PASS

ovmf1-clean: one vCPU, no matrix argument, audit rounds 0. The
[3A-2](hw-usb-11b-2b-3b-3a-2-qualification.md) launcher return,
same-peer grants and waiter stat gates preceded writer execution.
Lease 1 and rights 4/8 at 2477–86; checked contender PASS at 2946;
receipt and withdrawal through 5880, writer exit 0 at 5890.
520 requests including 58 mutations/flushes. Readback exit 0 at 2987.
Post-write and post-reboot SHA-256:
3dd7b44c2ddb0e334c866bab94ce20239f914a59fd15d9a5d12f685ec7b35d99.

Both used QEMU 11.1.4 q35, i8042 off, 1536 MiB, xHCI 04.0 port 3,
matrix-matched OVMF CODE and fresh VARS, independent hash-checked copies
of D's corresponding pristine images and fsck.fat -vn before boot.
tools/test_hw_usb_11a_1.py used --preflight --writable --contender
--fat-mode write then a separate --fat-mode readback guest on the same
medium. Claim, endpoint, inventory, sector zero and shell gates passed.
Both writers required BUSY/DENIED/DENIED under exclusive ownership.
Both readbacks rejected mutation (30). All four verified the seeds,
HELLO (41) and STRIDE (3073), passed first unmount and the subsequent
failed README open, released lease 1 once and reached guest ACPI S5
with QEMU status 0. Pre-S5: zero descriptions/refs, Vacant parent 1,
no commit, lease, pending blocks/transport/flush, mappings, retained
data/DMA or unresolved work. These are settlement snapshots, not a
per-token census. tools/audit_usb_fat_clean.py passed after each boot:
both FATs, read-only fsck, exact directory and payload checks, writer
CDB/completion accounting and digest. The second audit checked the
unchanged disk against the writer record, not a second write trace.

## BUILD-PROVENANCE — PASS (candidate and replay identity)

Dirty HEAD 4645bf4c8fcd4b4445be034b71e317370b944b89, 0.3.10431-alpha.3.
Correction: the matrix source.sha digest matches exactly the first
267,506 lines, ending inside docs/audit, not the complete manifest.
The 554,680-line file hashes to
2a646e358f486f1cea32dbdfafdafcc1a960be28557ab8aa5e05ee2c1d6a5ecd.
All listed non-doc files matched except tools/test_hw_usb_11a_1.py
(3A-2 clean handshake; stress excluded). The old digest alone cannot
authenticate production source. D/payloads.tsv and all-fixtures.tsv
matched the published digests; rehashed all eight kernel/ISO pairs
and embedded ELF slices against payloads.tsv. Both new pairs reused
those exact write/readback ISOs, SHA-256 respectively:

- 2a6cb74e3a0cce35f02dabac85f7032741ba3b3848675e98b47f2e16105793dc
- 18ae13870403b321873665e9cb7f252ff32ad2356d5fece7f646d8cea74ad881

D/build enables direct QEMU USB, firmware/runtime, VFS read and input
diagnostics; read adds provisioning, readback omits it. Write adds
provisioning, preflight, write test, contender and writable FAT; fault
adds fault probes. D/probe-build isolates delay and lifecycle probes.
[3A-5](hw-usb-11b-2b-3b-3a-5-qualification.md) used separate bulk and
receiver logging (probe.patch; diagnostic ISO digest rechecked). Timing
may differ. Ordinary PS/2 uses no overrides; protected virtio used read.
Ordinary restoration PASS: cargo build --offline -p sunlight-kernel
(A/ordinary.log), no A5 or [3B] markers, debug kernel SHA-256
cb4f301f4af15d2e28816245da1429e96f0f3a5983213297db82158e575c9de7.
Different from earlier ordinary builds; no byte reproducibility claim.

## CONSOLIDATED-NATIVE-EVIDENCE — PASS (scoped)

- D/matrix.log and socket.log: SeaBIOS and OVMF 1/2/4 read and
  one-round pairs 6/6 each; media-error and indeterminate containment
  6/6 each. Clean and stress each 5 original pairs plus one above.
  Initial socket permission failures remain pre-guest failures.
- D/pairs: ten SeaBIOS 2 stress and ten OVMF 2 clean pairs; rechecked
  both shutdown statuses and writer-to-reboot hashes for all twenty.
- D/{sea,ovmf}-2-b2-race: delayed WRITE returned 41 once and SYNC
  succeeded once after close/reuse. settle and settleB: live busy,
  survivor access, single release at close or final exit for observed
  tokens, zero refs and first subsequent withdrawal on both firmwares.
- [3A-1](hw-usb-11b-2b-3b-3a-1-qualification.md): 5/5 disposable
  readbacks settled unchanged. 3A-2 independently passed writer only.
  Original 28/30 detach plus [3A-3](hw-usb-11b-2b-3b-3a-3-qualification.md)
  OVMF 2 idle replacement and [3A-4](hw-usb-11b-2b-3b-3a-4-qualification.md)
  SeaBIOS 2 idle: stale access rejected, unclean fencing, settlement,
  removal audits and S5; distinct replacement isolated where applicable.
- 3A-5 SeaBIOS 1/2/4 and OVMF 1/4: 10/10 held WRITE/FLUSH windows
  with exact 11212, matched RX/bulk/publication, Shift receiver edges,
  replies and audits. OVMF 2 original control passed separately.
  Two missing baseline pathname audit failures retained with read-only
  reaudits. Physical latency NOT_RUN.
- Ordinary PS/2 and protected disk controls PASS. D/test1–2 ownership
  guards zero remaining/new. Registration 155, FAT 26, FS 144, SM 6,
  USB 82 and focused candidate ordering 1 PASS. Hosted overall PARTIAL.

## HISTORICAL-FAILURE-ASSESSMENT — PARTIAL

All original outcomes remain FAIL. Successful replays explain none.

| Failure | Evidence and unresolved boundary |
|---|---|
| OVMF 2 reboot EBUSY | Real -16 after verification; holder, pending close, attachment state and raw revoke error unknown. No proof of leakage or justified refusal. |
| OVMF 1 contender | Waiter timed out without observed writer. Missing harness synchronization confirmed; command loss versus dispatch unknown. |
| NamespaceUnavailable | USB spawn failed before claim or insertion; failing registration stage unknown. |
| FLUSH grant | Issuance followed by setup denial before mount; IPC result, reply shape and retirement unknown. Not proof of policy rejection. |
| Five HID audits | SeaBIOS 1 FLUSH and remaining four WRITE sequences short. Trace suppression plausible, neither confirmed nor proof of dropped input. |
| boot_root_seed_precedes_registration_and_writable_service_publication | D/test3 default VFS 105 passed, one file_request None unwrap at file_channel.rs:111. Predates this candidate; no demonstrated link to these native operations. Cause and general hosted clearance remain open. |

Earlier sea2-stress and ovmf2-clean interrupted allocations remain
unattributed; the separately reproduced accepted-operation deadline
defect does not explain them. Preserve retired images and all prior logs.

## RESIDUAL-RISK — PARTIAL

Intermittent startup, reply and withdrawal failures remain possible.
On recurrence capture the first refusal with holders, queued releases
and raw revoke status, or the precise spawn/grant stage and reply before
reap. Retire uncertain media. Investigate the hosted missing reply
separately. No claim of general reliability or ordinary writable support.

## OUTSTANDING-QUALIFICATION-GAPS — PASS for limited scope

No missing native cell under the matrix and 3A focused replay criteria.
Historical attribution and a green default hosted suite remain open;
the matrix lists the latter separately from its native admission blockers.
Full matrix rerun NOT_RUN; no production correction triggered it.

## HW-USB-11C-ADMISSION — PASS

Admit only the next controlled QEMU qualification stage. The four matrix
blockers now have direct evidence: paired first withdrawal, paired
exclusive contender, both actual removals and strict HID overlap.
No relaxed assertion or inferred historical settlement. Implementation NOT_RUN.

## PHYSICAL-WRITABLE-READINESS — BLOCKED

Physical media and hardware qualification NOT_RUN.

## PRODUCTION-WRITABLE-READINESS — BLOCKED

Independent production writable qualification NOT_RUN.
