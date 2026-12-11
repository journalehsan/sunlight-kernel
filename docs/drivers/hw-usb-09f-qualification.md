# HW-USB-09F — Live transfer ring wraparound and completion identity

**A delayed Transfer Event can no longer be attributed to a different TD at
the same TRB address of a live, wrapped ring.** Success requires the TD's own
Event Data tag. A pointer-only (ED=0) event at a reused address fences the
controller, except for a pointer-only error that the controller's own
endpoint context confirms as a halt on the current TD in its current cycle.
QEMU reused the same bulk-IN TRB address on a live ring in every
configuration. Recorded old events were injected at the production decoder
and rejected. The new TD then completed exactly once with verified data. This
is guest-decoder injection with genuine QEMU completions. It is not
emulator-ring injection and it is not physical evidence.

## Baseline

The starting point was commit `f22b2417b` (09E), with
`target/hw-usb-09e/r3/ledger.json` and its report. The 09E report's existing
uncommitted 39-line addendum predates this work and was not edited. All 09E
evidence and limitations below are carried forward without being re-counted.

## Completion identity audit

Sources: QEMU **v11.1.4** `hw/usb/hcd-xhci.c`, SHA-256
`1f1c6e7ade52074ad57d397041456d36fab0f3438ad5812584904f5560e6075b`. It is
the same tagged source as 09E. The Intel PDF now returns HTTP 403 from this
host, and a Wayback fetch returned no PDF. This audit therefore relies on the
09E-verified copy (SHA-256
`9257ca24f34bff08e6020623f707c788ca0f0df657aa713309ff489a68b1731e`), not a
fresh download. Its citations are xHCI 1.2: §4.11.3.1 (Transfer Events),
§4.11.5.2 (Event Data TRB), §6.4.2.1 (Transfer Event TRB, ED, EDTLA),
§4.10.2 (error and halt), §4.6.8–4.6.10 (Reset Endpoint, Stop Endpoint,
Set TR Dequeue Pointer).

1. **Event Data termination.** Every transfer TD the USB owner builds ends
   in `XhciMouse::event_data(tag)` (Event Data TRB, IOC). This covers EP0
   IN/no-data/LED (`usb_mouse.rs` `control_*`, `set_keyboard_leds`), HID
   interrupt (`submit_interrupt`) and bulk (`storage.rs`
   `StorageTransport::bulk`). No earlier TRB sets IOC. Bulk and interrupt
   Normal TRBs set ISP (bit 2). QEMU `xhci_xfer_report` reports a short
   packet only at a TRB with IOC, or with ISP **and** a short packet. A
   short bulk Normal TRB can therefore produce an ED=0 Short Packet event.
   This is why ED=0 Short Packet is treated as ambiguous rather than
   assumed impossible.
2. **Tag required.** All success paths require the tag:
   `tagged_transfer_matches` checks type 32, ED=1, non-zero 64-bit
   parameter, slot, endpoint, and the exact outstanding tag. Tags come from
   `TransferTags`, which is monotonic, starts at 1, never reissues zero, and
   fences on exhaustion instead of wrapping.
3. **Raw addresses accepted (before 09F).** Three paths accepted raw
   addresses: `wait_tagged` (EP0), `StorageTransport::bulk`, and
   `Device::receive_completion` (HID). Each accepted an ED=0 *error* event
   whose pointer equalled a TRB of the current TD.
4. **ED=0 events.** In QEMU, errors (`xfer->status != CC_SUCCESS && left ==
   0` reports at the failing TRB, then `xhci_stall_ep`), Stopped (from
   `xhci_ep_nuke_one_xfer` on Stop Endpoint) and an ISP short packet can
   arrive with ED cleared. Per §4.11.5.2, real controllers may also report
   Stopped, Stopped – Length Invalid, Stopped – Short Packet and errors on
   non-Event-Data TRBs.
5. **Success.** Only ED=1 Success or Short Packet carrying the outstanding
   tag can establish successful completion. The length comes from EDTLA
   (`event_data_length`), never from a residual.
6. **Error or recovery only.** Stall, USB Transaction, Data Buffer, Babble
   and other non-success codes establish only an error or recovery
   condition. Stopped, Stopped Length Invalid and Stopped Short Packet occur
   only while a stop is in progress.
7. **Unsafe branch.** The remaining unsafe production branch was in
   `StorageTransport::bulk` and `wait_tagged`. Untagged success was never
   accepted. However, an ED=0 *error* was accepted whenever the TD's ring
   was not yet `reused`, and fenced whenever it was. That had two
   consequences. First, an ED=0 Short Packet at a reused address, and
   Stopped Length Invalid/Short Packet events, were treated as
   non-errors and silently skipped. They were not fenced. Second, every
   genuine stall on a wrapped live ring fenced the whole controller, so
   ordinary BOT stall recovery broke once the ring had wrapped. The
   `is_error_completion` helper also classified codes 27 and 28 as errors.
   A delayed stop event would therefore have been taken as a terminal
   error for a new TD.

The Command Ring has no equivalent dependency. Its completions match by
command TRB address plus target slot, with one command outstanding at a
time. `command()` fences once the 128-entry ring would wrap (`reused`), so
command addresses are never reused within a controller lifetime.

## Contract and repair

The production correlation now lives in
`services/sunlight-usb-mouse/src/xhci_event.rs`:

* `classify(control, parameter, status, &Outstanding)` returns:
  * `Complete{code,length}`: tagged Success or Short Packet; the length is EDTLA.
  * `Failed{code}`: a tagged error, or an ED=0 error on a ring that has not wrapped.
  * `Ignore`: an unrelated event, an old or wrong tag, wrong slot/endpoint, or any Stopped code.
  * `Fence`: an ED=0 Success or Short Packet at a current TD address.
  * `Unconfirmed{code}`: an ED=0 error at a reused address.
* `halt_confirms(state, dequeue, td, cycle)` accepts an `Unconfirmed` error
  only if the output Endpoint Context, written by the controller, shows
  Halted with a TR Dequeue Pointer inside this TD and a DCS equal to the
  cycle this TD was published with. Two facts make this safe. An earlier TD
  at the same address was dequeued past. The driver also resets every halt
  before submitting again, so a stale event cannot coincide with a live
  halt on these TRBs in this pass.
* `XhciMouse::correlate` (`usb_mouse.rs`) applies `halt_confirms` with a
  bounded 50 ms re-read. QEMU writes the event before the Halted context
  (`xhci_xfer_report` then `xhci_stall_ep`). An unconfirmed result fences.
  `trb_cycle` reads the cycle the producer published.
* `StorageTransport::bulk` and `wait_tagged` both use `correlate`. On
  `Fence`, `controller.faulted` is set. Faulting withdraws logical service,
  refuses admission (`present()` → Offline), and quarantines all three
  device slices and the arena, as already established. DMA is released only
  by a `Complete` or attributable `Failed` result. The redundant
  residual-length branch was removed from bulk.
* The Event Ring cycle bit is not used as identity. The tag is not
  reconstructed from TRB memory. Ring size, retired-bank policy and BOT
  logic are unchanged. `Bot::command` still never replays a failed command,
  so an ambiguous or fenced outcome cannot become a retried write.
* **Not changed:** the HID `receive_completion` path. Its ED=0 error is
  ignored on a reused ring rather than fenced. That path cannot complete
  storage, owns no storage DMA, and cannot produce success without the tag.
  It is recorded as a residual HID-only limitation.

Opt-in qualification hook: the `usb_wrap_test` feature, enabled by
`SUNLIGHT_USB_WRAP_TEST=1` through `kernel/build.rs`. It is absent from
ordinary builds and reachable through no IPC. The hook records the first
genuine 1024-byte bulk-IN completion. When the live ring later submits a
new 1024-byte IN TD at that address, it feeds events to `correlate` before
the first real event:

* The default class feeds four events: the recorded old tagged event, a
  tagged Short Packet with the old tag, ED=0 Stopped, and ED=0 Stopped
  Length Invalid.
* The `SUNLIGHT_USB_WRAP_CLASS={success,short,error,buffer}` classes feed
  one ED=0 event with CC 1, 13, 4 or 2.

The default build also issues one bulk IN while QEMU is in the CBW state.
QEMU genuinely STALLs that request at a reused live-ring address. This
exercises real halt confirmation and ordinary clear-halt recovery.

## Hosted adversarial tests

`xhci_event::tests` adds 13 tests driven only by `classify`/`halt_confirms`.
Each test carries a DMA page, an immutable terminal outcome and a
reclamation guard. The cases are:

* valid tag, with EDTLA length;
* wrong tag, old tag, wrong slot or endpoint;
* duplicate tagged completion;
* delayed untagged success or short packet, wrapped or not;
* untagged stall, transaction, or buffer error without a halt witness, with
  a mismatched DCS, or with a dequeue elsewhere;
* legitimate stall confirmed by the context, and a stall on a fresh ring;
* legitimate short packet;
* all three Stopped codes;
* completion after cancellation, and completion after a fence;
* tagged error;
* sequence exhaustion;
* 512 traversals of a 31-slot ring, replaying every recent old tag before
  each new TD.

No old event modified a replacement or released its DMA.

`cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-ipc -p sunlight-sm -p sunlight-block -p sunlight-usb-mouse --lib`
ran 72 + 179 + 3 + 42 = **296 passed** (283 previous + 13 new).

## Focused native live-wrap (`target/hw-usb-09f/focus-b/1cpu`)

Configuration: stock SeaBIOS, Q35/TCG, 1 vCPU, with post-handoff hot-plug
of a read-only NBD-free raw fixture at `x-iops-read=200`. The guest uses
the authenticated runtime client `sunlightctl usb verify`. Each invocation
is a fresh independently issued read-only grant.

| Field | Value |
|---|---|
| Recorded TD | slot 3, EP 3 (bulk IN), TRB `0x10c72c0`, tag `0xba`, cycle 1, bounce `0x10c7a00` |
| Raw event (param/status/control) | `0xba / 0x01000400 / 0x03038004` (ED=1, CC=1, EDTLA=1024) |
| Reuse | same TRB `0x10c72c0`, new tag `0x28e`, cycle 0, `ring_reused=true`, same bounce page |
| QEMU evidence | `usb_xhci_fetch_trb addr 0x10c72c0, TR_NORMAL, p 0x10c7a00, s 0x400` fetched 3× on one ring (no reconnect) |
| Injected → disposition | old tagged success `Ignore`; old tagged short `Ignore`; ED=0 `0x10c72c0/0x1a000400` Stopped `Ignore`; ED=0 `0x1b000400` Stopped LI `Ignore` |
| Genuine | `0x28e/0x01000400/0x03038005` → `Complete{1,1024}` exactly once |
| Data | 45 client reads with independent FNV-1a `1541a0a60f4c3b25` (LBA 1–2), recomputed by the host from the fixture |
| Genuine stall | QEMU `xfer_error ret -3`, `running -> halted`; guest event ptr `0x10c7300` (a reused address), context state 2, dequeue `0x10c7300`, DCS 0 → `confirmed=true`, `Err(Stall)`; Reset EP + Set Dequeue → `halted -> stopped`; reads continued |
| HID | mouse `emit_dx=15` and keyboard after recovery |
| Shutdown | guest S5 |

The first focused attempt (`focus-a`) failed in the harness. It expected
`339f9cbf8622f125`, which is the hash of LBA 0–1. The guest correctly
returned `1541a0a60f4c3b25` for LBA 1–2. The harness now computes the
expected hash from the fixture.

## Ambiguous pointer events (`amb3-*/1cpu`, SeaBIOS)

For each class the guest injected an ED=0 event at reused TRB `0x10c72c0`
while tag `0x28e` was outstanding. The events were Success `0x01000400`,
Short Packet `0x0d000400`, Transaction Error `0x04000400` and Data Buffer
Error `0x02000400`. Each classification was `Fence`, followed by
`[USB-R3] ambiguous bulk completion after ring reuse; controller fenced`.
The request terminated `status=Transport returned=0`, not success. No
genuine completion was accepted afterwards. Both HIDs detached as part of
the controller fence. QEMU fetched no further TR_NORMAL. No new arena was
allocated, so the DMA stayed quarantined. A replacement read is deliberately
not required after the fence. These guests end by harness termination, not
S5.

Failed attempts (preserved):

* `amb-*` (all four): the harness misread TTY echoes of earlier successes
  printed after the reuse line.
* `amb2-success`, `amb2-short`: the harness waited for a post-fence client
  exit that a fenced owner does not produce in time.
* `amb2-error` and `amb2-buffer` were killed mid-run while the check was
  corrected.

The guest behaviour was correct in every inspected log.

## Native matrix

ISOs (`target/hw-usb-09f/iso.sha256`):

| ISO | SHA-256 prefix |
|---|---|
| default | `4e343a52…` |
| success | `baab527c…` |
| short | `3d1eb22e…` |
| error | `8940aff7…` |
| buffer | `9422959f…` |
| regress | `4c516dda…` |
| plain | `ebed5d6e…` |

Each cell has one confirmed wrap with actual reuse of the recorded address.

| Firmware/CPUs | Default: reads, injected/rejected, genuine stall, S5 | ED=0 success: fence | ED=0 error: fence | Reused TRB |
|---|---|---|---|---|
| SeaBIOS/1 | 45, 4/4, confirmed+recovered, S5 | PASS | PASS (retry) | `0x10c72c0` |
| SeaBIOS/2 | 45, 4/4, confirmed+recovered, S5 | PASS | PASS | `0x10cb2c0` |
| SeaBIOS/4 | 45, 4/4, confirmed+recovered, S5 | PASS | PASS | `0x10cb2c0` |
| OVMF/1 | 45, 4/4, confirmed+recovered, S5 | PASS | PASS | `0x116b2c0` |
| OVMF/2 | 45, 4/4, confirmed+recovered, S5 | PASS | PASS | `0x116b2c0` |
| OVMF/4 | 45, 4/4, confirmed+recovered, S5 | PASS | PASS | `0x116b2c0` |

Totals:

| Measure | Count |
|---|---|
| Confirmed wraps with reuse of the recorded address | 6 (default) + 12 (fence cells) + 4 (focused ambiguous) = 22 |
| Default reads | 270 |
| Injected events | 24 default (all `Ignore`) + 16 single-class (all `Fence`) |
| Genuine reused-address stalls | 6 confirmed and recovered |
| Fences | 16, all deliberate |
| False completions | 0 |

Every tagged duplicate was rejected. Old tags were `0xba` in every cell and
new tags were `0x28e`. The tag values are deterministic per scenario. The
addresses differ only by the arena placement chosen by the firmware and
CPU count.

One failed attempt is excluded: `matrix-sea-error/1cpu` logged
`[TTY-IPC] shell cap lookup failed` before any USB case ran. This is the
unrelated, still-unexplained 09E failure. `matrix-sea-error-retry/1cpu`
passed.

Every closed fixture hash matched
(`feb47c8a8a2c0fb94812b82a1993ed70767c03a51342cb7e077db407820ecffa`). Every
traced CDB was in {00, 12, 1a, 25, 28}. No WRITE or SYNCHRONIZE CACHE ran.

## Regression

All regressions used `target/hw-usb-09f/regress.iso`, built with the 09E
retirement and active flags on the current tree, on SeaBIOS/1:

* `--active retirement-pair --repeats 3` passed. The 09E audit reported
  3 cancels and 3 retirements with stale rejection, 36 allowlisted CDBs and
  no incomplete attempts.
* `--active lifecycle` (queued, exit, revoke, issuer) passed.
* `--active fence` (timeout quarantine) passed.
* `--authority --future --issuer-loss` passed. It covers scoped WRITE/FLUSH
  authorization with TransportDisabled, the protected and denied fixtures,
  closed hashes and empty overlays, and S5.
* Ordinary build (`plain.iso`, no test hooks), `--runtime --lifecycle
  --publication`, SeaBIOS 1 and 4 vCPU, passed. This covers reads, invalid
  ranges, cancellation, overlap of HID with a pending TD, removal mid-stress,
  fresh authorization after reconnect, parallel clients, and S5. There were
  zero ambiguity fences and no `USB-09F` lines.
* Protected FAT (`tools/test_vfs_protected_boot_poweroff.py
  target/hw-usb-07/protected-fat.elf target/hw-usb-09f/protected-fat`)
  passed: guest poweroff and both closed-image checks.
* The archived ordinary and incumbent-storage images were replayed from the
  09E command lines (`target/hw-usb-09f/ordinary`). Both reached the
  desktop, but neither produced S5 on QMP `system_powerdown` within 60 s
  and both were killed. The 09E run used a guest-typed shutdown, which this
  replay did not reproduce. The result is **PARTIAL**: no defect was
  observed, and S5 was not shown.
* VFS guards: `audit_vfs_cutover.py --check` reported 0 and `--no-growth`
  reported 0.

## Changed files

* `services/sunlight-usb-mouse/src/xhci_event.rs`: `Outstanding`,
  `Disposition`, `classify`, `halt_confirms`, stop codes 27/28, CC
  constants, tests.
* `services/sunlight-usb-mouse/src/usb_mouse.rs`: `wait_tagged` uses
  `correlate`; adds `trb_cycle` and `correlate`; wrap probe state.
* `services/sunlight-usb-mouse/src/usb_mouse/storage.rs`: bulk uses
  `correlate`, uses EDTLA only, logs fences with raw fields; opt-in
  `WrapProbe`.
* `services/sunlight-usb-mouse/Cargo.toml`: `usb_wrap_test` feature.
* `kernel/build.rs`: `SUNLIGHT_USB_WRAP_TEST` and `SUNLIGHT_USB_WRAP_CLASS`.
* `tools/test_hw_usb_06.py`: `--wrap {default,success,short,error,buffer}`.
* This report.

## Reproduction

```sh
D=target/hw-usb-09f; SEA=/usr/share/qemu/bios-256k.bin
OVMF=target/hw-usb-08/ovmf-pkg/usr/share/edk2/x64/OVMF.4m.fd
F="SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_INPUT_DIAGNOSTICS=1"
env $F SUNLIGHT_USB_WRAP_TEST=1 [SUNLIGHT_USB_WRAP_CLASS=success|short|error|buffer] cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 bash tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel $D/<class>.iso
python3 tools/test_hw_usb_06.py $D/default.iso $D/matrix-sea --wrap default --runtime --takeover --cpus 1 2 4 --firmware $SEA
python3 tools/test_hw_usb_06.py $D/error.iso $D/matrix-ovmf-error --wrap error --runtime --takeover --cpus 1 2 4 --firmware $OVMF
```

## Independent gates

| Gate | Status | Boundary |
|---|---|---|
| COMPLETION-IDENTITY-AUDIT | PASS | All TD builders, waiters, ED=0 classes and Command Ring reviewed against QEMU 11.1.4 source and the 09E-hashed spec (not re-downloaded: HTTP 403). |
| EVENT-DATA-TAG-ENFORCEMENT | PASS | Success only by ED=1, exact 64-bit tag, slot, endpoint; EDTLA length; monotonic non-wrapping tags. |
| UNTAGGED-EVENT-SAFETY | PASS | ED=0 success/short fences; ED=0 error at reused address fences unless context confirms halt on current TD and cycle; Stopped never completes. HID path ignores (not fences) reused-address errors. |
| SHORT-PACKET-REGRESSION | PARTIAL | Hosted tagged short packet and ED=0 short fence; native ED=0 short fence. No genuine native short bulk transfer occurred in this workload. |
| ENDPOINT-ERROR-RECOVERY | PASS | Six genuine QEMU stalls at reused live-ring addresses confirmed via endpoint context and recovered by clear-halt; reads continued. |
| LIVE-RING-WRAPAROUND | PASS | All six configurations, same ring, no reconnect. |
| ACTUAL-LIVE-TRB-ADDRESS-REUSE | PASS | QEMU fetch trace of the same TRB address and bounce page ≥2× on one live ring in 22 runs. |
| DELAYED-TAGGED-DUPLICATE-REJECTION | PASS | 12 old-tag injections (success and short) rejected; exactly one genuine completion. |
| AMBIGUOUS-POINTER-EVENT-FENCING | PASS | CC 1/13/4/2 at reused address fenced; no completion, no admission, DMA retained. |
| DMA-LIFETIME-PRESERVATION | PASS | Fenced arenas never reallocated or refetched; hosted reclamation guard. No physical free. |
| NATIVE-DECODER-INJECTION | PASS | Level 2: guest-side injection into production `correlate`. |
| EMULATOR-EVENT-INJECTION | NOT_RUN | QEMU 11.1.4 has no Transfer Event injector (Force Event is unimplemented → TRB Error; no QMP/HMP hook); building a patched QEMU was out of scope. |
| NATIVE-FIRMWARE-CPU-MATRIX | PASS | SeaBIOS and OVMF × 1/2/4, default and two fence classes; one TTY-lookup attempt excluded and retried. |
| ORDINARY-GUEST-SHUTDOWN | PARTIAL | S5 in all non-fenced wrap cells, regressions, plain runtime and protected FAT; archived ordinary/incumbent replay reached desktop but did not show S5 via ACPI powerdown. Fenced cells end by harness. |
| RETIREMENT-REGRESSION | PASS | 3 cancel + 3 retirement with stale rejection; lifecycle, fence, authority, reconnect authorization. |
| FIXTURE-INTEGRITY | PASS | All closed hashes unchanged; read-only CDB allowlist; no WRITE/SYNC CACHE. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict 0, no-growth 0. |
| PHYSICAL-DMA-SETTLEMENT | NOT_RUN | No physical platform. |
| HW-USB-10-QEMU-WRITE-READINESS | PARTIAL | See below. |

## HW-USB-10 admission

**Closed for the bulk storage path on QEMU:**

* Success requires an unambiguous tag.
* Live-ring address reuse is safe.
* Pointer-only ambiguity fails closed with DMA retained.
* Legitimate stall recovery works on wrapped rings.
* Command Ring completions carry no equivalent reuse dependency, because
  the ring fences before it wraps.
* Cancellation, retirement and authorization regressions pass.

**A. Opt-in disposable-media QEMU write experiment.** No completion-identity
blocker remains. Admission still needs four things:

* a WRITE/FLUSH transport implementation, which is currently
  TransportDisabled;
* a rule that any Fence, Transport or Timeout outcome on a write is
  reported as *indeterminate* and is never retried, which `Bot::command`
  already enforces;
* the ordinary/incumbent shutdown regression shown with S5;
* a genuine native short-packet completion.

The status is therefore PARTIAL rather than PASS.

**B. Ordinary production writable storage.** BLOCKED. The reconnect budget
is finite, transport is disabled, no durability or flush path is qualified,
emulator-ring injection was not run, and the HID path's reused-address
handling is a non-fence path.

**C. Physical hardware.** BLOCKED. There is no physical DMA settlement, and
the endpoint-context halt confirmation has not been observed on real
controllers, whose event/context ordering may differ. On such controllers
the confirmation path fails closed (fence) and does not misattribute.

No commits or pushes were made.
