# HW-USB-11B-0D — integrated VFS ownership and filesystem quarantine enforcement

This milestone connects the production FAT failure-containment gate to the
existing attachment-bound exclusive lease, the storage manager authorization
lifecycle, and the USB provider admission boundary. Writable FAT mounting,
persistent quarantine, repair, physical writes and production automount remain
disabled. The hosted suite exercises the real production FAT, attachment,
lease and provider-admission logic; the native run exercises the real
registered VFS attachment and an independent authenticated competing writer.

**Outcome.** The integrated quarantine, provider enforcement, reacquisition
rejection, concurrent-mutation containment, native competing-writer and
competing-flush rejection, exactly-once lease settlement and read-only
regressions pass. Pre-login *writable* authorization remains PARTIAL because
the harness still triggers the legitimate mount after the automated login.
The outstanding-mutation lifecycle is PARTIAL: raw WRITE/FLUSH failure is
natively qualified, but no native VFS filesystem mutation has exercised the
integrated path. Admission to one isolated opt-in writable FAT experiment is
granted under the conditions in §9; full writable qualification, production
and physical readiness remain BLOCKED.

## 1. Baseline and scope

Read: `docs/drivers/hw-usb-11b-0a-qualification.md`,
`docs/drivers/hw-usb-11b-0b-qualification.md`,
`docs/drivers/hw-usb-11b-0c-qualification.md`. HW-USB-11B-0C was PARTIAL and
HW-USB-11B-1 was BLOCKED. The 0C run obtained independent WRITE (LBAs 2–5) and
whole-device FLUSH grants for the registered VFS attachment, validated them
after lease commitment, and used the no-mutation fallback because the
attachment contract requires a valid FAT filesystem. No WRITE or FLUSH
reached hardware and both images were unchanged. Its gaps were pre-login
writable authorization, native competing-writer rejection, integrated FAT
quarantine, mutation-failure lifecycle and nonpersistent quarantine.

This milestone does not redesign storage, enable writable FAT mounting, add
storage authorities, or change the incumbent kernel storage path.

## 2. What changed

### FAT containment latch (production)

- `sunlight-block/src/lib.rs`: new `BlockDevice::mutation_uncertain(&mut self)`
  hook (default no-op), forwarded through `&mut D`, `CachedBlockDevice` and
  `PartitionBlockDevice`.
- `sunlight-fat/src/fat.rs`: `MountIo::latch(error, notify)` records the first
  ambiguous outcome. A mutation-related latch (`notify = true`) calls
  `inner.mutation_uncertain()` **before the failing call returns**. Read
  failures latch locally without notifying because no medium mutation was
  submitted. `write_block`, `flush` and `Fat32::sync` use the same latch;
  `sync` still honours `barrier_only_failure`.
- `sunlight-fat/src/fat/write.rs`: `mutate()` and the rollback-failure path use
  `dev.latch(Uncertain, true)`.

### VFS attachment ownership

- `sunlight-fs/src/vfs/attachment.rs`: `quarantined_attachment()` and
  `fat_quarantine_active()` expose a retained writable FAT mount that entered
  containment. New FAT publication in that namespace is refused while any
  writable mount is uncertain.
- `services/vfs_server/src/directory/attachment/native.rs`: the USB-backed
  `Device::mutation_uncertain` calls `volume.quarantine(lease)` and logs
  `[USB-FAT] provider quarantine latched ...` or the failure status.
- `services/vfs_server/src/directory/attachment/device.rs`: the generic
  attachment device fences on `mutation_uncertain`.
- `services/vfs_server/src/usb_volume.rs`: `quarantine(lease)` sends
  `QUARANTINE_ATTACHMENT` synchronously.

### Provider enforcement

- `ipc/src/usb_storage.rs`: `QUARANTINE_ATTACHMENT: u64 = 24`.
- `services/sunlight-usb-mouse/src/lease.rs`: `admit()` takes a `quarantined`
  flag. When set it returns `DENIED` for `WRITE`, `FLUSH`, `ACQUIRE_EXCLUSIVE`,
  `REQUEST_WRITE`, `REQUEST_FLUSH` and `REQUEST_VFS_READ`; `READ`, `RELEASE`,
  `RELEASE_EXCLUSIVE` and `REVOKE_GRANT` remain allowed. `Attachment` is now
  `Copy`.
- `services/sunlight-usb-mouse/src/storage_ipc.rs`: `Server.quarantined`
  latch; `QUARANTINE_ATTACHMENT` handler validates the VFS read grant, the
  committed exclusive lease and the issuer before setting the latch; `CHECK`
  and `BIND` deny while quarantined; `compatible()` passes the latch to
  `admit()`. A `PREFLIGHT` const lets the qualification profile attach a
  writable disposable fixture while the VFS still mounts it read-only.

### Native harness

- `sunlight-utils/src/bin/storagectl.rs`: preflight/contender signalling
  (`SUNLIGHT_USB_VFS_PREFLIGHT`, `SUNLIGHT_USB_VFS_CONTENDER`).
- `services/sunlightctl/src/usb_storage.rs`: `vfs-contender` spawns a detached
  `vfs-contender-wait`, which obtains independent raw WRITE and FLUSH grants,
  waits for the VFS commit, then races `ACQUIRE_EXCLUSIVE`, `WRITE` and
  `FLUSH` against the live attachment.
- `tools/test_hw_usb_11a_1.py`: `--writable` (no host read-only) and
  `--contender` (runs the detached client and waits for `[USB-CONTENDER]
  result=PASS`).

## 3. Synchronization and ordering guarantees

1. The FAT I/O gate latches the **first** ambiguous outcome on the thread that
   submitted the mutation, before returning to the filesystem caller.
2. For a mutation latch the gate calls the provider hook synchronously. For a
   USB attachment the hook sends `QUARANTINE_ATTACHMENT` and waits for the
   provider reply, so when the FAT mutation returns `Err` the provider has
   either latched the quarantine or logged a failure status.
3. The provider sets `quarantined = true` on the same single IPC service
   thread that serialises all requests. Every later `compatible()` check
   observes the latch before a request can be created, so containment takes
   effect before another mutation can pass the admission boundary.
4. `admit()` denies every writable or acquisition path while quarantined and
   leaves reads and withdrawal available.
5. The latch is not cleared by lease release or reacquisition. A replacement
   attachment, including a different source, cannot publish in the live
   namespace while a writable mount is uncertain.
6. Withdrawal of an uncertain writable mount returns `FsError::Io`; closing an
   open description still succeeds.
7. A definite pre-submission rejection (`write_rejected`) does not notify the
   provider because the medium was not modified; the mount is still poisoned
   locally and emits no further backend events.

## 4. Hosted evidence

Command:

```sh
cargo test --offline --target x86_64-unknown-linux-gnu \
  -p sunlight-fat -p sunlight-fs -p sunlight-usb-mouse --lib -- --test-threads=1
```

Result: **25 FAT + 142 filesystem + 58 USB-service = 225 passed, 0 failed.**

New production-path tests:

- `sunlight-fat`: `uncertain_mutation_notifies_provider_exactly_once_before_return`,
  `definite_pre_submission_rejection_does_not_notify_provider`,
  `barrier_failure_notifies_provider_once_and_blocks_replay`,
  `ordinary_mutation_never_notifies_provider`.
- `sunlight-fs`: `uncertain_attachment_latches_quarantine_and_blocks_readmission`.
- `sunlight-usb-mouse`: `quarantine_blocks_writable_admission_but_not_reads_or_withdrawal`,
  `uncertain_directory_entry_latches_quarantine_without_compensation`,
  `competing_raw_writer_and_flush_are_rejected_while_quarantined`,
  `stale_authority_cannot_transfer_to_replacement_attachment`,
  `failure_before_media_modification_rolls_back_without_quarantine`,
  `duplicate_failure_notification_and_queued_writers_stay_fenced`,
  `successful_ordinary_mutation_does_not_quarantine`.

### Original unsafe directory-entry mutation (controlled backend)

The test allocates a cluster, submits the parent directory-entry write,
modifies the backend medium, then returns `BlockError::Uncertain` (fault
ordinal 8, 60 bytes applied). Recorded backend mutation trace:

```text
[Write(1), Write(7), Flush, Write(8), Write(9), Write(12), Write(12), Write(10)]
```

`Write(1)`/`Write(7)` are FSInfo, `Write(8)`/`Write(9)` are the two FAT
mirrors, `Write(12)` initialises the child, and `Write(10)` is the parent
entry. The failure is at `Write(10)`. Assertions:

- FAT immediately enters containment (`quarantined_attachment() == Some(id)`,
  `fat_quarantine_active()`).
- Provider notified exactly once; no compensating cluster-release write and no
  replay after the failure.
- Both FAT copies (LBA 8 and 9) retain the uncertain allocation (EOC), and the
  parent short entry carries the applied cluster pointer.
- Later reads, creates and flushes follow containment and produce no backend
  events.
- Safe description closure succeeds.

Additional coverage: failure before media modification rolls back without
quarantine; duplicate failure and queued writers stay fenced; a competing raw
writer/flush and a fresh exclusive acquisition are rejected while quarantined;
lease withdrawal does not restore writable admission; stale authority cannot
transfer to a replacement attachment; an ordinary successful mutation never
quarantines. Issuer restart (`bounded_reap_and_empty_restarted_issuer`),
identity binding/revocation, stale connection and controller fencing are
covered by the existing `sunlight-sm` and `request_outcome`/`xhci_event`
suites.

These are hosted tests. They are **not** native hardware qualification.

## 5. Native competing-writer qualification

Build environment:

```sh
export SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_DIRECT_QEMU=1 \
  SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_USB_VFS_READ=1 \
  SUNLIGHT_INPUT_DIAGNOSTICS=1 SUNLIGHT_USB_VFS_PREFLIGHT=1 \
  SUNLIGHT_USB_WRITE_TEST=1 SUNLIGHT_USB_VFS_CONTENDER=1
cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 \
  tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel \
  target/hw-usb-11b-0d/contender.iso
python3 tools/test_hw_usb_11a_1.py target/hw-usb-11b-0d/contender.iso \
  target/hw-usb-11b-0d/contender.img target/hw-usb-11b-0d/contender \
  --preflight --writable --contender --cpus 1
```

Stock SeaBIOS, one vCPU, Q35, one `qemu-xhci` controller. ISO SHA-256
`329ac00bd4ee005e4f6d6a065c3004d59b05437d1cd9d5a27e6ceeef75cc6570`.

Authenticated identities: VFS `Peer(3, 50, 25)`, provider `Peer(9, 56, 36)`,
independent contender `Peer(43, 92, 102)`; controller 1, connection 3, lease 1.

Ordering and result:

```text
# before the VFS commit: independent raw grants
[BLOCK-MEDIUM] grant=3 rights=5 first=2 blocks=4 max=1024
[BLOCK-AUTH] issue role=1 recipient=Peer(43, 92, 102) ... generation=3
[BLOCK-MEDIUM] grant=4 rights=9 first=0 blocks=131072 max=1024
[BLOCK-AUTH] issue role=1 recipient=Peer(43, 92, 102) ... generation=4
# VFS attachment preparation and commit
[USB-ATTACH] reserved lease=1 grant=7 client=(3, 50) connection=3
[USB-ATTACH] preflight lease=1 right=4 generation=6 first=2 blocks=4 max=1024
[USB-ATTACH] preflight lease=1 right=8 generation=7 first=0 blocks=131072 max=1024
[VFS-C2J1A-NATIVE] committed parent=1 lease=1
[USB-ATTACH] committed preflight lease=1 generation=6 right=4
[USB-ATTACH] committed preflight lease=1 generation=7 right=8
# the independent client races the live attachment
[USB-BLK-CLIENT] VFS contender rejected write=5 flush=6
[USB-CONTENDER] result=PASS
```

The contender's `ACQUIRE_EXCLUSIVE` returned `BUSY`; its `WRITE` and `FLUSH`
returned `DENIED` at the provider boundary. No rejected request produced a
mutation CDB. Withdrawal revoked the parent and child grants and released
lease 1 exactly once. Audit (`tools/audit_hw_usb_11a_3.py ... mount`):
`{"status":"PASS","sectors":64,"released":["1"],"opcodes":["00","12","1a","25","28"],"parents":[Vacant...]}`.
No `WRITE(10)` (`2a`) or `SYNCHRONIZE CACHE` (`35`) opcode appeared. The
fixture SHA-256 was identical before and after
(`f48d7e01abe6ce9f3a71127cf9ff3aa45839ecae71c5189832352eb0870f2642`).
Shutdown reached S5 and QEMU exited 0 (`shutdown.json {"status":0}`).

This is a real separately authenticated native process, not a hosted model.
No filesystem mutation was issued during the experiment.

## 6. Read-only and replacement regressions

| Run | Result | Evidence |
|---|---|---|
| `readonly/` (`readonly.iso` `da64ac7a…dfee8`) | PASS | 64 sectors, release `["1"]`, same five opcodes, S5/0, image unchanged. |
| `replace/` (`readonly.iso`, A/B) | PASS | 82 sectors, releases `["1","2"]`, both parents Vacant, S5/0; A `f48d7e01…`, B `2514f1f0…` unchanged. |
| `ordinary/1cpu` (10B ordinary ISO) | PASS | `--future --authority --issuer-loss --runtime --takeover`; future detach/denied/protected/allow/restart PASS, S5. |
| `focus/1cpu` (0B lease ISO) | PASS | `--reconnect --future --authority --runtime --takeover`; WRITE10 + reconnect PASS, exclusive contender rejected, S5/0, exact write region. |
| `protected/` (0B `read.elf`) | PASS | S5 and both closed-image `fsck.fat` byte/payload checks PASS. |

`ordinary/1cpu` and `focus/1cpu` are raw WRITE/FLUSH transport regressions,
not VFS filesystem mutations.

## 7. Pre-login writable authorization (PARTIAL)

The registered VFS service is spawned by the kernel and authenticated before
login: `[BLOCK-AUTH] issue role=3 recipient=Peer(3, 50, 25)` at boot, and the
pre-login USB probe reads sector zero (`sector0=Ok(())`) before the login
screen. Grant issuance uses the kernel-attested VFS identity and the live
VFS → controller owner → storage-manager chain, not the shell's credentials.

However, in this harness the legitimate attachment preparation, exclusive
lease commitment and independent WRITE/FLUSH grant acquisition (SM grants 6
and 7) are triggered by `storagectl usb-read`, which the harness types after
the automated root login. The only legitimate pre-login mount paths are
`init`'s `storagectl fstab` (which runs before the USB provider service and
the harness-attached device exist) and the candidate `vfs_c2j1b` automount,
which this milestone explicitly excludes. The harness therefore demonstrates
service authentication independent of login, but not the writable grant
acquisition before login. Both pre-login writable gates are PARTIAL, not PASS.

## 8. Outstanding-mutation lifecycle (PARTIAL)

Already qualified (raw transport, 10B/10C):

- Native WRITE(10) and SYNCHRONIZE CACHE success; NBD-held WRITE and FLUSH
  returned native status 17 (INDETERMINATE) with no replay.
- Controller fencing on native WRITE/FLUSH timeout; DMA retained, not
  fabricated as settled.
- Issuer loss/restart and controller takeover on the ordinary/focus replays.
- Persistence after S5 and reboot for the native write/flush fixture.

Not yet exercised: a **real writable VFS filesystem mutation** failing or
becoming indeterminate while the attachment is live. The FAT containment
before compensating writes, provider quarantine latch and filesystem lease
settlement are therefore hosted-qualified only. Owner exit, device removal,
issuer/provider failure and controller fencing during a *filesystem* mutation
remain unproven. This is why OUTSTANDING-MUTATION-LIFECYCLE is PARTIAL and
must not be reported as integrated native filesystem failure qualification.

## 9. Admission decision

### A. First isolated writable FAT experiment — PASS (admitted, conditioned)

The essential safety mechanisms are implemented and independently supported:
FAT containment on the first ambiguous mutation, no compensating release or
replay, provider quarantine that denies every writable/acquisition path while
leaving reads and withdrawal available, non-bypass by release/reacquisition
or a fresh grant, exclusive-lease competing-writer rejection (native), and
exactly-once settlement (native). Native ownership enforcement is
demonstrated. Admission is granted for **one isolated opt-in experiment on
freshly provisioned disposable QEMU media**, conditioned on:

- the experiment first injects a controlled uncertain mutation on disposable
  media and confirms `[USB-ATTACH] quarantined` at the provider before any
  real mutation, treating a missing latch as a stop condition;
- any medium that experiences an uncertain mutation is retired, never
  automatically reused, and requires explicit verification/readmission;
- pre-login writable authorization and the native integrated fault path are
  recorded as PARTIAL until the experiment exercises them.

This is non-circular: the experiment is admitted to *produce* the missing
native filesystem evidence, not blocked on it.

### B. Full writable FAT qualification — BLOCKED

Actual native mutation, failure containment, persistence, removal and clean
unmount on a writable VFS mount have not been exercised.

### C. Production and physical writable readiness — BLOCKED

Persistent quarantine, physical DMA settlement, real-controller behavior and
broader recovery remain unresolved.

## 10. Status

| Gate | Status | Boundary |
|---|---|---|
| INTEGRATED-FAT-QUARANTINE | PASS | Production FAT gate + VFS attachment, hosted. |
| QUARANTINE-PROVIDER-ENFORCEMENT | PASS | `admit()` denies writable paths, hosted; native latch compiled, not fault-injected. |
| QUARANTINE-REACQUISITION-REJECTION | PASS | Release/reacquire and fresh grant cannot bypass, hosted. |
| CONCURRENT-MUTATION-CONTAINMENT | PASS | Queued writer and duplicate failure fenced, hosted. |
| NATIVE-COMPETING-WRITER-REJECTION | PASS | Independent Peer(43,92,102) WRITE denied at provider. |
| NATIVE-COMPETING-FLUSH-REJECTION | PASS | Independent FLUSH denied; no `35` CDB. |
| PRE-LOGIN-VFS-WRITE-AUTHORIZATION | PARTIAL | Service auth pre-login; writable grant acquisition post-login. |
| PRE-LOGIN-VFS-FLUSH-AUTHORIZATION | PARTIAL | Same ordering gap. |
| EXACTLY-ONCE-LEASE-SETTLEMENT | PASS | One release per lease in mount/replace audits. |
| OUTSTANDING-MUTATION-LIFECYCLE | PARTIAL | Raw WRITE/FLUSH failure native; no native VFS mutation failure. |
| FIXTURE-INTEGRITY | PASS | All fixture hashes identical before/after. |
| READ-ONLY-REGRESSION | PASS | Pre-login read, mount, file reads, removal, replacement, S5. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict and no-growth: 0 references. |
| FIRST-WRITABLE-FAT-EXPERIMENT-ADMISSION | PASS | One isolated disposable experiment, conditions in §9A. |
| FULL-WRITABLE-FAT-QUALIFICATION | BLOCKED | No native writable VFS mutation. |
| PRODUCTION-WRITE-READINESS | BLOCKED | No production writable publication. |
| PHYSICAL-WRITE-READINESS | BLOCKED | No physical writes. |

## 11. Regression preservation

- Focused hosted suite: 225 passed (25 FAT, 142 filesystem, 58 USB service).
- Storage-manager suite: 5 passed (identity binding, attachment scope, issuer
  restart/reap, revocation).
- Protected FAT: S5 and both closed-image `fsck.fat` checks PASS.
- Pre-login read-only VFS authorization and native read-only mount: PASS.
- Replacement-device isolation: PASS (fresh lease 2, releases 1/2).
- Clean unmount and withdrawal: PASS (parents Vacant, zero pending blocks).
- Independent raw WRITE and FLUSH: PASS (`focus/1cpu`, `ordinary/1cpu`).
- Ordinary-build writable transport disabled: PASS (10B ordinary replay).
- Both VFS ownership guards: 0 references / 0 new.

Historical failures are preserved, not fixed here: the hosted VFS
`boot_root_seed` mismatch (0 vs 2) and the unexplained mount-stress cycle-14
failure remain open in their original reports, as do the earlier TTY and
harness failures.

## 12. Changed files

- `Cargo.lock`
- `ipc/src/usb_storage.rs`
- `services/sunlight-usb-mouse/Cargo.toml`
- `services/sunlight-usb-mouse/src/lease.rs`
- `services/sunlight-usb-mouse/src/lib.rs`
- `services/sunlight-usb-mouse/src/storage_ipc.rs`
- `services/sunlight-usb-mouse/src/quarantine_tests.rs` (new)
- `services/sunlightctl/src/usb_storage.rs`
- `services/vfs_server/src/directory/attachment/device.rs`
- `services/vfs_server/src/directory/attachment/native.rs`
- `services/vfs_server/src/usb_volume.rs`
- `sunlight-block/src/lib.rs`
- `sunlight-block/src/partition.rs`
- `sunlight-fat/src/fat.rs`
- `sunlight-fat/src/fat/write.rs`
- `sunlight-fat/src/tests/fsinfo.rs`
- `sunlight-fs/src/vfs/attachment.rs`
- `sunlight-fs/src/vfs/storage_tests.rs`
- `sunlight-utils/src/bin/storagectl.rs`
- `tools/test_hw_usb_11a_1.py`
- `docs/drivers/hw-usb-11b-0d-qualification.md` (this report)

## 13. Failed attempts (retained)

- First contender attempt: the fixture was still host read-only, so the
  inventory filter rejected it; corrected with `--writable`.
- Second contender attempt: the VFS service could not create the `/tmp`
  signal; corrected the harness signalling path.
- Read-only regression attempt: the contender waits were unconditional, so
  the non-contender run stalled; gated behind `SUNLIGHT_USB_VFS_CONTENDER`.
- Protected-boot run: QMP unix socket was blocked by the sandbox; rerun with
  escalation.

## 14. Exclusions

No writable FAT mounting, persistent quarantine, automatic repair, physical
USB writes, production automount, new storage authorities, controller
ownership handoff or removal of the incumbent kernel storage path was
implemented. HW-USB-11B-1 is admitted only for the single isolated experiment
in §9A; production and physical writable storage remain BLOCKED.
