# HW-USB-10C-1 — Native WRITE and FLUSH qualification

**PARTIAL.** The six-cell boot, mutation, S5 and fresh-guest persistence
matrix passes for the 10C candidate. Separate successful held WRITE and
FLUSH runs prove mouse routing during each command. Keyboard routing
detail and reconnect of both writable grants remain open.

## Candidate and reproduction

The tested ISO is the preserved 10C dirty-tree build at repository base
`f22b2417bf6516a6622d9930434714f4835f40f4`. See the
[10C build recipe](hw-usb-10c-qualification.md#reproduction) and
`target/hw-usb-10c/{build-final,iso}.log`. ISO SHA-256:
`dffc8bbdf15cd7b0e9374ba030623192aaadc461d86940b5bb00e9f1a52ca5a3`.
QEMU 11.1.4, Q35 TCG, SeaBIOS Arch Linux 1.17.0-2-2; OVMF
`/usr/share/edk2/x64/OVMF.4m.fd` SHA-256
`8985ccc0468b62b941acc9162a9088f28b9d5679fffb6c4f31e828d6442b0476`.
Full QEMU arguments are in each cell's `command.json`. Matrix storage uses
a read-only raw base and a qcow2 overlay over a local file with
`cache.direct=off,cache.no-flush=off`. The overlap runs use a separate fresh
local raw copy served by a one-shot Unix socket NBD backend; they are not
persistence tests.

```sh
D=target/hw-usb-10c-1
ISO=target/hw-usb-10c/flush.iso
python3 tools/test_hw_usb_06.py "$ISO" "$D/sea4" --flush-matrix --future --authority --runtime --takeover --cpus 4
for mode in write-overlap flush-overlap write-uncertain flush-uncertain; do
    python3 tools/test_hw_usb_06.py "$ISO" "$D/$mode" --"$mode" --future --authority --runtime --takeover --cpus 1
done
python3 -m py_compile tools/test_hw_usb_06.py tools/usb_read_gate.py
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
```

## Native matrix

The matrix uses the single xHCI topology with USB mouse and keyboard.
The runner checks firmware quiescence, legacy reservation and the
exclusive Ring 3 claim before attaching any writable fixture. Independent
SM-issued READ, WRITE and FLUSH rights are checked through native
clients. Each pair of guests checks native readback, surrounding blocks,
S5 and exit 0; the closed overlay is resolved and compared byte for byte.

| Firmware | 1 vCPU | 2 vCPUs | 4 vCPUs |
|---|---|---|---|
| SeaBIOS | PASS: 10C matrix-sea | PASS: 10C matrix-sea | PASS: 10C-1 sea4 |
| OVMF | PASS: 10C matrix-ovmf-retry | PASS: 10C matrix-ovmf | PASS: 10C matrix-ovmf |

Evidence is under the named directories in `target/hw-usb-10c*`.
For each passing cell see `serial.log`, `commands.trace`,
`fixture-hashes.json`, `write-verification.json`, `s5.json` and the sibling
`*cpu-reboot` directory. The original SeaBIOS 4-vCPU run stopped before
the controller claim marker and produced no qualifying SCSI trace. The
second attempt passed. The first OVMF 1-vCPU attempt logged Built-in shell
ready, then shell capability lookup failed, then registration as `sshl`.
Its failure is at name lookup before shell registration, before command
injection; the secondary trace/content error does not diagnose storage.
The preserved retry registered before lookup and passed using the same
authenticated path. Neither TTY nor scheduler code changed.
The first 10C-1 held WRITE regression reproduced the same lookup-before-
registration failure on SeaBIOS 1 vCPU, with no mutation CDB. Its
`guest-failure.txt` preserves the primary failure. A separate
`write-uncertain-retry` passed. The harness now waits for shell registration
and sends a nonprinting modifier to trigger the existing TTY lookup retry
if the capability success marker has not appeared.

SeaBIOS 4-vCPU request IDs 6, 8 and 10 correspond to provider grants
5, 7 and 9 on controller 1 / connection 3. The monotonic request IDs
identify provider acceptance; the QEMU CDB trace independently witnesses
device submission, in order:

```text
tag 0xb  2a 00 00 00 00 02 00 00 01 00
tag 0xc  2a 00 00 00 00 03 00 00 02 00
tag 0xd  35 00 00 00 00 00 00 00 00 00
```

The provider decoded successful completion and settled DMA for each;
client outcome 0 is separately logged. These invocations use independent
clients and wait for each completion. Native evidence for concurrent
acceptance, writes after a covering barrier, and a barrier following a
failed write remains open. The provider's queue and rights contract is
described in the [10C baseline](hw-usb-10c-qualification.md).

Closed resolved SHA-256:
`e236106b7ed5fbe77ce8e5fa559aa17b6c74110b946072fcd840bb797d4c083a`.
Only bytes 1024–2559 differ: 512 bytes of A5 followed by 1024 bytes of
5A. Base SHA-256:
`feb47c8a8a2c0fb94812b82a1993ed70767c03a51342cb7e077db407820ecffa`.
Untouched exclusion fixture hashes match the 10C report; B has no new
overlay sectors and C is backed by a read-only node. New guest reads cover
LBA 1–5 and return FNV-1a `af1cca90f8c26d25`. This establishes orderly
shutdown and reboot persistence in this block configuration.

## Successful held commands

The NBD journal holds a real backend request until the input observations.
For WRITE it validates the exact 512 OUT bytes at offset 1024 and only
then applies them to the copied fixture after release. For FLUSH it holds
the real backend FLUSH, while the xHCI service records HID handling during
bulk traffic; there is no FLUSH data phase. Each run has exactly one guest
mutation CDB and reports outcome 0 after the release, independently of
backend teardown flushes. These guests are stopped by the harness after
the observation; S5 evidence comes from the separate matrix.

| Held command | Host hold to success reply | Guest mouse acknowledgments (ms) | Keyboard publications (ms) |
|---|---:|---|---|
| WRITE | 74.76 ms | 42570, 42580, 42620 | 42600, 42640 |
| FLUSH | 52.57 ms | 34830, 34840, 34860 | 34850, 34870 |

Mouse events are movement +23, left down, left up, each with
`ack=true`. WRITE mouse USB RX to acknowledgment deltas are 0, 0 and
10 ms on the native 100 Hz (10 ms resolution) clock; a zero-tick
delta has no sub-tick precision. The three FLUSH mouse deltas were all
zero ticks. See `write-gate.jsonl` and serial logs
for the complete sequence. Keyboard records show genuine completions
and publication after Shift injection; the publication lacks the modifier
bits and downstream acknowledgment needed to prove ordered, duplicate-free
modifier delivery. No separate authenticated IPC transaction was proved
within the hold window. These limitations keep both HID gates PARTIAL.

## Admission and remaining work

The provider binds grants to authenticated peers, controller, attachment,
and connection generation. The prior detach probe establishes offline
rejection for WRITE; it does not carry both grants through reconnect in a
single live client. The existing probes and hosted regression evidence
remain applicable to cross-process isolation, revocation, issuer loss,
restart and Busy, with no claim of a new writable six-cell replay.

Read-only integration has a viable transport: trusted discovery must
bind the device and current generation, and authenticated native reads
already prove integrity. Before admission, demonstrate the existing SM
policy issues the intended read lease to the attested VFS service without
relying on an interactive client, that the lease remains bound to the
discovered medium across publication, and that removal invalidates the
mount and in-flight reads without transferring authority to a replacement.
VFS must remain the Ring 3 namespace and mount owner. Writable-only
qualification gaps do not apply to this read-only contract.

Writable admission additionally needs a native reconnect rejection for
both rights without a mutation CDB, and a demonstrated error path from
the provider's immutable INDETERMINATE to FAT: stop new mutations and
flushes, invalidate the lease on removal or fencing, and do not replay.
A whole-device FLUSH grant requires exclusive coordination with all
write leases. S5 results do not establish physical power-loss durability.
The hosted short OUT and malformed CSW checks remain useful; the current
NBD gate controls backend completion, not actual bulk-OUT length or CSW
fields. The existing genuine short-IN probe does not inject malformed
OUT or status. No safe native injection was established and the earlier
emulator-crashing overrun was not repeated. The limitation does not rule
out a future isolated FAT happy-path experiment after the lease and
failure propagation gates close, but it leaves native fault qualification
open.

## Independent gates

| Gate | Status | Boundary |
|---|---|---|
| OVMF-CHECKPOINT | PASS | Preserved initial failure and authenticated retry; lookup preceded registration on first attempt. |
| NATIVE-FIRMWARE-CPU-MATRIX | PASS | Six mutation, S5 and reboot pairs; separate HID and stale grants below. |
| NATIVE-WRITE | PASS | Single- and multi-block BOT completion. |
| NATIVE-FLUSH | PASS | Native SYNCHRONIZE CACHE (10) completion. |
| WRITE-FLUSH-ORDERING | PARTIAL | Earlier independent clients and hardware ordering witnessed; later-write and failure/barrier cases open. |
| FLUSH-SCOPE-ENFORCEMENT | PASS | Preserved 10C explicit whole-device scope and ranged rejection. |
| PERSISTENCE-AFTER-S5 | PASS | Full closed image compared. |
| PERSISTENCE-AFTER-REBOOT | PASS | Independent renewed native read. |
| EXACT-MODIFIED-REGION | PASS | Full expected image and exclusion fixture compare. |
| HID-DURING-WRITE | PARTIAL | Mouse routing and keyboard activity before successful completion. |
| HID-DURING-FLUSH | PARTIAL | Mouse routing and keyboard activity before successful completion. |
| STALE-WRITE-GRANT-MATRIX | NOT_RUN | Offline probe does not prove reconnect. |
| STALE-FLUSH-GRANT-MATRIX | NOT_RUN | Live client must retain prior FLUSH grant across reconnect. |
| NATIVE-INDETERMINATE-WRITE | PASS | Baseline and 10C-1 retry returned 17 after one held WRITE. |
| NATIVE-INDETERMINATE-FLUSH | PASS | Baseline and 10C-1 regression returned 17 after one held FLUSH. |
| NO-AUTOMATIC-REPLAY | PASS | Exactly one guest command in each uncertainty case. |
| NATIVE-MALFORMED-WRITE | PARTIAL | Hosted coverage; native injection open. |
| DMA-LIFETIME | PARTIAL | Settled successes and retained fenced DMA; physical settlement NOT_RUN. |
| ORDINARY-GUEST-SHUTDOWN | PASS | Native S5 and exit 0 in both guests per matrix cell. |
| ORDINARY-BUILD-WRITE-DISABLED | PARTIAL | Preserved 10B native gate; current 10C ordinary replay NOT_RUN. |
| VFS-OWNERSHIP-GUARDS | PASS | Both fresh checks report zero. |
| HW-USB-11-READ-ONLY-VFS-READINESS | BLOCKED | Service lease admission and removal contract need evidence. |
| HW-USB-11-WRITABLE-VFS-READINESS | BLOCKED | Reconnect and filesystem error propagation gates open. |
| PRODUCTION-WRITE-READINESS | BLOCKED | Disposable emulator profile only. |
| PHYSICAL-WRITE-READINESS | BLOCKED | No physical mutations performed. |

The prior 311 hosted tests, native live-ring identity, tagged short-IN,
cancellation/removal, retained outcomes, incumbent storage, protected FAT,
TTY and QMP powerdown evidence remain in the baseline reports. They were
not promoted to fresh regression results here.
