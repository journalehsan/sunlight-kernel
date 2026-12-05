# HW-INPUT-01 qualification

**PARTIAL. Physical qualification is BLOCKED pending T440p captures.**

The T440p boots to the desktop with working PS/2 keyboard, touchpad motion and
TrackPoint motion. The initial rubber-band selection remained active with a USB
mouse attached. The follow-up did not reproduce that symptom with USB detached.
ClickPad click reliability is a separate open issue.

## Source and history audit

- **PASS · Confirmed routing defect.** Both mouse services publish full button
  snapshots to TTY. TTY used to pass these through unchanged, so a neutral PS/2
  report could release a held USB button and vice versa. Display uses the
  previous logical mask for selection and drag and releases client capture when
  the mask reaches zero. USB formerly used the fast motion timeout even for
  button edges. These are source-confirmed defects and possible contributors
  to the observed selection, whose physical cause remains unverified.
  [TTY routing](../../services/tty_server/src/main.rs) ·
  [Compositor routing](../../services/sunlight-display/src/main.rs)
- **PASS · Confirmed enumeration and lifecycle limits.** The original Ring 3
  xHCI driver arrived in `109bce81f`. The HID decoder and protocol readback
  were added in `17965ef80`, and `a0cc22a5d` added wheel publication. The driver selected the first connected root port
  and exited on failure to enumerate a boot mouse. It had no removal release
  or rebind path. The most recent physical working build ID is unavailable.
  [Ring 3 xHCI](../../services/sunlight-usb-mouse/src/usb_mouse.rs)
- **PARTIAL · Ownership.** `f785afa89` introduced boot-time kernel xHCI/BOT
  storage. Ordinary and coordinated builds both probe before init launches.
  Current default features select the coordinated `vfs_c2k2b2_candidate`
  path. A reserved storage BAR is excluded from user MMIO grants. A rejected
  controller is handed back only after the hardware reports halted. The
  candidate service storage paths change block publication, with the kernel
  still driving xHCI. `d480e48e7` added automatic storage publication.
  Each controller implementation owns its slots, root port, endpoints,
  commands, event ring and DMA. Both consume completion events by polling.
  Neither shares a live controller with the other. The storage profile requires
  a dedicated xHCI controller and rejects more than one connected root device.
  Same-controller coexistence therefore remains an architectural limitation.
  [Kernel probe](../../kernel/src/usb_storage.rs) ·
  [BAR grant](../../kernel/src/arch/x86_64/syscall.rs).
  A boot flash drive can be the sole detected device when storage reserves the
  T440p xHCI function. A mouse plugged in afterward cannot get a slot through
  the separate HID service in that topology. If both root devices are present
  at startup, the restricted storage transport can reject the controller
  before HID takes its turn. Capture must establish which case applies.
  [Storage profile and historical native results](../storage/usb-storage.md)
- **PARTIAL · Device reporting.** EHCI controllers 8086:8c2d and 8086:8c26
  fall outside the xHCI driver class filter. The xHCI service registers a Mouse
  driver named usbmouse, without linking the registration to the PCI function.
  The xHCI row for 8086:8c31 cannot establish whether HID is transferring,
  the controller is reserved for storage, or probing failed.
- **BLOCKED · Physical USB failure boundary.** Capture is needed to distinguish
  port routing, firmware handoff, scratchpad requirements, storage reservation,
  enumeration/protocol negotiation, and runtime completion/delivery failures.
  The existing storage and HID paths do not replace each other's IRQ handlers.
  The source shows a sequential reset/probe handoff and a single-slot HID
  address allocator. There is no shared transfer ring to corrupt.
  The Linux Lynx Point port-routing code is a behavioral reference for comparing
  register evidence. [Linux PCI USB quirks](https://kernel.googlesource.com/pub/scm/linux/kernel/git/stable/linux-stable/+/master/drivers/usb/host/pci-quirks.c)
- **PARTIAL · Synaptics.** `25edec83b` negotiates the six-byte absolute W
  mode after identification and capability queries. The Ring 3 decoder
  resynchronizes against both headers and distinguishes TrackPoint and auxiliary
  packets before primary contact processing. It updates the primary XOR button
  before checking pressure, and combines separately tracked pad and guest
  buttons. Current tests cover a zero-pressure release and passthrough. Capture
  is needed to evaluate extended buttons, right-click zone behavior, and whether
  firmware reports releases in packets the decoder currently ignores.
  [Kernel negotiation](../../kernel/src/arch/x86_64/mouse.rs) ·
  [Ring 3 decoder](../../services/sunlight-mouse/src/synaptics.rs) ·
  [Linux Synaptics driver](https://github.com/torvalds/linux/blob/master/drivers/input/mouse/synaptics.c)
- **PASS · Confirmed EP0 completion mismatch.** HID's `control_in` requests
  completion events for both data and status TRBs but waits for only one.
  `wait_transfer` matches endpoint alone, so the next request can consume the
  previous request's status. In particular, SET_PROTOCOL's real status can be
  skipped and GET_PROTOCOL can read stale DMA bytes. The kernel bulk transport
  already waits for both TRB addresses. Physical impact awaits a boot trace.
  [HID EP0](../../services/sunlight-usb-mouse/src/usb_mouse.rs) ·
  [Storage EP0](../../kernel/src/usb_xhci.rs)

The Synaptics PS/2 TouchPad Interfacing Guide describes the absolute fields,
W mode, and guest data. Linux adds model-dependent ClickPad and extended
button handling. The current driver only decodes the single XOR click bit
and three guest buttons. Physical right-zone policy and extended-button
interpretation need a device capture. The desktop's rubber band is a Vortex
Shell marquee ended by a routed left release. Generic compositor capture
and the shell's marquee have distinct state transitions.
[Synaptics PS/2 TouchPad Interfacing Guide](https://manuals.plus/m/9cfa53800b6c92eb8a6519174853be1396238faf9a70e2222045010c05fe0795.pdf) ·
[Vortex marquee](../../services/sunlight-vortex-shell/src/main.rs) ·
[PCI inventory initialization](../../kernel/src/hardware_inventory.rs)

## Implemented changes

- `services/sunlight-usb-mouse/src/{hid,main,usb_mouse}.rs` scopes completion
  matching to the submitted TRB, consumes both stages of control-IN, uses the
  actual report length, samples the DMA cycle bit before the event payload,
  updates EP0 for full-speed packet sizes, and restricts
  binding to a boot-mouse interrupt-IN endpoint of a default alternate setting.
  Report IDs are outside Boot Protocol. A wheel byte is optional in the
  existing boot-report compatibility path.
- The Ring 3 poll loop scans eligible root ports, skips rejected attachments,
  keeps polling without a mouse, releases the logical USB button state on
  removal, and rebinds after reconnect. A successful Disable Slot fences DMA
  before the service clears and reuses endpoint contexts and rings. If
  controller state is uncertain after a command timeout, the service keeps
  the DMA allocation and stops reusing it. The pre-existing privileged PCI
  BAR and DMA grant and storage reservation guard are unchanged. Physical
  IOMMU isolation and forced service death during DMA remain unqualified.
- `services/tty_server/src/main.rs`, `sunlight-tty/src/pointer.rs`,
  `ipc/src/lib.rs`, `kernel/src/process/spawn.rs` and
  `kernel/src/arch/x86_64/syscall.rs` authenticate USB snapshot sources using
  the embedded service identity. TTY ORs the AUX and USB masks before both
  console and desktop routing, gives logical edges the compositor timeout
  budget, and retries the latest button snapshot after failed desktop
  delivery. Pad and TrackPoint retain separate state within the AUX decoder.
- `ipc/src/input_diag.rs`, input service feature declarations and
  `kernel/build.rs` provide bounded opt-in logging for raw AUX packet bytes,
  synchronization, absolute fields, guest classification, per-packet output,
  USB binding or transfer errors, TTY delivery and compositor capture.
  `kernel/src/usb_storage.rs` adds a diagnostic-only read of the Intel
  8086:8c31 port-routing registers before boot enumeration.
  `services/sunlight-mouse/src/synaptics.rs` replays raw capture with the
  production decoder. ClickPad wire decoding was left at the audited behavior
  pending a physical trace.
- `services/sunlight-deviced/src/main.rs` restricts PS/2 row binding to the
  driver named by the kernel inventory. USB remains in the logical driver list
  while its PCI controller row has no binding metadata.
- `services/sunlight-display/src/main.rs` exercises capture release and
  reacquisition independently of the hardware. `tools/test_hw_input_01.py`
  drives real emulated hardware against the diagnostic image.
  `tools/test_usb_storage.py` selects the opt-in build for its existing HID
  motion assertion.

## Build and capture

Build a separate boot image with the diagnostics enabled:

```sh
SUNLIGHT_INPUT_DIAGNOSTICS=1 cargo build -p sunlight-kernel
bash tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel target/hw-input-01-diagnostic.iso
sha256sum target/hw-input-01-diagnostic.iso
```

Select that image from the firmware boot menu. The opt-in applies to the entire
boot and needs no mouse or keyboard shortcut after boot. A normal kernel build
without the environment variable embeds services with diagnostics disabled.
The diagnostic streams contain AUX and pointer data only. Trace records are
formatted in fixed buffers and bounded per second and per boot. Save a separate
trace for a short test sequence after each cold boot to avoid the capture cap.

1. Connect a known-working COM1 serial receive path **before power-on** and save
   output at 115200 baud, 8N1 with no flow control. Confirm the capture starts
   with the kernel boot banner. If COM1 is unavailable, the built-in serial
   capture remains blocked on that machine. A USB-to-serial adapter attached
   only to the T440p does not expose its COM1 output.
2. Record the image hash, firmware version and USB/legacy-support options,
   boot method, connector positions, and mouse/storage models. Save the
   full boot log including `[USB-HW]`, `[USB-MSC]`, `[USB-MOUSE]`, the Synaptics
   identification and capability queries, and the PCI inventory. If a
   previously working image is available, repeat the same cold-boot topology
   with that image and record its hash as well.
3. With the USB mouse physically absent, use the keyboard to enter the
   graphical desktop. In an empty area, perform one stationary left
   press/release, one right press/release, and then one drag with release.
   Repeat with TrackPoint motion and buttons. Leave about one second
   between actions and record their order.
4. Cold boot with the mouse connected and repeat the same gestures using
   **only the USB mouse**. Then boot without it, attach it after reaching
   the desktop, hold left, move, disconnect while held, and reattach. Repeat
   with USB left held while moving the pad and while independently pressing
   and releasing the pad. Compare USB, TTY and compositor masks at each
   transition. Save a Device Manager screenshot for each topology.
5. On a separate boot, repeat with disposable USB storage. In an authorized
   native TTY, use `storagectl devices` to identify a USB partition, mount
   its specific device ID with `storagectl mount DEVICE_ID /mnt`, write
   a uniquely named small file, read it back, and unmount using the ID from
   `storagectl mounts`. Verify the file's contents after remount and repeat
   click/drag while the volume is mounted. Repeat using different physical
   connectors. Preserve unrelated storage and the boot medium.

Replay the resulting unedited serial log with:

```sh
SUNLIGHT_SYNAPTICS_CAPTURE=/absolute/path/to/serial.log \
  cargo test -p sunlight-mouse --target x86_64-unknown-linux-gnu --lib captured_bytes_replay
```

Replay compares each captured report slot against the production decoder and
rejects sequence gaps and timestamp regressions. Independently compare the
operator's physical actions with those reports. Matching a capture alone
verifies reproducibility of the decoder, while comparing against the
physical actions determines whether its output is correct.

## Validation

| Gate | Status | Evidence |
| --- | --- | --- |
| Host block, Synaptics, TTY and USB HID library tests | PASS | 70, 8, 48 and 9 respectively. Tests cover BOT/SCSI, descriptor-interface selection, exact completion routing, zero-pressure stationary releases, resynchronization, passthrough and source interleaving. `target/hw-input-01-host.log` |
| Replay from a synthetic serial fixture | PASS | Executed press, interleaved passthrough motion and release. `target/hw-input-01-replay-test.log` and `target/hw-input-01-synthetic-replay.log` |
| Host compositor capture checks | PASS | Partial release retains the capture, final release reaches the captured client, and a new press reacquires capture. The existing focus-loss capture test also passed. `target/hw-input-01-display-host.log` |
| Full compositor host suite | FAIL | 89 passed, 6 failed. The unmodified compositor source at `25edec83b` had 88 passes and the same 6 failures, in shadow falloff, close and maximize hit-testing, inactive-workspace hit-testing and old-effect damage. `target/hw-input-01-display-host-full.log` and `target/hw-input-01-display-host-baseline.log` |
| Default image and native boot smoke | PASS | Built with diagnostics disabled. On 2 vCPUs serial reached login and the USB mouse service reported ready. `target/hw-input-01-final-default-build.log` and `target/hw-input-01-final-default-retry.serial.log` |
| Device Manager library tests | PASS | 10 passed. `target/hw-input-01-deviced-host.log` |
| VFS ownership guard | PASS | Strict scan reported zero Ring 0 VFS ownership references. `target/hw-input-01-vfs-guard.log` |
| Legacy kernel type-check | PASS | `cargo check -p sunlight-kernel --no-default-features`. `target/hw-input-01-legacy-check.log` |
| Authentic Synaptics replay | NOT_RUN | T440p capture unavailable |

| QEMU topology | 1 vCPU | 2 vCPUs | 4 vCPUs |
| --- | --- | --- | --- |
| Mouse, attached after boot | PASS | PASS | PASS |
| Mass Storage only | PASS | PASS | PASS |
| Mouse and Mass Storage on separate xHCI controllers | PASS | PASS | PASS |

All nine guests reached the desktop and completed native shutdown. Every HID
case exercised left, right and middle edges, interleaved USB and PS/2 button
snapshots, removal with USB left held, and reattachment. Every storage-only
case recorded `NoController` for the HID BAR grant while the storage disk
was registered. Every storage case settled its VFS lease before S5.
Serial, QEMU command lines and disposable test disks are under
`target/hw-input-01-verified-native/`. The summary is
`target/hw-input-01-verified-native.log`.

The final input matrix used `target/hw-input-01-verified.iso`
(SHA-256 `a55a3f8c810ef9881a7d5847bf67b23879a175158390ad130d8bd166e21cccf3`).
It includes the completion, DMA, hotplug and router changes. The later
Device Manager inventory-filter change was built and booted in the default
image. That reporting change was outside the QMP input cases.

Earlier harness attempts reported local socket and temporary-file setup
errors, an incorrect QEMU mouse name, and a shutdown assertion that waited
for a message after the S5 I/O write. Those logs remain in
`target/hw-input-01-native`, `target/hw-input-01-qmp`,
`target/hw-input-01-matrix` and `target/hw-input-01-final-native`.
The final gate checks the S5 write marker together with successful QEMU
exit and, for storage cases, the preceding VFS settlement marker.

The native input gate uses QMP input events, checks actual compositor button
masks, interleaves a PS/2 click while USB left remains down, unplugs the held
mouse, and confirms fresh presses after reconnection. Combined runs use
separate xHCI PCI functions. Storage boots check registration and settlement
before native ACPI S5. This exercise does not cover persistent file read/write
on the current build, shell marquee rendering or window dragging to completion,
physical IOMMU operation, or USB keyboard input. The USB-only topology
starts with an empty USB controller and attaches the mouse after desktop
activation. The combined topology starts with the mouse already attached.

```sh
python3 tools/test_hw_input_01.py target/hw-input-01-diagnostic.iso
```

## T440p checklist

| Test | Status | Expected evidence |
| --- | --- | --- |
| Cold boot and desktop access | NOT_RUN | Firmware options, image hash, serial and desktop reached |
| Touchpad motion, stationary left and right clicks, repeated clicks | NOT_RUN | Per-action press and release with USB mouse absent |
| Rubber-band selection and window drag | NOT_RUN | Selection and drag terminate on each logical release |
| TrackPoint movement and buttons | NOT_RUN | Motion, passthrough classification and independent button transitions |
| USB mouse connected before boot and inserted after boot | NOT_RUN | Binding and releases, including left/right/middle and wheel |
| Unplug while held, reconnect and mixed input | NOT_RUN | USB release clears its contribution and preserves held AUX buttons |
| Mouse and Mass Storage simultaneously | NOT_RUN | Input edges and safe write, flush/unmount, remount and read on disposable media |
| Different physical ports | NOT_RUN | Port-by-port results with identical peripheral setup |
| Sunlight Devices reporting | NOT_RUN | Screenshots plus correlated PCI, USB reservation and binding records |

## Scope limits

**BLOCKED** for same-controller HID and storage coexistence. The kernel block
transport still requires a dedicated controller. This leaves simultaneous
storage and input on the T440p's single supported xHCI function unqualified. The repair enumerates root
ports for one boot-protocol mouse on an unreserved xHCI controller. It does
not add hub enumeration, EHCI support, multiple concurrent mice on one
controller, report-protocol binding or USB keyboard service. These require
additional controller and class-driver support. Prior dedicated-controller
QEMU USB and storage evidence is recorded in the historical storage report.
Its Wise Owl Phase 3.75 timeout remains an unresolved FAIL in that report.
[USB storage qualification](../storage/usb-storage.md)

`target/thinkpad-usb-uefi.serial.log` begins with OVMF loading a QEMU USB
hard drive. This local artifact is an emulated run and provides no T440p
controller or ClickPad capture.
