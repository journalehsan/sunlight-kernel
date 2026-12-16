# HW-USB-11C-4G-3 — Hosted closure and read compatibility

2026-12-16 · **Hosted PASS · Compatibility PARTIAL · M3 BLOCKED · M4 NO-GO**

Dirty HEAD 4645bf4c8fcd4b4445be034b71e317370b944b89. I found the
[4G-1 record](hw-usb-11c-4g-1-qualification.md) and archive but no
separate 4G-2 report or failure log. The negative evidence is a fresh
reproduction against the frozen model. Independent clearance remains open.

## A — Fencing evidence

The old [model](../../tools/tests/usb_11c_4g1.py) defaulted close to
proof. After close(False) on a granted entry, status with no clock
returned (True, True). The expiry sweep could reclaim 64 unproven rows.
The [regressions](../../tools/tests/test_usb_11c_4g3.py) exited 1 with
14 failures across five tests on the original. All five now pass.

* Closed blocks admission immediately. Missing or regressing time, exact
  expiry, late time and deadline overflow can close locally. Neither a
  status poll, commit failure nor a table sweep supplies proof.
* Fenced requires closure, explicit authoritative evidence and exit of
  earlier admission sections. The model assumes a trusted matching
  cancel/revoke or an explicit proof input. Proof persists across clock
  loss. A local mismatch alone also withholds proof.
* Drained requires fencing. Spent rows additionally require the original
  outcome, every request released or reaped, zero holders and complete
  inventory. Unknown remains charged.

Ordering now checks unproven status after section exit before supplying
separate evidence where needed. At saturation expiry alone refuses the
next reservation. Proving one idle closure frees one slot. All 87 original
checkpoints passed in order, byte-identical to the saved output, SHA-256
`2a9de1c9914fba6f2bfab9a11e0ba480ecba449c42df9b5eba4ffbeed8d08a0e`.
Sequential model results supply no live authority or concurrency proof.

## B — Application compatibility

**0 of 4 native runs.** Applied the [control and tracing stop rule](hw-usb-11c-4g-integration-plan.md).
The saved base/current pair consists of host sunlight-fs tests. Neither
firmware has matched pre-enforcement and candidate guests with client
tracing through the full run3.py workload. Serial and SCSI records lack
availability, READ/STATUS returns, 32-byte CHUNK offsets through 480
and per-request CANCEL/RELEASE at the client.

| Historical serial.log | Last provider terminal 0 | /mnt/short.txt failure | Later open failure |
|---|---|---|---|
| SeaBIOS sea3 | request 202, LBA 1107, line 7499 | read 7509 | 7814 |
| OVMF ovmf3 | request 195, LBA 1078, line 7408 | open 7432 | 7773 |

The first visible failure differs by firmware. Neither terminal success
nor later lease release establishes client delivery. Both failures stand.
No causal enforcement difference demonstrated. Bytes, cursor, errno
ordering, namespace, close and release parity remain open through the tails.

Reran both saved paired_read_after_refusal executables, one pass each.
Both read the original eight bytes after refused mkdir on clean reopen.
Injected reopen or read faults left subsequent open failing in both.
No production latch defect established. Preserve the latch and the entire
[3B inventory](hw-usb-11c-4f-3b-qualification.md), including incomplete
and failed boots, interrupted attempts, missing releases, incomplete
libc and ignored coverage. Shorter clean samples do not clear failures.

## C — Reproduction and integrity

Local archive `target/4g3-review.tar.gz` includes the old archive, both
models, negative log, tests, outputs, source subset, hosted fixtures and
executables, run3 inputs, probed ISO, serial and SCSI records and disks.
Extract in an empty directory on x86_64 Linux and run from its root
with Bash, Python 3.14.10 and GNU tools.

```sh
sha256sum --quiet -c target/4g3/SHA256SUMS
bash target/4g3/replay.sh
```

The first FAILED summary is required from original.py. See failed.log
for details. The script checks corrected tests, checkpoint identity,
host controls and both guards without launching guests. pack.sh rebuilds
the archive with sorted paths and normalized timestamps and ownership.
The interpreter is external. legacy.freeze redirects only the original
model path in the preserved 4G-1 freeze. Its host interpreter hash and
other entries verified locally. Both 55-file lists verified relative
to target/4f3d/base and current. All 1,869 source entries matched.
Both audit_vfs_cutover.py modes (--check and --no-growth) exited 0
with zero ring-0 references and zero growth.

Whole-image SHA-256 for target/4f3/fat32.img and both historical
disk.img copies matched both before records and the workload constant
`fc4867fa2b1aa2e9e9c4bb60f3793a19a456cdf0b55af88fec6765f3d7e07faa`.
No new guest media or mutation audit.

## Remaining dependencies

Retain [3D routes 1–9](hw-usb-11c-4f-3d-qualification.md) and
[4F decisions](hw-usb-11c-4f-enforcement-architecture.md).
Ordinary builds lack this publication. Read guests have zero writable
range. Gated builds leave raw peers, principal continuity, alternate
routes and native lifecycle coverage unresolved.

1. The bound backend denies before publication. No independently
   authorized live path exists here. M3 needs authenticated process and
   image continuity, Account, session, protected presenter, foreground,
   unlock, display/TTY and attachment generations held through atomic
   VFS namespace handoff. Both race orders, dropped notices, restart,
   guard ordering and zero post-fence acceptance remain unproved.
2. Settlement needs recoverable original-operation correlation across
   requester/provider loss, late results, last close or exit, busy
   unmount, lease, grant, requests, writeback and final inventory.
   Independent media and namespace reconciliation remains outstanding.
3. Both traced client pairs and independent closing review remain open.
   Decisions 10–12 still require owner sequencing, authenticated versioned
   lifecycle messages, reliable monotonic time, unique generations,
   bounded retention and isolated consent qualification. M5 stays deferred.

No runtime changes, permission issuance, writable expansion, USB mutation,
observation replay, formatting, positive gate retries, commit or push.
Zero masks, copied 34/35, StorageCtl 11, RPC v1 and ABI remain unchanged.
