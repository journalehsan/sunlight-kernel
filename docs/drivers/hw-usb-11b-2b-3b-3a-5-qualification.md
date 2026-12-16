# HW-USB-11B-2B-3B-3A-5 — HID overlap

Five focused replays PASS. All original [A5 failures](hw-usb-11b-2b-3b-3a-qualification.md)
stand. HW-USB-11C, production writable and physical writable readiness remain
BLOCKED pending final admission review.

## Archived evidence

Under target/hw-usb-11b-2b-3b-3/ use stem plus -hid-socket.
All rows use writable FAT write with --hid, no stress rounds. W and F
are serial.log acceptance through successful DMA-settled result for
WRITE10 request 75 (LBA 2050, 512 bytes) and SYNC10 request 105
(FLUSH, zero bytes). Each independently requires exactly 11212.

| Firmware / vCPU (stem) | W lines : slots | F lines : slots | HISTORICAL-EVIDENCE-ASSESSMENT | TRACE-AUDIT |
|---|---|---|---|---|
| SeaBIOS 1 sea1 | 3139–3174 : 11212 | 3354–3386 : 1212 | PARTIAL | FAIL F |
| SeaBIOS 2 sea2 | 3400–3427 : 12 | 3654–3689 : 11212 | PARTIAL | FAIL W |
| SeaBIOS 4 sea4 | 3386–3418 : 1212 | 3645–3680 : 11212 | PARTIAL | FAIL W |
| OVMF 1 ovmf1 | 3120–3142 : none | 3369–3404 : 11212 | PARTIAL | FAIL W |
| OVMF 4 ovmf4 | 3378–3406 : 212 | 3633–3668 : 11212 | PARTIAL | FAIL W |

Each window has five ordered RX/publication pairs matching events.jsonl
between hid-hold and hid-complete-before-reply, followed by the matching
backend success reply. Mouse ack=true records a successful TTY IPC call.
Keyboard attached=true follows USB_SNAPSHOT_ACK but cannot identify the
accepted Shift transitions. Historical downstream evidence is PARTIAL.
Neither the backend hold nor these pairs replace missing bulk matches.
OVMF 4 line 2863 precedes acceptance. No archive qualifies both windows.

The match in usb_mouse/storage.rs checks saved completion parameter and
control after correlation. Its trace uses input_diag (96 records/source
per guest second, ipc/src/input_diag.rs:143); RX and publication use
separate logging. Suppression is plausible, not attributed to individual
events. No production input defect established.

## Fresh evidence

target/hw-usb-11b-2b-3b-3a-5/ contains build, probe.patch, focused, one,
check and the five stems below. Diagnostic write.iso SHA-256
12ec2c418844175fca0cb1140ae3efe37d64d94a7536bb1e250169973cdfba49.
Temporary logging routed the same conditional marker through storage_log
with event parameter and bulk TD pointer, and logged merged USB Shift
edges at sunlight-kbd before ACK. No scheduling or acceptance change.

One fresh hash-matched copy per row, fsck.fat -vn before boot.
Unchanged tools/test_hw_usb_11a_1.py waited for readiness and NBD holds
before injecting X +23, left down, Shift down, left up, Shift up.
Each edge met the harness's two-second publication wait. In all ten
windows check matched each RX slot and event parameter to its bulk
marker before publication, including Shift down/up at the receiver.
Both exact 11212 sequences completed before release; backend success
and guest successful completion checked separately. Times below are
maximum guest RX-to-publication deltas in ms, subject to tick resolution.
Zero can mean same tick. TTY presentation and physical end-to-end
latency NOT_RUN; IPC replies do not measure either.

| Stem | Shell ready | W lines | F lines | Max W/F ms |
|---|---:|---|---|---|
| sea1 | 1552 | 3095–3135 | 3362–3404 | 10/10 |
| sea2 | 1560 | 3294–3336 | 3563–3605 | 10/10 |
| sea4 | 1574 | 3308–3350 | 3577–3619 | 10/20 |
| ovmf1 | 1555 | 3112–3149 | 3376–3418 | 20/10 |
| ovmf4 | 1579 | 3399–3441 | 3668–3710 | 10/10 |

| Replay gate | sea1 | sea2 | sea4 | ovmf1 | ovmf4 |
|---|---|---|---|---|---|
| HID-RECEPTION | PASS | PASS | PASS | PASS | PASS |
| HID-PUBLICATION | PASS | PASS | PASS | PASS | PASS |
| DOWNSTREAM-ACKNOWLEDGEMENT | PASS | PASS | PASS | PASS | PASS |
| STORAGE-OPERATION-OVERLAP | PASS | PASS | PASS | PASS | PASS |
| NATIVE-INPUT-RESPONSIVENESS | PASS | PASS | PASS | PASS | PASS |
| TRACE-AUDIT | PASS | PASS | PASS | PASS | PASS |
| REQUIRED-REQUALIFICATION-SCOPE | PASS | PASS | PASS | PASS | PASS |

Scope PASS means both holds, S5/status 0 and full unchanged
tools/audit_usb_fat_clean.py 0 including image and request checks for
that HID profile only. sea1 and sea2 initial .audit FAIL (missing local
.before.img pathname); supplied copies of the original baselines verified
against preboot hashes and reran only read-only audits (.reaudit PASS).
Other three .audit PASS. No native retries.

Fresh OVMF 2 stress and OVMF 1 clean writer/readback pairs remain required,
NOT_RUN. Full matrix, EBUSY, contender handshake and detach investigations
NOT_RUN. Preserve the [parent ledger](hw-usb-11b-2b-3b-3-qualification.md)
and [prior disposition](hw-usb-11b-2b-3b-3a-4-qualification.md).

Ordinary restoration PASS: removed both probes, ran cargo build --offline
-p sunlight-kernel (ordinary.log), verified both A5 strings present in
write.elf and absent from the ordinary debug kernel. Rebuilt SHA-256
34948f485583c334037a3406486933ff75746a6186e621501142548fe689b5ed
differs from the starting 701dfd89…; no byte reproducibility claim.
