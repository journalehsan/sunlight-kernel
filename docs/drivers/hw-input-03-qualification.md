# HW-INPUT-03 qualification

[HW-INPUT-02](hw-input-02-qualification.md) remains **PARTIAL**. Its nine HID
host tests and 15 QEMU cases passed across 1, 2 and 4 vCPUs. Genuine QMP USB
mouse attachment at login and on the desktop produced no unintended button
down during the observed idle window. Removing the mouse while held cleared
its USB button state. USB HID and storage used separate xHCI functions.
Cold and runtime HID attachment followed the same Ring 3 enumeration
path after ownership was granted. The previous QEMU logs remain under
`target/hw-input-02-native/`. [HW-INPUT-01](hw-input-01-qualification.md)
records the earlier compositor failures and synthetic coverage.

The physical T440p mouse regression is unresolved. Synaptics movement and
TrackPoint had worked, but authentic mechanical click packets are still
needed. The HP ProDesk previously reached graphical login. This report
records no new physical results.

| Milestone | Status | Evidence |
| --- | --- | --- |
| PHYSICAL-DIAGNOSTIC-CAPTURE | PARTIAL | QEMU manual and automatic capture passed. Physical matched runs are NOT_RUN. |
| DIAGNOSTIC-EXPORT | PASS | QEMU displayed frozen records, markers and drop counts on the physical image. Automatic mode passed with serial disconnected. |
| SHARED-XHCI-OWNERSHIP | BLOCKED | Exclusive owners with incompatible live controller state. Halted probe handoff is already supported. |
| SAME-CONTROLLER-HID-STORAGE | BLOCKED | Nine QEMU exclusion cases identified which driver owns the single function. Concurrent I/O has no shared transport. |
| USB-KEYBOARD-CORE | PASS | Ring 3 Boot Protocol transport, host decoder and source-state tests, and native USB-only input on Q35. |
| USB-KEYBOARD-LOGIN | PASS | USB-only graphical and direct TTY login at 1, 2 and 4 vCPUs. ProDesk is reported separately. |
| USB-KEYBOARD-HOTPLUG | PASS | Actual QMP attachment before authentication and after desktop login, including removal while Ctrl was held. |
| T440P-USB-MOUSE | PARTIAL | Emulated transport evidence and unresolved physical regression. |
| T440P-SYNAPTICS | BLOCKED | Authentic raw packets and click transitions are required. |
| PRODESK-USB-INPUT | NOT_RUN | Prior graphical boot is historical evidence. |
| ORDINARY-BOOT | PASS | Uninstrumented Q35 image reached desktop using PS/2 and completed native S5 at 1, 2 and 4 vCPUs. |
| RESOURCE-LIFECYCLE | PARTIAL | Slot DMA is recycled only after Disable Slot and event draining. Full controller shutdown and DMA reclamation remain unqualified. |

## Physical capture and retrieval

Build one diagnostic kernel, then select the capture mode in each ISO's Limine
entry. Without the build opt-in and boot command line, the viewer and capture
are disabled. USB, AUX and combined modes select the raw producers. Route,
compositor and desktop transitions are common to these modes.

```sh
SUNLIGHT_INPUT_DIAGNOSTICS=1 cargo build -p sunlight-kernel
for mode in usb aux both auto; do
    SUNLIGHT_INPUT_CAPTURE="$mode" bash tools/make_hybrid_iso.sh \
      target/x86_64-unknown-none/debug/sunlight-kernel "target/hw-input-03-$mode.iso"
done
sha256sum target/hw-input-03-{usb,aux,both,auto}.iso
```

- **Ctrl+Alt+F8** opens the viewer on F1 TTY/login. It shows the current
  session, recording state, retained record count and drop count.
- **Ctrl+Alt+F9** inserts an operator marker. It works on the desktop and
  in the TTY. Note the marker's purpose in the test log.
- **Ctrl+Alt+F10** freezes capture. It opens the viewer directly on F1.
  From the desktop, freeze first, then use **Ctrl+F1** and **Ctrl+Alt+F8**.
- **Page Up**, **Page Down** and **Home** navigate frozen records.
  Photograph the status header and each page. **Esc** returns to the
  login or shell screen. **Ctrl+Alt+F11** starts a fresh session after
  freezing. Photograph the current session first.
- **Auto** starts at boot, freezes about 30 guest-monotonic seconds from
  boot and opens the first frozen page on the TTY surface without a key
  press. It helps when input is unavailable and the machine reaches the
  viewer. Additional pages require functioning keyboard input.

The bounded buffer retains the latest 2,048 records. The dropped count
includes overwritten and rate-limited records. Positions are identified by
monotonic milliseconds and a boot-wide event sequence. A fresh capture
resets retained records and drop counts and gets a new session number.
Keep each measured action short and save the recorded drop count. Optional
COM1 output is available by setting `SUNLIGHT_INPUT_CAPTURE_SERIAL=1`
while making the ISO. The serial mirror carries the producer lines. The viewer shows the capture
markers, global sequence numbers and drop count. The compositor and Run
dialog no longer emit their legacy per-keystroke serial lines.

The existing VFS-owned persistent FAT attachment requires a published,
authorized backend. Boot media is read-only and a USB storage device can
alter the topology being measured. The viewer is the supported retrieval
path for this build. It reads a frozen diagnostic buffer through the trusted
TTY service and works with no storage attachment. The diagnostics contain
pointer reports and pointer routing information. They exclude keyboard
reports, typed characters and authentication input.

### T440p matched runs

Record the ISO hash, firmware settings, exact USB port and peripheral model.
Use the same boot mode and physical port for A and B. Use PS/2 for all
shortcuts. Photograph any visible marquee and note which operator marker
preceded it. Preserve all pages, including attempts that stop at controller
probe or port enumeration.

1. **A, cold USB.** Attach the mouse before powering on. Boot the USB or
   combined ISO. Leave the mouse untouched until login is shown. Log in
   using PS/2, press Ctrl+Alt+F9, move the mouse and press and release left
   and right separately. Press Ctrl+Alt+F10, then Ctrl+F1 and Ctrl+Alt+F8
   to photograph the capture.
2. **B, runtime USB.** Boot the same ISO with the mouse disconnected. Log
   in via PS/2 and put the pointer over an empty part of the desktop using
   the TrackPoint if needed. Press Ctrl+Alt+F9, plug the mouse in without
   touching its buttons, and observe whether selection starts. Mark again,
   move the mouse, press and release its buttons, then disconnect it.
   Freeze and photograph. A further independent run may disconnect while
   left is held.
3. **C, Synaptics.** Boot the AUX ISO with the USB mouse disconnected.
   Log in via PS/2. Mark and move only the touchpad. Mark and perform
   several mechanical press/release cycles. Mark and test taps separately.
   Mark and move the TrackPoint. Freeze and photograph every page with
   capability, raw packet and decoded transition records.

Compare PCI function and BAR ownership, port state, connection generation,
slot, interface, endpoint, transfer status, residual and actual length
before reading the first raw mouse bytes. Follow the first nonzero parsed
mask through publication, TTY route, compositor capture and shell selection.
TTY and compositor records can precede the USB route acknowledgement
because the USB route log follows IPC completion. Preserve the context
around gaps and dropped records. The procedure does not prescribe a mouse
or Synaptics repair.

### HP ProDesk

1. Cold boot the ordinary image with one USB Boot Keyboard attached to a
   native root port. Use only USB to enter graphical login. Record model,
   port, firmware settings and whether the password field responds.
2. Navigate with Tab, Shift+Tab, arrows and application shortcuts. Open a
   terminal and verify printable input, Backspace, arrows, function keys,
   keypad with Num Lock on and off, and applicable layout behavior. Switch
   using Ctrl+F1 and Ctrl+F2. Record failures before introducing a mouse.
3. Attach a mouse and verify movement, press/release, detach while held and
   USB keyboard/mouse coexistence. Record which ports and controller were
   used. Try the auto capture ISO if no keyboard responds.
4. Record any HID/storage observation with the controller topology.
   The shared-controller milestone is currently blocked. If a separate
   controller is available, record that arrangement explicitly.

## Shared-controller audit

Boot storage sizes the BAR, reserves its PCI function and supplies pinned
DMA to the kernel xHCI transport. That transport halts/resets the controller,
programs one enabled slot, owns command and event rings and device context,
addresses a high-speed root device and configures its two bulk endpoints.
It requires exactly one attached root device at its boot probe. Successful
initialization retains the reservation. SCSI or geometry rejection after
initialization also retains it. Controller initialization rejection allows a
handoff only after the kernel observes HCHalted. DMA from the probe stays
pinned. The Ring 3 BAR grant skips reserved functions. Both implementations
poll their own event ring and match completions to controller-owned TRBs.
There is no shared interrupt or completion dispatcher between owners.
The VFS candidate builds use leases for block access while the USB
transport remains a kernel owner. No kernel USB HID parsing is added.

The Ring 3 service resets an eligible controller and programs one command
ring and one event ring. Mouse and keyboard root devices get separate slots,
DCBAA entries, device contexts, EP0/interrupt-IN rings and report buffers.
One owner dispatches interrupt completions by slot, endpoint and submitted
TRB address, including completions that arrive while another slot is being
configured. Slot disable fences reuse. A wedged controller prevents further
slot reuse. A live handoff for a mounted storage device would need one owner
for addressing, reset, completions and all endpoint rings, plus an
authenticated transport for the other class. A second independent owner
would overwrite controller-global state.

The shared exclusion harness used a single `qemu-xhci,id=hid,p2=2,p3=0`.
Storage was on `hid.0` port 1, HID mouse on `hid.0` port 2. QMP records
PCI function `00:05.0`, QOM USB tree and bus-0 device addresses in
`target/hw-input-03-shared-matrix/*/topology.json`. The admitted storage
interface is class 08/subclass 06/protocol 50, interface 0, slot 1,
bulk IN `0x81` and bulk OUT `0x02` (guest serial). The mouse is Boot HID interface 0 with interrupt endpoint
`0x81` (guest serial). When storage is rejected or hotplugged without a
storage owner, its interface does not bind to a storage transport. In the 1-vCPU HMP snapshots, the active device is at
address 1. A newly hotplugged unbound peripheral is at address 0. The
cold-both snapshot reports address 1 for both peripherals after the rejected
storage candidate and mouse enumeration. The port and bound interface
records identify the active class.

| Single xHCI scenario on the HW-INPUT-02 diagnostic image | 1 vCPU | 2 vCPUs | 4 vCPUs |
| --- | --- | --- | --- |
| Both cold. Boot storage rejects two attached root ports, then mouse binds after halt | BLOCKED | BLOCKED | BLOCKED |
| Storage cold, mouse added by QMP. Storage binds and BAR remains reserved | BLOCKED | BLOCKED | BLOCKED |
| Mouse cold, storage added by QMP. Ring 3 HID binds and storage stays unregistered | BLOCKED | BLOCKED | BLOCKED |
| Orderly native S5 in these exclusion tests | PASS | PASS | PASS |
| Concurrent reads, disposable writes, joint repeated attach/remove, held-button removal alongside active storage | BLOCKED | BLOCKED | BLOCKED |

The first run used the default SuperSpeed-enabled QEMU profile, which also
rejected storage. The matched matrix used two USB2 ports so the storage-only
boot profile could be accepted. Logs for the first attempt remain under
`target/hw-input-03-shared/`. The exit marker for orderly shutdown is separate
from the **BLOCKED** coexistence result.

```sh
python3 tools/test_hw_input_01.py target/hw-input-02-diagnostic.iso \
  --topology shared-cold shared-mouse-hotplug shared-storage-hotplug \
  --out target/hw-input-03-shared-matrix
```

## Native keyboard

The Boot Keyboard class selects a default-alternate HID boot-keyboard
interface and interrupt-IN endpoint, negotiates Boot Protocol and checks
readback. Eight-byte reports translate to existing Set 1 key identities.
Invalid, truncated, and HID error reports preserve the last valid state.
The keyboard service authenticates USB snapshots, owns key transitions,
and publishes the same canonical events used by PS/2 before login.
USB removal clears the USB contribution. PS/2 keeps its own held set.
Modifiers are merged at the canonical event boundary. USB repeat produces
the ordinary repeat press through this path, while PS/2 retains hardware
typematic. The keyboard service supplies lock state for HID SET_REPORT
LED synchronization where accepted. The initial implementation supports
one Boot Keyboard and one Boot Mouse on separate root ports of one eligible
xHCI. Hubs, multiple USB keyboards, combined keyboard/mouse interfaces on
one device, Report Protocol, NKRO and nonstandard devices remain outside
this scope.

The keyboard host tests exercise the decoder, modifiers, multiple usages,
truncated/reserved/error packets and restoration of independent held state.
Capture host tests exercise record bounds, overflow, reset, sanitization and
frozen read rejection. These are software fixtures. The initial USB-only
QEMU run negotiated Boot Protocol and transferred eight-byte reports
on a guest with i8042 disabled, but login failed because the embedded build
reused an old keyboard service binary. The build rule now rebuilds that
service from source. Evidence from the initial failure remains in
`target/hw-input-03-keyboard-first/` and
`target/hw-input-03-keyboard-debug/`.

## Automated evidence

The manual viewer run on Q35 used the real emulated PS/2 keyboard to open
the viewer, mark, freeze and start another session. The frozen page retained
controller ownership, port/slot generation, operator marker and freeze
marker, with zero dropped records. The auto run used no input and
`-serial none`; its screenshot showed the frozen capture on the login
surface. Evidence is under `target/hw-input-03-viewer-q35/` and
`target/hw-input-03-auto-viewer-q35/`. Earlier viewer runs using the
unsupported executable command-line request failed. The capture now reads
the command line from the Limine executable file response supported by the
repository's Limine v8 image.

```sh
python3 tools/test_hw_input_03_viewer.py target/hw-input-03-verified.iso manual \
  --out target/hw-input-03-viewer-q35
python3 tools/test_hw_input_03_viewer.py target/hw-input-03-auto-verified.iso auto \
  --out target/hw-input-03-auto-viewer-q35
python3 tools/test_hw_input_01.py target/hw-input-03-ordinary.iso \
  --machine q35 --topology ordinary --out target/hw-input-03-ordinary-native
```

The host suite passed 13 USB HID tests, nine keyboard service tests, eight
PS/2 mouse/Synaptics tests and two capture tests.

```sh
cargo test --lib --target x86_64-unknown-linux-gnu \
  -p sunlight-usb-mouse -p sunlight-kbd -p sunlight-mouse
cargo test --lib --target x86_64-unknown-linux-gnu -p sunlight-ipc input_diag::
```

The framebuffer gates use QEMU screenshots and Tesseract.
Controller exclusion was tested against the real emulated controller.
A separate host harness for boot reservation and endpoint fault recovery
remains NOT_RUN. The keyboard service tests
include generation rejection, disconnect and reconnection alongside PS/2
ownership. The mouse/Synaptics tests use fixtures. The physical ClickPad report format
remains unverified. Guest QMP traffic, active xHCI rings and the
framebuffer evidence are separate from the host fixtures.

The intermediate USB-only guest established the authorized keyboard route
and showed input in the masked password field, but login failed. Its
PS/2-oriented QMP helper held each key longer than the USB repeat delay.
The updated harness uses taps for ordinary keystrokes and explicitly holds a
modifier for removal tests. In the driver, accepted snapshots now receive
acknowledgement before synchronous TTY presentation. A bounded FIFO keeps
report changes in order under backpressure. Queued releases take priority
over repeat, and repeat requires a recent refresh of the live USB state.

The first Q35 cold mouse rerun detected a USB down at the transport, while
TTY suppressed its buttons during desktop handoff. The updated QMP harness
waits for the shell's window-visible marker before testing delivery. The
older test also had an AUX right-button release timeout in a 2-vCPU runtime
mouse case. Both logs remain under `target/hw-input-03-mouse-q35/`.
These observations concern desktop handoff and AUX delivery in QEMU.

### Native keyboard results

The first passing keyboard matrix used `target/hw-input-03-repeat.iso` with Q35 and
`i8042=off` for the USB-only runs. The QMP tree identified a real `usb-kbd`
on `hid.0` port 1. The native keyboard service admitted the HID source and
the USB service acknowledged the input route before keys were sent.
For the mixed test, the actual emulated i8042 injected a Set 1 Ctrl make
and break via its keyboard output port. The USB Ctrl removal and rebind
used QMP on the xHCI device. F1 required the still-held PS/2 Ctrl after USB
detach. Releasing PS/2 Ctrl prevented a resulting plain F2 from switching.
A fresh USB Ctrl+F2 then switched successfully.

| Q35 native scenario | 1 vCPU | 2 vCPUs | 4 vCPUs |
| --- | --- | --- | --- |
| Cold USB-only graphical login, held-Ctrl removal, rebind, Ctrl+F1/F2 and shutdown | PASS | PASS | PASS |
| USB keyboard hotplug at login, graphical authentication, rebind after desktop login and shutdown | PASS | PASS | PASS |
| Direct USB-only TTY login and shutdown | PASS | PASS | PASS |
| USB and PS/2 hold Ctrl independently, detach USB, release PS/2, then switch with USB | PASS | PASS | PASS |
| USB keyboard and USB mouse on the same controller, deliberate mouse down/up and USB keyboard login | PASS | PASS | PASS |
| Three devices on one controller. Keyboard and mouse operate, storage probe rejects the topology | BLOCKED | BLOCKED | BLOCKED |

Logs are under `target/hw-input-03-keyboard-taps/` for the first successful
1-vCPU cold and login-hotplug cases, `target/hw-input-03-keyboard-smp/` for
2 and 4 vCPUs, `target/hw-input-03-keyboard-tty-mixed/` for direct TTY and
mixed-source tests, and `target/hw-input-03-keyboard-coexist/` for mouse and
three-device cases. An earlier direct-TTY attempt omitted the key to focus
the password field. Early coexistence attempts combined neutral movement
and button down during desktop handoff. Their failures remain in the
taps matrix. The rerun with the snapshot FIFO and live repeat refresh is
under `target/hw-input-03-keyboard-live/`. Its 2-vCPU three-device case
reached graphical login and switched to TTY after keyboard rebind, then
timed out waiting for desktop reactivation. Storage remained unregistered.
The 4-vCPU keyboard-and-mouse case also delivered both mouse edges and
switched to TTY after keyboard rebind before its desktop reactivation
timeout. The dedicated keyboard-only switching case passed at all CPU
counts.

```sh
python3 tools/test_hw_input_03_keyboard.py target/hw-input-03-delivery.iso \
  --scenario cold hotplug tty mixed coexist shared \
  --out target/hw-input-03-keyboard-qualification
```

Ctrl+Space launched the Run dialog using USB alone. The first Ctrl+K and
Super+R runs did not launch an application. Early Run-window text runs
produced a corrupted command and failed to launch Terminal. With the
bounded snapshot queue and live refresh, Ctrl+Space, Run text entry,
application launch, and Terminal focus passed on Q35 with 1, 2 and 4 vCPUs.
The Terminal command-output assertion failed at all three counts. Its
framebuffer showed partial text and the guest logged timeouts forwarding
keyboard events from TTY to display. This remains a desktop application
input failure downstream of the demonstrated login and shortcut paths.
Evidence is in `target/hw-input-03-terminal-live/` and
`target/hw-input-03-terminal-live-smp/`. The final delivery image
reproduced the 1-vCPU terminal input failure after the per-keystroke serial
logs were removed (`target/hw-input-03-terminal-delivery/`). The keyboard uses the existing US
QWERTY translation. Alternate layouts, physical LED appearance and
application-specific keypad behavior are NOT_RUN.

### Physical image artifacts

The physical optical images under `target/` are `hw-input-03-usb.iso`,
`hw-input-03-aux.iso`, `hw-input-03-both.iso`, and `hw-input-03-auto.iso`.
All use the same diagnostic kernel. The `both` image omits serial trace
export, and the separate `hw-input-03-delivery.iso` enables it for QEMU.
`hw-input-03-ordinary-delivery.iso` was built without input diagnostics.
A cold USB-only login, hot rebind, TTY/desktop switching, and orderly
shutdown passed on that image at 1 vCPU. The Q35 ordinary PS/2 boot and
shutdown matrix is in `target/hw-input-03-ordinary-live-native/`.
Checksums are in `target/hw-input-03-checksums.txt`.

### Mouse and boot regression evidence

| Q35 native regression | 1 vCPU | 2 vCPUs | 4 vCPUs |
| --- | --- | --- | --- |
| Ordinary desktop plus PS/2 login and ACPI S5 | PASS | PASS | PASS |
| USB mouse cold, deliberate edges, held-button removal and idle rebind | PASS | PASS | PASS |
| USB mouse attached at login, then active on the desktop | PASS | PASS | PASS |
| USB mouse attached on the active desktop | PASS | PASS | PASS |
| Boot USB storage ownership and storage settlement before ACPI S5 | PASS | PASS | PASS |
| Separate-controller storage and mouse, mouse edges and shutdown | PASS | PASS | PASS |

The successful runs are in `target/hw-input-03-ordinary-final-native/`,
`target/hw-input-03-mouse-cold-final/`,
`target/hw-input-03-mouse-runtime-final/`,
`target/hw-input-03-mouse-combined-final/` and the successful cells of
`target/hw-input-03-mouse-q35/`. There were earlier PC-machine boot
timeouts and Q35 handoff and AUX-release failures. Their logs remain in
`target/hw-input-03-mouse-verified/` and `target/hw-input-03-mouse-q35/`.
The Q35 reruns observed the shell window readiness marker before injecting
desktop input. The pointer capture records from the final physical images
label a TTY retry as a logical retry, since its original source can no
longer be determined at that stage.

Guest shutdown establishes ACPI S5 and VFS settlement where storage was
admitted. Host/controller memory reclamation during service crash and live
ownership transfer remain unqualified. Shared-controller concurrent reads
and disposable writes are blocked by the same ownership restriction
observed in the three-device QMP tests.
