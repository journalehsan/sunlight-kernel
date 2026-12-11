# HW-USB-10A — Final native write admission gates

**Genuine bulk short packets now complete correctly on the live ring.** This
holds both before and after actual TRB-address reuse, in all six firmware and
CPU cells. The ordinary and incumbent guests each reached S5 through the native
`shutdown` command. An explicit, immutable *Indeterminate* outcome now exists
for future WRITE and FLUSH requests, and it is never retried. No WRITE or
SYNCHRONIZE CACHE command executed. All evidence comes from QEMU; none is
physical.

## Baseline

The tree is the uncommitted 09F state on `f22b2417b`. The 09F evidence and
limitations are carried forward without being reopened.

One 09F documentation correction applies. 09F said that bulk Normal TRBs set
ISP. They actually set bit 4, which is CH (`TRB_TR_CH`, QEMU `hcd-xhci.c`
line 165), not ISP (bit 2). Because ISP is clear, QEMU reports a short bulk
transfer only at the Event Data TRB, with ED=1 and EDTLA. A pointer-only ED=0
Short Packet therefore cannot occur on this driver's bulk path under QEMU 11.1.4.
The 09F fence for that case is still correct for controllers that would send
one, and it is unchanged.

## Genuine native short packets

### Mechanism

The hook is the opt-in `usb_short_test` feature, enabled by
`SUNLIGHT_USB_SHORT_TEST=1` through `kernel/build.rs`. It is absent from
ordinary builds and reachable through no IPC. Its only change is to enlarge the
**xHCI TD length** of a bulk-IN beyond the BOT phase length:

* CSW: 13 → 512 bytes.
* 1024-byte data phase: 1024 → 1536 bytes, still inside the device's 4 KiB
  bounce area.

The CBW, the CDB, `dCBWDataTransferLength`, the BOT/CSW checks and the caller
buffers are unchanged. The emulated `usb-storage` device ends each transfer
with a real short USB packet. Its `usb_msd_send_status` copies 13 bytes, and in
DATAIN it copies only `data_len`. `xhci_xfer_report` then sets
`shortpkt` (`chunk > left`) and reports CC 13 at the Event Data TRB.

This is a genuine emulated-USB short transfer, not any of the following:

* a shorter application payload, because the BOT lengths are unchanged;
* an ordinary success of a smaller request, because the controller reports CC 13;
* a SCSI failure, because CSW status is 0 and residue is 0;
* injection, because the event is read from the Event Ring;
* a hosted simulation.

### Raw evidence (`target/hw-usb-10a/short-sea/1cpu`, SeaBIOS, 1 vCPU)

| Case | Requested | Actual (EDTLA) | Event param/status/control | ED | CC | Tag | Slot/EP | TRB | Cycle | Ring reused | EP ctx state / dequeue | DMA |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| CSW, before wrap | 512 | 13 | `0x19/0x0d00000d/0x03038005` | 1 | 13 | `0x19` | 3/3 | `0x10c7120` | 1 | false | 1 (Running) / `0x10c7141` | `0x10c7a00` |
| Data, before wrap | 1536 | 1024 | `0xba/0x0d000400/0x03038004` | 1 | 13 | `0xba` | 3/3 | `0x10c72c0` | 1 | false | 1 / `0x10c72e1` | `0x10c7a00` |
| CSW, after wrap | 512 | 13 | `0x117/0x0d00000d/0x03038005` | 1 | 13 | `0x117` | 3/3 | `0x10c7100` | 0 | true | 1 / `0x10c7120` | `0x10c7a00` |
| Data, after wrap at reused `0x10c7120` | 1536 | 1024 | `0x119/0x0d000400/0x03038005` | 1 | 13 | `0x119` | 3/3 | `0x10c7120` | 0 | true | 1 / `0x10c7140` | `0x10c7a00` |

The QEMU trace (`short-focus2/1cpu/xhci.trace`) shows the same TRB address
fetched on one live ring for different TDs. First it was fetched as
`TR_NORMAL … s 0x00000200` (CSW, cycle 1), with `usb_msd_send_status … len
512` → `xfer_success len 13`. Later it was fetched as
`TR_NORMAL … s 0x00000600, c 0x410` (data, cycle 0), with
`usb_msd_data_in 1536/1024` → `xfer_success len 1024`.

Every logged short event in every cell had ED=1 and CC=13, and every actual
length was smaller than the requested length. Across all logged events (rate
limited per class) the counts were:

| Class | Count |
|---|---|
| 512-byte CSW, before reuse | 42 |
| 512-byte CSW, after reuse | 41 |
| 1536-byte data, before reuse | 36 |
| 1536-byte data, after reuse | 38 |

Each cell recorded four TRB addresses that carried a short packet both before
and after reuse.

The final outcome was `status=OK` with the independently computed FNV-1a
`1541a0a60f4c3b25` (LBA 1–2): 25 verified reads per cell, plus LBA 0
`70fefb7cf41b6d25`. The endpoint stayed Running, with no halt, fence or
recovery. The bounce page was reused under one arena. No arena was reallocated,
and DMA was released only after the tagged `Complete`.

### Matrix (`--short --runtime --takeover`)

| Firmware | 1 vCPU | 2 vCPU | 4 vCPU |
|---|---|---|---|
| SeaBIOS | PASS | PASS | PASS |
| OVMF | PASS | PASS | PASS (retry; see failures) |

All cells reached S5, and every fixture hash was unchanged.

### Data integrity of short or incomplete reads

A genuinely short data phase reports EDTLA < TD length. The bulk path copies
only `actual` bytes. `usb_msc::csw` then rejects `actual != expected` or a
non-zero residue as `Short` or `Status`, and `storage_ipc` publishes data only
for `OK`. This is covered by the existing hosted tests
`short_data_and_cbw_never_report_success` and
`short_scsi_read_and_sense_failure_do_not_publish_stale_bytes`.

A native Hi>Di attempt was made (`short-focus3`/`4`). The hook shrank the CDB to
1 block while keeping `dCBWDataTransferLength=1024`. QEMU 11.1.4 did **not**
produce a short packet. It returned 1536 bytes with CC=1, an overlength rather
than a short. The guest refused the read (`returned=0 status=Transport`, logged
`[USB-10A] overlength phase=1024 requested=1536 actual=1536`), and no data was
published. The next CBW then aborted QEMU itself
(`dev-storage.c:445: Assertion 'csw.residue == 0' failed`). The guest behaved
safely, but this is a QEMU limitation, so the Hi>Di case was removed from the
hook. A native genuinely short *data* phase that fails BOT validation remains
unobserved. The data-integrity status is therefore PARTIAL.

## Shutdown replay

The same archived ISO as 09E/09F was used: `target/hw-usb-08/ordinary-serial.iso`,
SHA-256 `b62a48f9dba2460d497acca7e409e8b66f50aaaac4133e80f9f54e4e85c97282`. It
ran on the archived QEMU 11.1.3 (`target/hw-usb-08/qemu`), the same tool used by
09A and 09C.

```sh
PATH="$PWD/target/hw-usb-08/qemu/usr/bin:$PATH" python3 tools/test_hw_input_01.py \
  target/hw-usb-08/ordinary-serial.iso --out target/hw-usb-10a/ordinary \
  --machine q35 --topology ordinary storage --cpus 1
```

The run printed `PASS 1 vCPU ordinary orderly shutdown` and
`PASS 1 vCPU storage orderly shutdown`, and the tool exited 0 on the first
attempt. Each guest logged in on F1 and typed `shutdown`. The tool required
QEMU to exit 0 within 45 s and the serial log to contain `[ACPI] Writing S5`.

* **Ordinary** (`1cpu-ordinary/serial.log`): line 1383
  `cmd: shutdown -> Requesting orderly shutdown`, then line 1387
  `[ACPI] Writing S5 0x2000 to PM1a_CNT 0x604`. There is no storage
  controller in this case.
* **Incumbent** (`1cpu-storage/serial.log`): the incumbent driver bound the
  disk (`[USB-MSC] registered USB-backed disk id=1 … blocks=131072`,
  `[VFS-C2J2A] … dma=0x10c0000 bytes=20480`). The shutdown sequence then
  logged:
  1. `before parent=1 status=Active … active_lease=true pending_blocks=0 transport_pending=false`;
  2. `synchronized lease=1`;
  3. `settled parent=1 lease=1 pending=0 mapping_users=0 retained_dma=20480`;
  4. `released lease=1`;
  5. `service settlement complete`;
  6. `pre-S5 parent=1 status=Vacant … unresolved=false retained_dma=20480 reclaimed_dma=0`;
  7. `settlement confirmed before ACPI S5`;
  8. `[ACPI] Writing S5`.

  Requests and leases were settled. The controller's DMA is **retained**
  (20480 bytes), not reclaimed, which is the established controller
  disposition.
* **Fixture:** the per-run copy `1cpu-storage/storage.img` is byte-identical
  (`cmp`) to the generated `superfloppy.img` (`d3224406…6ea0`) after shutdown.
  The generator reproduces the fixture with fresh timestamps, so its hash
  differs from 09E's `f62f2eb0…`. The same pre/post identity held in 09E.

The 09F result (QMP `system_powerdown`, no S5 within 60 s, killed) stays
recorded. This milestone did not investigate it. **QMP-POWERDOWN-LIMITATION
remains PARTIAL**: the native path works, and ACPI power-button delivery is a
separate, unexplained behaviour.

## Indeterminate-write contract

The change extends the existing types and adds no second lifecycle model.

* `sunlight-block/src/contract.rs` adds two enums and one function:
  * `Submission {NotSubmitted, PossiblySubmitted}`;
  * `MutationEnd {Completed, DeviceFailed, Unsupported, Unestablished}`;
  * `mutation_outcome(op, submission, end) -> (Completion, Durability)`, using
    the existing `Completion` and `Durability` types.

  Its rules:
  * Not submitted → `Unavailable` / `NotApplicable`, which is not an executed write.
  * Possibly submitted with no device status → `Uncertain` / `Uncertain`.
  * GOOD → `Completed` / `NotEstablished`. A GOOD status never establishes
    durability.
  * CHECK CONDITION → `Failed`, or `Unsupported` for ILLEGAL REQUEST /
    INVALID OPCODE.
* `sunlight-block/src/usb_msc.rs` makes three changes:
  * `Bot::submit` returns the submission marker. `command` is unchanged and
    still never replays a command.
  * `Disk::mutate(Write|Flush)` classifies through `mutation_outcome` and takes
    the incarnation offline on any non-success.
  * `write_block` and `flush` map that result to `BlockError`: Uncertain stays
    `Uncertain`, a failed flush is `Failed` or `Unsupported`, and neither is ever
    `Ok`.

  `Disk` is used only by hosted tests. The runtime USB owner uses
  `ReadOnlyDisk`, which has no write CDB.
* `ipc/src/usb_storage.rs` adds the `INDETERMINATE = 17` STATUS label.
  `sunlightctl` prints `Indeterminate (write may have reached the medium; not
  retried)` and `TransportDisabled`.
* `services/sunlight-usb-mouse/src/request_outcome.rs` models a request as
  Queued → Dispatched → Terminal(label), with these rules:
  * A queued request can be cancelled, and is then never dispatched.
  * A late cancellation suppresses a read but leaves a write's outcome to the
    transport.
  * `finish` commits exactly once. Duplicates return the first label.
  * DMA settlement is a separate flag. Revocation returns `BUSY` until the
    request is no longer dispatched **and** its DMA has settled.
  * `retry_permitted` is false for every WRITE and FLUSH.
  * Data is published only for `Read` with `OK`.
* `storage_ipc::run_next` now derives the terminal read label and the
  data-publication decision through `Outcome`. This is the same production
  code that the tests exercise. Read labels are unchanged.
* The WRITE and FLUSH IPC entry points still return `TRANSPORT_DISABLED` after
  independent authorization. No writable transport is reachable.

## Hosted tests

```sh
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-ipc -p sunlight-sm -p sunlight-block -p sunlight-usb-mouse --lib
```

The run passed 179 + 3 + 78 + 50 = **310 tests** (296 previous + 14 new; 0 failed).

New tests in `sunlight-block` (`w10a_*`, six):

* rejected before submission;
* not-ready before submission (`Unavailable`, not uncertain);
* Timeout, Transport, Offline or Stall after submission (`Uncertain`), with
  the WRITE CDB sent exactly once and later writes refused;
* success yields `Completed` with durability not established;
* device failure and flush failure, unsupported flush, and flush timeout;
* read path unchanged.

New tests in `request_outcome` (eight):

* rejected or cancelled before submission;
* failure after possible submission (five error kinds × WRITE/FLUSH);
* fence and removal during a hypothetical write;
* late cancellation;
* duplicate completion and immutability;
* DMA settlement independence and Busy revocation;
* flush failure;
* read-only labels.

All 13 completion-identity tests from 09F and all retirement tests are
unchanged and pass.

## Native regression (current tree)

ISOs (SHA-256):

| ISO | Build | SHA-256 |
|---|---|---|
| `short.iso` | flags + `SUNLIGHT_USB_SHORT_TEST=1` | `4c2c88f906ff01f8b7fbd7ccb1bf47ff25fdd79e2f9771ed786031b56ed0eaea` |
| `regress.iso` | flags + `RETIREMENT_TEST=1 ACTIVE_TEST=1` | `beee512285a95583c6a706599bbc05b45dabfcf069e21158abdafb144f13e6e9` |
| `plain.iso` | flags only | `da0c07b65c7984bd57d6a1e89a1d0b4a1c0bb277a50bee1a4021db1b5830c830` |

The flags are `SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_DIRECT_QEMU=1
SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1
SUNLIGHT_INPUT_DIAGNOSTICS=1`. ISOs were built with `SUNLIGHT_INPUT_CAPTURE=usb
SUNLIGHT_INPUT_CAPTURE_SERIAL=1`. The plain kernel ELF contains no `USB-10A`,
`USB-09F` or `USB-09E` string.

All regressions used the post-handoff hot-plug topology on SeaBIOS
(`target/hw-usb-10a/regress.log`, `retry.log`):

| Gate | Command | Result |
|---|---|---|
| Retirement pair ×3 | `--active retirement-pair --repeats 3` | PASS |
| Lifecycle (queued, exit, revoke, issuer) | `--active lifecycle` | PASS on retry |
| Timeout fence and quarantine | `--active fence` | PASS (`faulted=true`, arena not reallocated) |
| Scoped WRITE/FLUSH authorization, TransportDisabled, issuer loss | `--authority --future --issuer-loss` | PASS on retry: `future allow/denied/detach/protected/restart PASS`; three base hashes unchanged; S5 |
| Ordinary runtime, no test hooks | `plain.iso --runtime --lifecycle --publication`, 1 and 4 vCPU | PASS, S5, no fences |
| Live-ring identity and short packets | short matrix above | PASS |
| HID | `emit_dx=15` after the short workload in every short cell; publication run | PASS |
| Protected FAT | `test_vfs_protected_boot_poweroff.py` | PASS (poweroff + both closed images) |
| VFS guards | `audit_vfs_cutover.py --check` / `--no-growth` | 0 / 0 |

Every `media-hashes.json` (16 guests) and `fixture-hashes.json` matched
(`feb47c8a…ecffa`; `other` `cd1f9931…`; `protected` `48251313…`). Every traced
CDB across all `target/hw-usb-10a` traces was in {00, 12, 1a, 25, 28}. **No
WRITE (2a) or SYNCHRONIZE CACHE (35) ran.**

## First-attempt failures (preserved)

| Attempt | Cause | Disposition |
|---|---|---|
| `short-focus` | Harness: only the first six short events were logged, so the post-wrap 1536 class was never classified. | Logging made per-class; guest behaviour was correct. |
| `short-focus3`, `short-focus4` | Hi>Di hook: QEMU returned an overlength CC=1 rather than a short packet, then aborted on an assertion (above). | Hook removed; the guest correctly refused the read with no data. |
| `short-ovmf/4cpu` | Harness typed a garbled command (`sunlightctl usb vfy 1210a64c3b25`) under host TCG load. | `short-ovmf-retry/4cpu` PASS. |
| Background OVMF chain | Killed with the parent shell before starting. | Relaunched under `setsid`. |
| `r-lifecycle`, `r-authority` | `[TTY-IPC] shell cap lookup failed` before any USB case. This is the same unexplained 09E/09F failure. | Both retries PASS. |

All historical 09A–09F harness and TTY failures remain recorded in their
reports.

## Changed files

* `services/sunlight-usb-mouse/src/usb_mouse/storage.rs`: the opt-in
  `ShortProbe`, `short_arm` and `short_report` (TD length only; raw-field and
  endpoint-context evidence).
* `services/sunlight-usb-mouse/src/usb_mouse.rs`: probe field under
  `usb_short_test`.
* `services/sunlight-usb-mouse/Cargo.toml`, `kernel/build.rs`: the
  `usb_short_test` feature and `SUNLIGHT_USB_SHORT_TEST`.
* `services/sunlight-usb-mouse/src/request_outcome.rs` (new) and `lib.rs`:
  request outcome model and tests.
* `services/sunlight-usb-mouse/src/storage_ipc.rs`: read terminal and
  publication through `Outcome`.
* `sunlight-block/src/contract.rs`: `Submission`, `MutationEnd`,
  `mutation_outcome`.
* `sunlight-block/src/usb_msc.rs`: `Bot::submit`, `Disk::mutate`, write and
  flush mapping, and tests.
* `ipc/src/usb_storage.rs`: `INDETERMINATE`.
* `services/sunlightctl/src/usb_storage.rs`: status names.
* `tools/test_hw_usb_06.py`: `--short` and `short_case`.
* This report.

## Independent statuses

| Gate | Status | Boundary |
|---|---|---|
| GENUINE-NATIVE-SHORT-PACKET | PASS | Real CC 13, ED=1 Transfer Events from emulated usb-storage on the bulk-IN ring; six cells. QEMU only. |
| SHORT-PACKET-BEFORE-WRAP | PASS | CSW and 1024-of-1536 data shorts with `ring_reused=false`. |
| SHORT-PACKET-AFTER-WRAP | PASS | The same TRB addresses reused on one live ring (cycle 1 → 0), each completing exactly once with its own tag. |
| SHORT-TRANSFER-DATA-INTEGRITY | PARTIAL | Correct EDTLA length and verified data for all short completions. A genuinely short *data* phase failing BOT validation was not natively observed (QEMU Hi>Di produced an overlength and then an emulator assertion); covered by hosted tests only. |
| SHORT-TRANSFER-DMA-SAFETY | PASS | DMA released only after tagged Complete; no arena reallocation; no fence. Physical settlement NOT_RUN. |
| ORDINARY-SHUTDOWN-REPLAY | PASS | Archived ISO, native `shutdown`, ACPI S5, QEMU exit 0. |
| INCUMBENT-SHUTDOWN-REPLAY | PASS | Request and lease settlement, retained DMA (20480 bytes), S5, exit 0; image unchanged. |
| QMP-POWERDOWN-LIMITATION | PARTIAL | 09F QMP `system_powerdown` failure unchanged and uninvestigated. |
| INDETERMINATE-WRITE-CONTRACT | PASS | `mutation_outcome` and `request_outcome`; hosted only. |
| INDETERMINATE-OUTCOME-PROPAGATION | PARTIAL | Propagates through `BlockDevice` (`Uncertain`), the IPC label (`INDETERMINATE`) and CLI naming; the native WRITE dispatch is still TransportDisabled, so no live request has carried the label. |
| NO-AUTOMATIC-WRITE-RETRY | PASS | `Bot` never replays a command; the WRITE CDB is sent once in hosted tests; `retry_permitted` is false for WRITE and FLUSH. |
| FLUSH-FAILURE-CONTRACT | PASS | Failed → `Failed`/SCSI, unsupported → `Unsupported`, no status → Uncertain; GOOD → `NotEstablished` durability. Hosted only. |
| COMPLETION-IDENTITY-REGRESSION | PASS | All 09F hosted tests and native retirement pair, fence and short-on-reused-address. |
| BLOCK-AUTHORIZATION-REGRESSION | PASS | Scoped WRITE/FLUSH authorization still returns TransportDisabled (retry after TTY failure). |
| FIXTURE-INTEGRITY | PASS | All hashes unchanged; CDBs in {00, 12, 1a, 25, 28}. |
| VFS-OWNERSHIP-GUARDS | PASS | 0 / 0. |
| HW-USB-10B-QEMU-WRITE-READINESS | PASS (admission) | See below. |
| PRODUCTION-WRITE-READINESS | BLOCKED | See below. |
| PHYSICAL-WRITE-READINESS | BLOCKED | See below. |

## HW-USB-10B admission decision

**Admitted:** one opt-in writable experiment on disposable QEMU media.

| Required gate | Evidence |
|---|---|
| Independent WRITE and FLUSH authorization | 09E scope, plus this milestone's authority retry. |
| Authenticated disposable-medium provisioning | `future allow/denied/protected` with a fw_cfg host record and serial binding. |
| Cancellation and removal lifecycle safety | 09C/09E, plus this milestone's lifecycle and retirement pair. |
| Live-ring completion identity | 09F, plus genuine short packets at reused addresses. |
| Genuine short-packet safety | This milestone. |
| Verified ordinary and incumbent shutdown | This milestone. |
| Explicit indeterminate outcome | This milestone. |
| No automatic retry | This milestone. |
| DMA retention and quarantine | 09E/09F plus fence regression. |
| Controller fencing | 09F plus fence regression. |

These conditions are binding for 10B:

* Only an emulator-backed, freshly created disposable image or overlay, behind
  the existing serial-bound provisioning record. The protected and denied
  fixtures stay ineligible.
* Opt-in build flag; absent from ordinary builds.
* Every non-GOOD WRITE or FLUSH reports `INDETERMINATE`, `SCSI` or
  `UNSUPPORTED` and is never resubmitted.
* A fence keeps the arena quarantined.
* The host verifies the image independently after a guest S5.

The Hi>Di data-integrity gap does not block 10B. It concerns reads, and it
fails closed in code and in hosted tests.

**Production writable storage: BLOCKED.** Writable transport remains disabled,
and durability is not established by any path. Further gaps:

* The QMP power-button path is unexplained.
* The HID reused-address handling is non-fencing.
* Retired-ring pool reclamation and replacement-owner admission are deferred.
* The `INDETERMINATE` label has never been carried by a live request.

**Physical writable storage: BLOCKED.** Physical DMA settlement is NOT_RUN.
Endpoint-context halt confirmation and short-packet reporting have not been
observed on real controllers. A real controller may emit an ED=0 short at a
Normal TRB, which fences.

No commits or pushes were made.
