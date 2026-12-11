# HW-USB-09E — xHCI resource retirement

**The native replacement read passed with a reused slot, endpoint and bounce
page. Its transfer ring had a different address.** Ring 3 rejected a synthetic
success event for the disconnected transfer at the bulk completion decoder.
This is not an emulator-generated stale event, a physical DMA test, or proof
that pointer-only completions can distinguish identical addresses.

## Audit and contract

The normal direct route is the authenticated USB owner → Ring 3 controller
poller → device context and producer ring → doorbell. The separate storage
manager issues authority; the provider authenticates the caller, admits a
request, and serializes BOT/SCSI operations. USB data lands in an arena page;
only a successful correlated transfer with a checked length is copied to the
request. A retained IPC result is a separate software allocation.

* `usb_mouse.rs::{enumerate_device,poll_device}`: Enable Slot assigns a
  controller slot; a checked monotonically increasing connection generation
  identifies each binding attempt. Endpoint IDs are derived from USB endpoint
  addresses. Contexts and initial transfer rings used fixed offsets in each
  of three device slices. Rebuilding a Device previously reset all enqueue
  positions to zero at the same addresses.
* `push_ring_raw` publishes a TRB with the producer cycle bit last. Fifteen
  entries plus a Link TRB form a ring. The cycle bit establishes queue
  ownership; it is not returned as a TD generation. `pop_event` first checks
  the **event** cycle, then acquires fields, returns ERDP credit and dispatches
  HID events. Synchronous EP0 and bulk waiters also examine the consumed event.
* Hardware supplies event type, slot, endpoint, completion code, residual
  length and (ED clear) descriptor address. It does not supply the request
  ID, client identity, grant, connection generation, owner generation, bounce
  page identity or ring allocation generation. Command completions identify
  the command by address; targeted commands now also require the target slot.
  Only one command is submitted at a time. Command timeout fences; a timed-out
  command cannot be followed by command-ring reuse.
* The bulk bounce page is shared between sequential CBW/data/CSW transfers
  in one device slice. Cancellation sets an immutable terminal outcome;
  active RELEASE is Busy. Neither cancellation nor a disconnect return settles
  DMA. Result retirement releases software bookkeeping, never PMM frames.
* In xHCI Requirements Specification **rev. 1.2, May 2019**, §§4.6.4,
  4.6.8–9, 6.4.2.1–2, Disable Slot requires stopped or idle endpoints and
  prior event receipt. The prior post-disable drain alone was insufficient.
  A Stop Endpoint transfer event, when generated, precedes command completion
  on our single interrupter. Successful Disable Slot terminates slot activity
  and releases controller references to slot structures. This driver uses
  neither streams nor multiple interrupters.
* QEMU **v11.1.4** `hw/usb/hcd-xhci.c`: `xhci_stop_ep` calls
  `xhci_ep_nuke_xfers` with CC_STOPPED and marks the endpoint stopped.
  `xhci_ep_nuke_one_xfer` cancels and unmaps a running asynchronous packet.
  `xhci_disable_slot` disables each endpoint before clearing the slot;
  `xhci_disable_ep` cancels without requesting another transfer report.
  `xhci_xfer_report` encodes a normal TRB's address or an Event Data TRB's
  parameter. The installed trace events observe fetch/stop/disable/packet
  state; the NBD gate controls data replies. Neither is an arbitrary xHCI
  event injector.

The new retirement order in Ring 3 is: withdraw logical service; read every
endpoint state in the output context; Stop running endpoints, Reset halted
endpoints to stopped, skip disabled/stopped endpoints, and fail closed on any
other state. Consume each command's success before the next command. Consume
Disable Slot success, reserve distinct addresses for the next binding, drain
delivered events, clear DCBAA, then permit context and bounce-page reinitialization.
New submissions require a live binding. Command/EP0/bulk timeout, uncertain
endpoint state, failed retirement command or retirement capacity exhaustion
fences the owner; disconnected hardware is never presumed settled by elapsed
time. Startup halt/reset is not an operational reclamation or handoff path.

The kernel's unchanged 16-page USB limit bounds the retained allocation:
13 original pages, then three pages split into twelve 1-KiB replacement
banks. Each bank contains four distinct 256-byte rings. The monotonic allocator
has no release or wrap operation. Once a slot has been disabled its old bank
cannot be published for another binding in this controller lifetime.
Exhaustion fences even if Disable Slot succeeded. The whole allocation,
including unused and retired banks, remains pinned by the direct grant.
There is no physical free, replacement owner, unrestricted mapping or IOMMU
claim. Ordinary HID endpoint recovery and cyclic reuse of entries within a
still-live ring are distinct from replacing a retired device's ring. An
arbitrary delayed duplicate after wrap within that live ring has no hardware
discriminator. The retired-bank result does not close this stronger invariant.

## Focused native run

`target/hw-usb-09e/focus/1cpu`, stock SeaBIOS, Q35/TCG, one controller,
two HIDs, post-handoff read-only NBD attachment. The retained owner was
generation 1, arena base 0x10bf000, 16 pages. Client (42,91), grant 3,
request 4, connection 3: slot 3, endpoint 3, TD 0x10ca4e0, bounce
0x10cb000. Journal 3 withheld 1024 bytes at offset 512; 4 joined the fetched
descriptor to async QEMU packet 0x7f7fe02fb020. HID acknowledgments occurred
before removal. Journal 6 sent device_del, 7 witnessed SCSI cancellation,
8 released the backend, 9 received the QMP reply. The provider published one
Offline outcome. EPs 1, 3 and 4 settled and the slot was disabled.

The same client rejected the disconnected grant and used fresh grant 5 for
request 6 on connection 6. The opt-in probe reconstructs a success event from
the recorded old slot, endpoint and actual submitted address. Once a new
1024-byte IN TD is submitted, it feeds that record to the normal bulk
matcher, before popping a real event. No host IPC or arbitrary guest injection
interface exists. Journal 11 joined the decoder rejection to **new** TD
0x10ccab0 and the same QEMU-observed **data** address 0x10cb000. Exactly one
matching genuine completion followed. The client independently checked all
1024 bytes via FNV-1a 339f9cbf8622f125. Journal 13 passed. Event injection
does not perform DMA. The real controller stop/disable and genuine replacement
read are separate evidence.

## Reproduction

Changed for 09E: `kernel/build.rs`, `services/sunlight-usb-mouse/Cargo.toml`,
its `src/{xhci_event.rs,usb_mouse.rs,usb_mouse/storage.rs}`,
`tools/test_hw_usb_06.py` and this report. Other dirty files predate this work.
ISO SHA-256: 523d68f2bfc26ce2f26d1fed20104bb3ce72c4f3962fee3dfb96f507f27d8172.

```sh
D=target/hw-usb-09e
SEA=/usr/share/qemu/bios-256k.bin
OVMF=target/hw-usb-08/ovmf-pkg/usr/share/edk2/x64/OVMF.4m.fd
SUNLIGHT_USB_RETIREMENT_TEST=1 SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_ACTIVE_TEST=1 SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 bash tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel "$D/test.iso"
python3 tools/test_hw_usb_06.py "$D/test.iso" "$D/new-focus" --active retirement --runtime --takeover --cpus 1 --firmware "$SEA"
# Repeat with the other firmware and a fresh output directory:
python3 tools/test_hw_usb_06.py "$D/test.iso" "$D/new-stress" --active retirement-pair --repeats 5 --guests 10 --runtime --takeover --cpus 1 2 4 --firmware "$OVMF"
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-ipc -p sunlight-sm -p sunlight-block -p sunlight-usb-mouse --lib
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
```

Specification inspected: Intel PDF SHA-256
9257ca24f34bff08e6020623f707c788ca0f0df657aa713309ff489a68b1731e;
QEMU tagged source SHA-256
1f1c6e7ade52074ad57d397041456d36fab0f3438ad5812584904f5560e6075b.

## Independent gates

| Gate | Status | Evidence boundary |
|---|---|---|
| XHCI-RESOURCE-LIFETIME-AUDIT | PASS | Direct owner, single interrupter, one command waiter, three device slices; software and hardware identities distinguished above. |
| TRANSFER-RING-RETIREMENT | PASS | All enabled endpoints settled before disable; retired addresses withheld across bindings. |
| DMA-BUFFER-RETIREMENT | PASS | Logical bounce-page reuse after successful slot retirement on QEMU. No physical free. |
| HARDWARE-SETTLEMENT | PASS | QEMU stopped endpoints and disabled the slot; fence retains unresolved arena. |
| SAFE-SLOT-REUSE | PASS | Slot 3, different connections. |
| SAFE-ENDPOINT-REUSE | PASS | EP 3, different ring and authenticated request. |
| SAFE-TRB-ADDRESS-REUSE | BLOCKED | Across retired bindings explicitly prohibited; no same-address injection pass. |
| SAFE-DMA-BUFFER-REUSE | PASS | QEMU fetched the same bounce-page physical address, before removal and after settlement. |
| HOSTED-STALE-COMPLETION-REJECTION | PARTIAL | Production matcher, disjoint replacement addresses, invalid pointers, slot/endpoint negatives, exhaustion. Does not identify same-address duplicates on a live ring. |
| NATIVE-STALE-COMPLETION-REJECTION | PASS | Guest-native synthetic success using the old submitted address; real replacement completion and verified data. |
| EMULATOR-EVENT-INJECTION | NOT_RUN | QEMU produced genuine completions; synthetic stale event originated inside the guest. |
| DUPLICATE-COMPLETION-REJECTION | PARTIAL | HID cannot overwrite a pending completion; retired binding disjoint. Live-ring wrap not qualified. |
| RETIRED-RESOURCE-ISOLATION | PASS | Retired binding cannot match replacement TD or revive old grant in focused scenario. |
| RESOURCE-QUARANTINE | PASS | Existing timeout regression rerun: fenced all three devices and retained DMA. |
| BOUNDED-RESOURCE-USAGE | PASS | Twelve replacement banks with permanent exhaustion; host allocator does not wrap. |
| NATIVE-LIFECYCLE-STRESS | PASS | Clean-tree rerun: six cells, each ≥100 counted cancel+retirement transactions; failed boots excluded. |
| HID-RESPONSIVENESS | PASS | Mouse/keyboard during held transfer; no physical or general latency guarantee. |
| BLOCK-AUTHORIZATION-REGRESSION | PASS | 09E authority/issuer-loss, lifecycle, fence and replacement regressions. Active revocation still Busy. |
| FIXTURE-INTEGRITY | PASS | 09E closed fixtures; historical 09D failure remains a failure. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict zero and no-growth zero. |
| PHYSICAL-DMA-SETTLEMENT | NOT_RUN | No physical platform tested. |
| HW-USB-10-QEMU-WRITE-READINESS | BLOCKED | Distinct-bank retirement works; arbitrary duplicate after descriptor wrap within an active ring remains ambiguous. |
| PRODUCTION-WRITE-READINESS | BLOCKED | Same lifetime limitation, finite reconnect budget, disabled transport and no qualified durability path. |
| PHYSICAL-WRITE-READINESS | BLOCKED | No physical DMA settlement or writable hardware qualification. |

The 09C record remains 29 active cancellations and 27 active removals.
09D's original firmware WRITE(10) modified fixture A's disposable overlay;
the base was unchanged. That run remains **FAIL**. The corrected six runs
each recorded 28 CDBs with empty overlays, unchanged bases and S5. The
historical hosted VFS and display IPC failures in 08/09A remain unchanged.
09E executed no writable transport. Scoped WRITE and FLUSH remain independently
authorized but return TransportDisabled; B and the protected fixture remain
ineligible. The 09E authority run used the corrected post-handoff topology,
passed all three base comparisons, both empty-overlay checks and S5.

The unchanged 254 hosted IPC/SM/block tests passed. The USB owner's library
passed 17 tests. The archived ordinary and incumbent USB storage images both
reached desktop and S5. The first protected FAT attempt could not bind QMP
(EPERM); its retry passed S5, fsck and content comparison on both closed
images. The first matrix invocations also failed socket creation for all six
cells before guest qualification; the permitted retries use new directories.

## Clean-tree rerun (`target/hw-usb-09e/r3`)

Rebuilt from committed `f22b2417b` with the reproduction flags above; ISO
SHA-256 `0b3177c1d4b8001b927f65925de07ad41df17f41065b1617700304f9973245c7`.
No source changed for this rerun. `focus/1cpu` (SeaBIOS) passed: old
generation 3 tag 0x90 TD 0x10c72c0, replacement generation 6 tag 0xb0 TD
0x10ca960, slot 3, EP 3, shared bounce page 0x10c7a00, `accepted=false`,
then exactly one genuine completion and a verified read.

`python3 tools/audit_hw_usb_09e.py target/hw-usb-09e/r3` (`ledger.json`):

| Cell | Closed boots | Cancels | Retirements with stale rejection | CDBs |
|---|---:|---:|---:|---:|
| SeaBIOS/1 | 13 | 55 | 56 | 636 |
| SeaBIOS/2 | 10 | 50 | 50 | 560 |
| SeaBIOS/4 | 10 | 50 | 50 | 560 |
| OVMF/1 | 10 | 50 | 50 | 560 |
| OVMF/2 | 10 | 50 | 50 | 560 |
| OVMF/4 | 10 | 50 | 50 | 560 |

All 306 guest-native decoder injections were rejected; none was accepted
and no ambiguity fence fired. Every retirement reused slot 3, EP 3 and the
same bounce page with a different TD address. TRB-address reuse across
bindings stays prohibited and is not counted as reuse. Every closed fixture
hash matched and every traced CDB was in the read-only allowlist: no WRITE
or SYNCHRONIZE CACHE. No resource was quarantined outside the separate fence
regression. Active stress boots end by harness teardown, not S5.

Failed or incomplete attempts, all excluded: `stress-{sea,ovmf}/boot-1`
produced empty serial logs when launched under `nohup` (host launcher issue;
relaunched with `setsid` into `stress2-*`). `stress2-sea/boot-6/1cpu` logged
`[TTY-IPC] shell cap lookup failed` before any USB case; its cause was not
investigated here. `sea1-extra` added six SeaBIOS/1 boots to reach the
100-transaction target. Hosted reruns passed 72 block, 179 IPC, 3 SM and
29 USB-owner tests; both VFS guards reported zero. The gate table stands,
including all three BLOCKED write-readiness levels: the duplicate after
descriptor wrap within a live ring is still undistinguishable.
