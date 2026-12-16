# HW-USB-11C-4G-1 — Isolated qualification

2026-12-16 · **M3 BLOCKED · M4 NO-GO** · Executor and report author Codex.
Independent closing review remains outstanding.

## Evidence ledger

| Gate | Result | Executed here | Native limit |
|---|---|---|---|
| Acceptance ordering | **BLOCKED** | PASS for 20 paired model schedules and 34 individual context mismatches | NOT_RUN for live acceptance. No independent authority or instrumented guarded handoff. |
| Original mutation settlement | **BLOCKED** | PASS for scripted success, confirmed failure and retained unknown | NOT_RUN for live settlement. No accepted original mutation or corresponding resource and media record. |
| Application compatibility | **PARTIAL** | PASS for both hosted adapters. FAIL retained for two historical guest tails. | BLOCKED for causal comparison on both firmware paths. Neither qualifying traced pair available. |

No new regression demonstrated. No runtime defect isolated for correction.
Only the standalone test and this record were added to the source tree.

## Frozen inputs and execution record

Used the [4G boundary](hw-usb-11c-4g-integration-plan.md) on dirty HEAD
`4645bf4c8fcd4b4445be034b71e317370b944b89`. All 1,869 listed inputs
matched `target/4f3d/source` before and after execution, SHA-256
`a856ef403d01d96e6906c5a7426e71df0d416b4cbe8ec6752e9517719a793d2c`.
This identifies the checked subset only. The new isolated test is separately
hashed. Reuse [3D profiles and nine route findings](hw-usb-11c-4f-3d-qualification.md)
unchanged. Ordinary lacks the USB publication, read used debug Q35 with
two CPUs, USB direct/firmware QEMU, runtime, VFS read, provision and input
diagnostics, zero writable range. Gated variants retain build evidence only.

Local review directory `target/4g1/` holds the pre-run SHA-256 list
`freeze` (digest `059d99231b7aed47e238c6a052b363a1e334526a1e9e1edde1cd0dea86bd4edc`).
It covers the plan, source manifest, interpreter, test with schedules and
expected assertions, audit script, 3D pair recipe/log, both fixture manifests
and executables, run3 workload, probed ISO, commands, inputs, before records,
serial and SCSI traces. The 55-entry lists `base` and `current` are relative
to their respective `target/4f3d/` subdirectories and cover Cargo files and
the four saved crates. Compared base vfs.rs bytewise to HEAD and current
to the incoming adapter. Rechecked freeze and both lists after execution.
There is no matched baseline guest binary in this evidence.

One invocation per row below, all exit 0. No failed setup, retries or
omitted test failures in this stage. Commands use repository root.

| Invocation | Local output | Observed |
|---|---|---|
| `python3 -I tools/tests/usb_11c_4g1.py` (3.14.10) | `model` | 87 PASS lines, SHA-256 `2a9de1c9914fba6f2bfab9a11e0ba480ecba449c42df9b5eba4ffbeed8d08a0e` |
| Saved base then current `target/4f3d/{base,current}/target/x86_64-unknown-linux-gnu/debug/deps/sunlight_fs-d6ee1ec051b8e088` individually with `--exact vfs::storage_tests::paired_read_after_refusal` | `base.log`, `current.log` | 1 passed, 147 filtered each. Existing offline locked sunlight-fs lib builds with default features. |
| `python3 tools/audit_vfs_cutover.py --check` | `check` | PASS, zero ring-0 VFS ownership references |
| `python3 tools/audit_vfs_cutover.py --no-growth` | `no-growth` | PASS, zero references and zero new references |

## Model checkpoints and limits

[Executable fixture](../../tools/tests/usb_11c_4g1.py) uses integers for
expected predicates and owner epochs, a millisecond clock and in-memory
records only. No production imports, prompt, endpoint, media or transferable
authority. [4F owner mappings](hw-usb-11c-4f-enforcement-architecture.md#existing-component-reuse)
supply the following interpretation.

* Lines 1–9 and 87 exercise hypothetical VFS accounting and UAC correlation.
  Pending 59,999/60,000/60,001 ms and granted 299,999/300,000/300,001 ms
  admitted only the first of each triple. Unknown peer, altered reply fields,
  cancellation before decision, duplicate decision/revoke, stale generation,
  absent or backward clock and exhaustion refused. Escape, presenter loss,
  interrupted focus and restart all invalidate pending state at the same
  close checkpoint. Lost decision leaves entry unavailable, status reads
  retained state. One pending or granted per instance, 63 pending plus one
  unresolved filled 64 slots. The next failed, then pending expiry freed
  capacity without evicting the unknown. These are proposed limits only.
* Lines 10–43 compare the actual submitter's process/image/VM and credentials,
  Account membership and issuer, sessiond Running unlocked desktop,
  display/TTY foreground and focus epoch, SM and VFS provision, health,
  scope and connection, then serialized VFS anchor, mount, parent generation,
  leaf absence, alias and mkdir effect. Each mismatch left consumption,
  allocation and requests at zero. Borrower and spoof are predicate changes.
* Lines 44–83 reserve first and enter in that owner order. Each named
  invalidation runs separately on each side of the same atomic local
  comparison and handoff. Revoke uses a message, expiry the clock, other
  changes an authoritative epoch without notification. Replacement keeps
  names but changes attachment. Focus regain cannot restore an old epoch.
  Closure first yielded 0/0/0, acceptance first 1/1/2 for consumption,
  allocation and scripted provider requests. Fence stayed false inside
  the section, then true with no re-entry or second effect.
* Lines 84–86 join VFS operation generation and owner vector including
  attachment, provider, connection and lease to requests 41 and 42.
  Grant retirement is a per-operation inventory predicate. Missing closure
  proof withheld fence. One remaining holder blocked withdrawal. Final
  close/exit is represented by dropping the last reference. Release and
  verified reap were distinct. Early confirmed failure waited for final
  reap, delayed success waited for its original receipt. Duplicate and
  foreign receipts failed. Provider loss, timeout, cancellation, DMA release,
  replacement and clean hash supplied no outcome. Even with sync, withdrawal,
  absent mount, lease, references, parent and grant accounted, the missing
  result remained fenced, undrained and charged.

These are sequential state transitions. Epoch visibility, atomicity, protected
input, authenticated receipts and retained state are assumptions. Loss and
restart are represented by missing inputs or invalidation. There is no
distributed recovery, real holder exit, grant transport or scheduler proof.
The actual [bound backend](../../services/vfs_server/src/directory/attachment/native.rs#L193)
still installs denial before publication. No live guard chain reaches an
authorized [mkdir](../../sunlight-fs/src/vfs.rs#L794). The live prerequisite
failed before fixture admission. No guest, positive trial, shutdown or
new offline image audit was attempted.

## Client findings

Re-read `target/4f3/{sea3,ovmf3}/serial.log`. Both join client (3,50),
controller 1, connection 4, lease 2 and grant 142. Each final request
was for 512 bytes. Line references below are one-based.

| Historical run | Reservation and refused reverse copy | Accepted / dispatched / terminal 0 | cat failure and later failed open | Lease release |
|---|---|---|---|---|
| sea3 | 5799, 7149/7160 | 202, LBA 1107, 7495/7497/7499 | read 7509, open 7814 | 8684–85 |
| ovmf3 | 5804, 7163 | 195, LBA 1078, 7392/7394/7408 | open 7432, open 7773 | 8583–84 |

Neither log supplies the [availability check](../../services/vfs_server/src/directory/attachment/native.rs#L85)
and [client returns](../../services/vfs_server/src/usb_volume.rs#L188)
for READ, STATUS, CHUNK offsets 0 through 480 by 32, CANCEL or RELEASE.
Provider completion and eventual lease release cannot identify delivery
or exclude a subsequent pre-submit failure. Vortex counters cannot fill
this gap. No matched traced pre-enforcement control. Stopped both branches
at trace availability, zero of one pair used per firmware. Guest bytes,
cursor, errno precedence, namespace, close and per-request release parity
through the failing tails remain unverified. [3A](hw-usb-11c-4f-3a-qualification.md)
sea5/ovmf5 stopped short.

Both saved memory fixtures read `fixture\n` at offset zero, closed, returned
EROFS on mkdir and read the same eight bytes on clean reopen. Separate
faults at reopen and read left subsequent open failing after fault removal.
Zero disk mutations in all six cases. This confirms the shared adapter
latch only. Preserve it. Reuse [4F](hw-usb-11c-4f-qualification.md) parent,
mode, append, earlier errors and per-effect checks, [4E-3](hw-usb-11c-4e-3-qualification.md)
libc r+ mapping, 3D shared cursor checks and [3B](hw-usb-11c-4f-3b-qualification.md)
Files, copy, Edit local saves and sampled wrappers. No live USB save claim.

## Review handoff and stop

Carry forward the entire 3B attempt inventory, including 27 focused passes,
three further 3D checks, incomplete libc, ignored Files case, corrected
Persian case, historical boot-root failure, 31/32 boot markers (stat 72
versus 56), build/probe failures, interrupted runs, seaw and sea11 missing
request 4 release. Combined outage commands lack completions. Retain the
eight audited 3B copies and sea12/13's 82 terminal reads, 80 releases and
two diagnostic reaps at read scope only. No historical failure was cleared.

Independent verdict **NOT_RUN**. Review against the frozen inputs and
3D rows 1–9, particularly principal continuity, raw gated peers and
incomplete native lifecycle coverage. No changed runtime route or positive
trace to attest. Observation closure, zero masks, ABI, RPC v1, inventory,
StorageCtl 11 and copied 34/35 remain untouched.

Return sequencing to the owner under [4G](hw-usb-11c-4g-integration-plan.md).
Live work requires an independently authorized path through the actual
guards under unchanged policy, separately identified and approved by the
owner. None established. Changing that boundary requires a separate
architecture decision. No permission issued, writable admission, formatting,
commit or push. Decisions 10–12 and M5 remain deferred.
