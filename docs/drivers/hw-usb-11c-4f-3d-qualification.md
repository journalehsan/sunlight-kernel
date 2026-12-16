# HW-USB-11C-4F-3D — Enforcement qualification

2026-12-16 · **M3 BLOCKED · M4 NO-GO**

**Review disposition — bounded exclusions accepted, full coverage withheld.**
Reviewer: Codex, fresh source and artifact review of the incoming implementation.
I performed the review independently of the earlier reports' conclusions
and made no implementation changes. This is a technical review by the
report author. No separate human or second-reviewer attestation is claimed.

The [3C work list](hw-usb-11c-4f-3c-boundary-review.md) and
[4F decisions 1–9](hw-usb-11c-4f-enforcement-architecture.md) govern.
The nine route dispositions below cover the current refusal boundary.
Compatibility remains mixed. Neither acceptance ordering nor settlement of
an original mutation has a qualifying witness. Keep [5H](hw-usb-11c-4e-5h-architecture-closure.md)
closed.

## Candidate and evidence

HEAD `4645bf4c8fcd4b4445be034b71e317370b944b89` plus incoming changes.
Local `target/4f3b.before` SHA-256
`f2dc609e18492bb29c74334734a0c924c6f1bc9d694519e5ffd9487779265615`
identifies the earlier tree. Rechecked 1,869 entries from that manifest
(root Cargo files and rs/toml/py/sh under kernel, ipc, services, sunlight-*,
compat-linux and tools). All matched. Ordered subset `target/4f3d/source`
SHA-256 `a856ef403d01d96e6906c5a7426e71df0d416b4cbe8ec6752e9517719a793d2c`.
This check covers listed inputs only. The incoming tree was already dirty.

* **Ordinary** — [3B restoration](hw-usb-11c-4f-3b-qualification.md)
  checked the offline default build and embedded binaries. Without
  VFS_READ_PROFILE the USB branch of
  [stage_reserved](../../services/vfs_server/src/directory/attachment/native.rs#L153)
  is absent. None of the nine routes below has this USB publication as
  a destination. Ordinary FAT, tmpfs and separate kernel controller
  operation are outside the USB restriction.
* **Read** — [3](hw-usb-11c-4f-3-qualification.md) and
  [3A](hw-usb-11c-4f-3a-qualification.md) SeaBIOS/OVMF and 3B SeaBIOS.
  Debug Q35, two vCPUs, SUNLIGHT_USB_{DIRECT_QEMU,FIRMWARE_QEMU,RUNTIME,VFS_READ,PROVISION}
  and SUNLIGHT_INPUT_DIAGNOSTICS set to 1. Read-only nodes, zero authorized
  write range. ISO hashes for the original pair and sea14, then sea12/13,
  respectively, are
  `7ae53a16810276bec0478417f7942d58549965d050cc44f5900fe065970c90a2`
  and `8c41eae624cc0dfa89b976db84e49486a360f8f14ef40e7d66b7c5a5373e651f`.
* **Gated** — reuse [4F](hw-usb-11c-4f-qualification.md) builds with
  USB VFS read, preflight and writable FAT flags, and additionally write
  test, runtime and provision in the full variant. Source and compilation
  only. No native writable claim. The same staging code checks lease
  connection, controller 1, whole extent and bind, validates FAT and sets
  `deny_mutations` on every bound USB backend before publication.
  Neither writable capability nor a new publication removes this step.
  A stale lease fails staging. A non-USB lease is outside this review.

## 1 and 4 — Independent route record

For read and gated builds the common path is native or Helios syscall →
[kernel file publication](../../kernel/src/ipc/vfs_registration/file.rs)
→ [dispatch_file/file_request](../../services/vfs_server/src/runtime.rs#L759)
→ [policy](../../services/vfs_server/src/policy.rs#L553) or existing
[description](../../services/vfs_server/src/open.rs). Registration, caller,
namespace generation, binding and receipt constrain path dispatch.
A description identifies ordinary access. It cannot certify a foreground
principal. Legacy and provider peers have separate entry points below.
Line numbers in the table refer to the [FAT adapter](../../sunlight-fs/src/vfs.rs).
**Excluded** means no effect through that route at this boundary. It
does not certify every submitter or every feature combination in a guest.

| Actual submitter and route | Last reversible check and disposition for a bound publication |
|---|---|
| 1. Task requesting mkdir/mkdirat | Absolute or anchored namespace dispatch resolves the parent. Path guard at 794 precedes directory creation and allocation. **Excluded**. 3/3B guest refusal and 4F copied errors. Relative routes can stop earlier as detailed below. |
| 2. Opener requesting create, exclusive, truncate | Existing collision can fail before creation. Missing names pass parent checks at 590/611 before insertion. Existing truncate reaches 667 before size change if earlier checks permit it. **Excluded**. 4F mixed flags and case alias, sea11 exclusive and sea13 create/truncate. |
| 3. Existing mode-only opener including append | **Preserved**. Ordinary mode checks precede description publication. No create/truncate callback is required merely to open. No decision or nonzero permission mask travels with it. Root RDWR read and sea12 changed-credential holder retained data. Fresh 1000 write modes refused in sea13. |
| 4. Current descriptor user | WRITE and service writev converge on description access and locked offset/EOF selection. Adapter 642/667 precede first write or resize. Offset advances only after nonzero success. Empty I/O grants nothing. Linux positional writes can stop at ESPIPE/EBADF and sea11 path truncate at 38. **Excluded**. 4F hosted duplicate, transfer and resize, 3 root EOF and append, sea12 unchanged cursor. |
| 5. Unlink/rmdir caller | Victim and parent checks at 815–816 precede alias revocation, removal and storage release. **Excluded**. Hosted file and directory attempts, sea13 unlink and sea11 unsupported rmdir. |
| 6. Mover including replacement | Source, destination and both parents checked at 845–848 before stable rename or ordinary rename. Neither displaced identity nor either name changes on refusal. **Excluded**. 4F victim/alias cases, anchored cross-device refusal and sea11/13. No live victim-swap race claim. |
| 7. Copier, mover or launched editor | Source reads use their own access. Destination creation, writes, truncation, replacement and any cleanup or source unlink each re-enter rows 2–6. **USB effects excluded**. Outbound copy and local readback succeeded, reverse copy failed. No inherited editor authority. Hosted partial-copy and save checks do not prove every live GUI failure or a local source's survival under every interruption. |
| 8. Metadata caller, mapper or deferred worker | FAT chmod/chown unsupported at 799–809. Advisory reserve allocates nothing. sea11 link/symlink returned 38. [Helios](../../kernel/src/arch/x86_64/syscall.rs) rejects shared writable mmap before backing (13), FAT retained range at 1881 rejects shared read (95). No shared backing to upgrade or write back. **Excluded** for these paths. No refused write dirties data or enters a worker queue. Required sync, close and retirement retain their existing duties. |
| 9. Legacy sender, alternate entry or direct device peer | **Excluded for bound file effects and read-profile raw writes** by the separate checks below. **Limited** for independently provisioned raw operations in gated builds. No all-peer native verdict. |

**Alternate dispatch.** The default coordinated service combines c2e,
c2i1 (includes c1e2) and persistent KV. Either c1e2 or c2e compiles
`mutate_namespace`. Without both that entry is absent. In 4F's hosted
variants directory open without c2e and the c2e-only Downloads case
returned 95. With c2e and c2i1 the token resolved, then relative mkdir
returned 38 and anchored rename 18. An earlier rejection does not test
the backend. On a resolved USB path the same backend remains decisive.
[Legacy VfsMsg](../../services/vfs_server/src/main.rs#L979) has no trusted
application identity. Supplied UID/GID cannot clear the bit. Its handle
writer requires /etc/localtime and MOUNT_RAM. Namespace helpers reaching
FAT use rows 1, 5, 6 and 8. Unsupported labels have no mutation dispatch.

**Identity changes.** [Shared-table tests](../../kernel/src/ipc/vfs_registration/descriptor_owner_tests.rs)
distinguish the issuing worker from the table owner. Dup, transfer,
re-key and shared close retain or retire the same description. Ambiguous
rows fail lookup. For fork, exec, shared VM borrowers and extensions,
a surviving token still reaches the original backend, a retired token
cannot resolve and a fresh open repeats row 2 or 3. A worker deriving
a directory scope still needs a live binding. In-process extensions
share the host, separate processes cannot inherit a decision because
none exists. This proof depends on the sink, regardless of submitter
classification. Exclusive principal identity across these transitions
and live tests of every combination remain unproven.

**Raw boundary.** [SM](../../services/sunlight-sm/src/block.rs) confines
the attested VFS parent to information/read. [Volume](../../services/vfs_server/src/usb_volume.rs)
checks the owner and CAN_READ. [USB handle](../../services/sunlight-usb-mouse/src/storage_ipc.rs#L333)
takes the actual calling client and validates message shape. Raw write
roles and provisioned range are absent in the read fixture. Filesystem
write/flush require the matching reservation, issued children, live
device, lease and issuer scope before dispatch. Gated payload staging
alone cannot submit. Administrative withdrawal confers no data rights.
A separately authorized raw fixture operation is outside VFS and cannot
stand in for a file effect. No claim about arbitrary provisioned peers,
provider death during an accepted write or alternate controller testing.

## 2 — Invalidation and settlement

| Event | Negative evidence and exclusion | Still unproven |
|---|---|---|
| Expiry, explicit revoke, participant loss/restart, stale or missed delivery | 3 and 3B hosted Account, registration and stale-delivery checks. No issued decision, pending consent, cached allow or event-driven clearing of the backend restriction exists. | Live loss detection, cancellation and revoke ordering across all owners. |
| Exit, exec, credential change, logout, PID reuse | Descriptor argument above, Files restart, sea12 UID/GID 1001 after root, sea13 fresh 1000 after logout. Changed credentials withdrew the retained root profile. | Fresh 1001 guest parity, every reuse race and live principal continuity. Logout during pending consent is unreachable. |
| Focus change, lock, unlock, switch, suspension, startup and degradation | 3 sea3 lines 3248–3627 and ovmf3 3251–3630 each sampled six refusals with reads. Visible return and presenter exit 143 supply no unlock receipt. Neither focus nor unlock enters the FAT denial predicate. No missed transition can turn it off. Hosted suspension only. | Continuous foreground, committed unlocked routing and a live interactive generation guard. |
| Account, sessiond and combined loss | sea12 Account loss then mkdir 30. sea14 existing holder after sessiond loss had six mkdir 30 and six successful read calls. Rechecked sea12 after line 3219 against input. Six poll misses, no subsequent recorded mkdir/cat/storagectl process completion or block acceptance. Lease 1 remained active until shutdown. Both services absent still leaves no grant path or backend enable transition. | Exclude the typed combined-outage commands from results. No proof of launch, refusal, read delivery or explicit unmount. Shutdown cannot substitute for them. |
| Removal, identical replacement, withdrawal, downgrade and quarantine | 3 stale handles, 3A reconnect, 4F republish and 3B hosted retirement. Device availability checks connection on read. New binding reinstalls denial. A capability reduction cannot add a right. | Live downgrade races, nested mount/parent continuity, lost disconnect notifications and positive fixture provenance across replacement. |

**Settlement PASS only for traced reads and holder exit.** Reuse
[3B settlement](hw-usb-11c-4f-3b-qualification.md#resource-settlement-and-media).
Within each guest join controller, connection, client lifetime, grant
and request ID. sea12 had 21 terminal reads, 20 releases and one reap.
sea13 had 61, 60 and one respectively. The two reaps were diagnostic.
The duplicate survived original close and EBUSY, then holder exit allowed
lease 1 release and remount on lease 2. Final inventories were vacant
before S5. A terminal record alone cannot prove application delivery.

**Media PASS at audited scope.** Reuse 3A and 3B offline comparisons,
including all eight 3B copies, whole-image and file hashes, recursive
namespace, fsck and command traces. No new guest or image. Keep the
[3 attempts](hw-usb-11c-4f-3-qualification.md), 3A interrupted replays
and harness failures, and 3B sea9/9b/9c probe failures, sea10 reboot
and retired sea11 with missing request 4 release. Unchanged bytes do
not settle an interrupted guest.

## 3 — Compatibility investigation and focused checks

**MIXED, blocking.** Rechecked local `target/4f3/{sea3,ovmf3}/serial.log`.
After refused reverse copy, sea3 ends the relevant sequence at request
202, LBA 1107, terminal 0 at 7499 then cat read failure at 7509.
ovmf3 ends at 195, LBA 1078, terminal 0 at 7408 then cat open failure
at 7432. Both used client (3,50), controller 1, connection 4, grant 142.
The successful sea5/ovmf5 segment continued through 204. Those replays
stopped before the trailing repetitions. Retain both original failures.

**First failed IPC step unknown.** [Device::read_block](../../services/vfs_server/src/directory/attachment/native.rs#L85)
also checks connection availability before submission. Preflight was off.
[Volume::read](../../services/vfs_server/src/usb_volume.rs#L188) requires
a valid READ reply, STATUS, sixteen 32-byte CHUNK replies and RELEASE.
Even a failed result can trigger cancellation and a release attempt.
The two-second call wrapper collapses transport errors and the device
maps failures to Io. Neither log records the client return for each step.
The last accepted request could lose its reply or fail during retrieval
or release. The next block could fail before acceptance. The displayed
ipc_timeout counter belongs to [Vortex](../../services/sunlight-vortex-shell/src/main.rs#L3200),
not this client. No attribution to a specific call, timeout, host load
or new enforcement regression is justified. A future occurrence needs
client-side stage, result, request, chunk offset and lease correlation.

**Paired baseline check.** Local `target/4f3d/pair` and `pair.log`
used isolated copies of 3's base and current FS harnesses. Compared
base vfs.rs to HEAD and current to the incoming source before running.
The FAT core matched the saved base. On each uncached read-only memory
disk the test read eight exact bytes, closed, refused mkdir with EROFS
and exercised three separate cases. Clean reopen returned the same bytes.
A block read error during reopen or during subsequent read caused failure
and continued refusal after fault removal. Zero write/flush calls in all
cases. Current used deny_mutations, base used the original adapter.
Both tests passed. This isolates the pre-existing latch at the adapter.
It supplies neither a pre-change guest control nor the missing IPC record.

Three additional offline x86_64-unknown-linux-gnu VFS library tests passed
with c2e, c2i1 and persistent KV (`target/4f3d/host.log`).
They covered transfer re-key after teardown, sibling close and unrelated
tables, and explicit reads preserving shared cursor. Reuse 3B's 27/27
and 4F's restricted writable-capable host results. The latter returned
13 before descriptor effects and recorded zero writes/flushes. Guest
EROFS alone could be device protection. Retain ordinary permissions,
root-owned 0755 hosted parent, earlier errors, masks and wrapper limits.

## Consolidated decision

| Classification | Disposition |
|---|---|
| Completed M3 work | Nine-row negative review completed with exceptions. Bounded denial PASS for tested effects. Read settlement, audited media and ordinary build restoration PASS only as scoped above. Native breadth and lifecycle remain PARTIAL. Re-review changed paths and any positive evidence independently. |
| Ownership | PASS on this tree. Ran `python3 tools/audit_vfs_cutover.py --check` and `python3 tools/audit_vfs_cutover.py --no-growth`. Both exited 0 with zero ring-0 VFS references and zero growth. |
| Existing clients and performance | Retain 3B's Files discovery/restart, English/Persian, RTL, themes, action restrictions, copy failures, Edit and libc checks. No live USB save claim. 3's quiet hosted medians changed −2.07% tmpfs and −1.69% ordinary FAT with overlapping ranges. MEASURED only. Keep the noisy series and failed setup attempts. |
| Outstanding defects and failures | Earlier mode-only mediation gap addressed at effect time. No new successful enforcement bypass established. Two unresolved read-loss failures remain blocking. Historical boot-root VFS failure and boot marker drift (31/32, stat 72 vs 56) remain open. Preserve 3B's full inventory including earlier build and probe failures, incomplete libc, ignored Files test, corrected Persian case and retired seaw. |
| Cross-milestone dependencies | Decisions 10–12 defer protected consent, lifecycle protocol and limits to M4. Wider writable and persistence work belongs later. M4 depends on M3. No independently authorized positive path exists in this record. Separate authorization or a sequencing decision is required to obtain the witness. Neither closes a gate. |
| Unproven M3 guarantees | No loss-detecting cross-owner guards through atomic acceptance, both race orders, dropped-event fencing or zero post-fence acceptance proof. No original mutation generation joined through requester/provider loss, late result and final resource release. No full guest compatibility or universal route sign-off. |

Keep both positive gates **OPEN** under the exact
[3C minimum proofs](hw-usb-11c-4f-3c-boundary-review.md). Refusal,
RDWR open and read receipts cannot demonstrate acceptance. Fenced
requires admission closure, cancellation and exit of earlier sections.
Drained additionally requires exactly one authoritative original outcome
and complete release. Unknown work stays fenced and accounted without
retry or replacement certification.

No observation replay, permission issuance, consent implementation,
USB mutation, writable expansion, formatting, production change,
commit or push. No desktop, physical-media or production writable readiness.
