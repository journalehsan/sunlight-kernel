# HW-INPUT-02 qualification

The ThinkPad T440p boots to the graphical desktop. The internal PS/2 keyboard
and desktop shortcuts work. Synaptics and TrackPoint motion work, while
Synaptics physical clicks are unreliable. The operator observed immediate
rubber-band selection when attaching a USB mouse after boot. They did not
observe this when the mouse was absent or already attached at boot. Cold
attachment still needs functional qualification. HW-INPUT-01 produced no
observable improvement. The HP ProDesk reaches graphical login and depends
on external input. SunlightOS has never had native USB keyboard support.

## Previous work

[HW-INPUT-01](hw-input-01-qualification.md) records the source audit, changes,
failed compositor checks, and native evidence. It fixed EP0 completion
association, scoped interrupt completions to the submitted TRB, used actual
report lengths, added slot teardown and rebinding, and aggregated authenticated
PS/2 and USB button snapshots in TTY. The earlier endpoint-only EP0 match
could consume a previous request's status. The earlier TTY router could let
one pointer's neutral snapshot release another pointer's held button. Both
defects were established in source. Their contribution to the T440p symptom
remains unverified.

The QMP test actually instantiated a USB mouse after desktop startup and
removed it while left was held. Its combined storage case cold-attached the
mouse on a different xHCI function. Injected QMP clicks went through those
emulated devices. Host report, Synaptics fixture replay and compositor tests
covered synthetic inputs at their respective boundaries. The native harness
waited for deliberate edges and did not assert idle attachment or observe
the shell marquee. QEMU used its own xHCI and boot-mouse implementation and
did not exercise ThinkPad firmware port routing or the physical mouse's first
report. Preserve the prior logs and statuses as historical evidence.

## Boot and runtime comparison

| Lifecycle stage | Cold attachment | Runtime attachment |
| --- | --- | --- |
| Controller ownership | Ring 0 storage sees the boot topology and can reserve a successful storage controller. Rejected controllers must halt before release. | Existing ownership persists. Ring 3 enumerates only through the xHCI BAR grant. |
| Port detection | Ring 3 scans PORTSC after resetting and starting its controller. CCS can already be set on the first scan. | Ring 3 drains events when idle, observes PORTSC, acknowledges CSC and clears rejection for a changed connection. Active removal is detected through CCS, PED or CSC. |
| Reset and address | Shared reset, Enable Slot and Address Device. | Same routine. Rebind first fences old DMA with Disable Slot and drains events. |
| Descriptors and interface | Shared device descriptor and configuration descriptor reads. The boot mouse selector chooses a default alternate setting and interrupt-IN endpoint. | Same routine. |
| HID protocol | SET_CONFIGURATION, Configure Endpoint, SET_PROTOCOL(Boot), GET_PROTOCOL readback. Boot decoding uses no HID report descriptor or report ID. | Same routine. |
| Interrupt-IN and DMA | The submitted report buffer is zeroed and completion must match slot, endpoint and TRB address. Success or short packet must provide at least three bytes. | Same routine, with the same DMA region recovered on slot teardown. |
| Logical input | Attachment updates the deviced service status. The first valid report may publish a held button. TTY ORs the USB and AUX masks and routes edges to the active consumer. | Same registration and reporting. Removal sends a neutral USB snapshot, retried if delivery fails. The compositor derives edges and capture from the logical mask. |

The earliest source-visible difference is boot-only storage reservation and
the port state the Ring 3 owner sees on its first scan versus a connection
change after startup. Neither establishes the earliest *incorrect* divergence
on the T440p. The storage and HID drivers have separate DMA and rings and
cannot own the same PCI function simultaneously. Same-controller HID and
storage are blocked by that ownership model. The reported idle press could
originate before or after a valid HID completion. Match a physical trace
across the port, completion, report, route and capture before changing
production behavior. No USB mouse semantics or Synaptics decoding changed in
this capture build.

| Hypothesis | Current evidence |
| --- | --- |
| Stale DMA, failure, cancellation, or partial report interpreted as a full report | Submission zeroes the DMA buffer. The parser is reached only for matching successful or short completions, uses residual-derived length, and rejects lengths below three. Physical status and payload are unknown. |
| Port-change event, cross-endpoint completion, or old slot reaches parsing | The match requires Transfer Event type, current slot, endpoint and submitted TRB address. Teardown drains events before storage reuse. The diagnostic generation identifies attachments in logs. |
| Report offset, Report ID, or protocol mismatch | GET_PROTOCOL requires Boot before submission. The boot decoder uses byte zero for buttons and bytes one and two for motion. A device sending a non-Boot layout despite readback would require physical payload evidence. |
| Stale previous buttons, duplicate registration, or wrong source | The service starts at zero and retries a neutral snapshot on removal. Deviced status updates are separate from the authenticated TTY source. The current model gives USB a single source mask. Capture is needed to verify the observed transition. |
| Incorrect compositor capture | The existing compositor trace shows the logical edge and capture before and after each transition. The shell's own selection state still needs a physical observation correlated with the trace. |

The current implementation supports one boot mouse on one eligible xHCI
controller. Hub enumeration, EHCI, multiple USB mice, composite extensions,
Report Protocol keyboards and NKRO are outside the current support. The
keyboard implementation is still pending. Its integration needs to share the
Ring 3 controller's slot and endpoint management and feed the existing
keyboard service and canonical event route before interactive login. A
standalone controller owner would preclude simultaneous mouse and keyboard.

## Diagnostic build and retrieval

```sh
SUNLIGHT_INPUT_DIAGNOSTICS=1 cargo build -p sunlight-kernel
bash tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel target/hw-input-02-diagnostic.iso
sha256sum target/hw-input-02-diagnostic.iso
```

The local diagnostic ISO SHA-256 is
`5dcca3070dc758e3cbc23f6ec5df9e8aeddabe611dfd86031e1477a6a5100be3`.
Select the separate ISO at firmware boot to start capture automatically.
Ordinary builds compile out the additional tracing. The logs include
monotonic timestamps, controller BAR, root port, enumeration generation,
slot, interface, endpoint, transfer status and lengths, raw mouse bytes and
parsed mask, attempted button transitions and delivery result. The existing
TTY and compositor records show routing and capture. The storage probe
correlates the BAR with PCI identity. Neither keyboard reports nor key
sequences are added to the diagnostics. USB trace records are bounded to 64
per second and 8192 per boot. Record each scenario on a fresh boot and keep
pointer activity low before the action of interest.

Capture COM1 on a second machine at 115200 baud, 8N1 with flow control off,
starting before power-on. Check for the kernel boot banner. On a ProDesk with
a supported onboard serial port or serial header and the proper vendor
bracket, this works from power-on without any guest input. Confirm that the
hardware exposes COM1 before testing. If either machine lacks a usable COM1
path, this build has no alternate retrieval channel. A USB serial adapter
can serve as the receiver on the second machine. Record the image hash,
machine model, firmware settings, USB port, peripheral models and order of
actions with each full serial log.

For the ThinkPad, use PS/2 to reach login or the desktop as needed. Capture
cold attachment, idle attachment at login, and idle attachment on empty
desktop space in separate boots. Leave the mouse untouched for the first
second, then record motion and individual presses/releases. Unplug once
idle and once with left held. Compare the first nonzero source or logical
mask with the first selected pixels on screen. Run the separate Synaptics
procedure from HW-INPUT-01 with USB disconnected and preserve the original
packets and capability queries.

Read the USB records in generation order. `candidate`, `reset-complete`,
`addressed`, `interface` and `bound` delimit enumeration. Find the first
`completion` and `report` following `bound`. A `route` record describes the
change from the last acknowledged USB snapshot and is logged after the IPC
call returns. A corresponding TTY or compositor record can therefore
precede it in the serial stream. Compare that change to the aggregate
button mask and capture transition. If the shell starts selection before
any USB report or route, include the preceding AUX, TTY and compositor
records to locate the first logical edge. Preserve traces from attempts
that fail before binding as well.

## Automated qualification

The nine existing USB HID host tests passed. They cover report parsing,
short reports, report ID handling, interface selection and completion
matching. This is library-level coverage. It does not execute controller
hotplug or establish keyboard functionality. The diagnostic kernel and
hybrid ISO built successfully. The USB mouse service also type-checked
with diagnostics disabled.

```sh
python3 tools/test_hw_input_01.py target/hw-input-02-diagnostic.iso \
  --out target/hw-input-02-native --topology mouse mouse-cold mouse-login storage combined \
  --check-idle
```

| Native QEMU topology | 1 vCPU | 2 vCPUs | 4 vCPUs |
| --- | --- | --- | --- |
| Mouse attached after desktop login | PASS | PASS | PASS |
| Mouse attached at graphical login | PASS | PASS | PASS |
| Cold-attached mouse | PASS | PASS | PASS |
| Mass Storage only | PASS | PASS | PASS |
| Cold mouse and Mass Storage on separate controllers | PASS | PASS | PASS |
| USB keyboard scenarios | NOT_RUN | NOT_RUN | NOT_RUN |

All fifteen executed guests reached desktop and completed native shutdown.
The six initial runtime-attach cases and all twelve mouse reconnect cases
passed the idle check. The storage cases verified disk registration and
settlement before ACPI S5. Persistent file I/O, wheel delivery, and
same-controller coexistence were outside this run. The matrix summary is
`target/hw-input-02-native.log`.

In the 1-vCPU cold and desktop-hotplug runs the same emulated root port
presented PORTSC `0x20ee1`, negotiated Boot Protocol on interface 0 and
used interrupt-IN endpoint `0x81`. The desktop-hotplug trace had no
interrupt-IN completion in the idle window. Its first completion came
after deliberate motion, with four bytes `00 0f 00 00` and a zero button
mask. This establishes that the idle check can pass without an initial
USB packet. The physical mouse's first packet remains a required data point.

The QMP idle check observes USB route and compositor button-down markers
between real device attachment and the first injected input. The test
checks compositor edges and held-button teardown, and uses the existing
PS/2 login and shutdown path. It does not inspect shell marquee pixels.
The combined case uses separate xHCI PCI functions. Logs are retained under
`target/hw-input-02-native/`.

## Physical qualification

| ThinkPad T440p | Status |
| --- | --- |
| Boot without USB mouse, attach idle at login and after desktop login | NOT_RUN |
| Cold attachment, motion, all buttons, wheel, no idle selection | NOT_RUN |
| Repeat detach/reconnect, including while held, across USB ports | NOT_RUN |
| Synaptics click and motion independently with USB disconnected | NOT_RUN |
| TrackPoint motion and buttons independently | NOT_RUN |
| USB keyboard alongside PS/2 keyboard | NOT_RUN |
| Simultaneous HID and Mass Storage | NOT_RUN |

| HP ProDesk | Status |
| --- | --- |
| Cold keyboard and mouse, authenticate and enter desktop | NOT_RUN |
| TTY/desktop switching, shortcuts and terminal input | NOT_RUN |
| Mouse motion, buttons, wheel and no idle selection | NOT_RUN |
| Runtime keyboard and mouse attachment and removal while held | NOT_RUN |
| Simultaneous HID and Mass Storage | NOT_RUN |

| Milestone | Status | Basis |
| --- | --- | --- |
| USB-HOTPLUG | PARTIAL | T440p incorrect divergence unresolved. Diagnostic build available. |
| USB-MOUSE | PARTIAL | Existing Ring 3 boot mouse path instrumented. Physical failure not repaired. |
| USB-KEYBOARD | NOT_RUN | No native implementation in this change. |
| USB-MASS-STORAGE-COEXISTENCE | PARTIAL | Separate-controller topology only. |
| SYNAPTICS-CLICKPAD | BLOCKED | Authentic packet capture needed for click investigation. |
| T440P-QUALIFICATION | NOT_RUN | Updated manual matrix pending. |
| PRODESK-QUALIFICATION | NOT_RUN | Updated manual matrix pending. |
