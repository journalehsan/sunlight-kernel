# HW-USB-04 qualification

HW-INPUT-03 remains **PARTIAL**. HW-USB-04 establishes the ownership contract and separates xHCI event decoding from HID class decoding in the live Ring 3 service. EP0 and interrupt-IN paths share the event type, slot, endpoint and TRB matcher. The service retains its existing ring settlement and HID report delivery. The implementation stops before changing controller grants or storage publication. [Architecture and migration gates](hw-usb-04-architecture.md)

| Gate | Status | Evidence or dependency |
| --- | --- | --- |
| USB-ARCHITECTURE-AUDIT | PASS | Source trace covers the ordinary feature graph, legacy storage, boot dependencies and service-backed mount publication. |
| USB-CONTROLLER-AUTHORITY | PARTIAL | Existing Ring 3 xHCI engine chosen. Transport event decoding extracted and exercised by the existing HID paths. Unified claims and service publication are pending. |
| USB-CAPABILITY-MODEL | PARTIAL | Contract defines controller grants, authenticated per-interface and per-endpoint handles, generation binding, quotas and revocation. Kernel implementation and negative tests are pending. |
| USB-BOOT-HANDOFF | BLOCKED | No transaction currently withdraws live filesystem references and fences the controller and all DMA before granting it to Ring 3. |
| USB-HID-INTEGRATION | PARTIAL | Transport-only prerequisite integrated. Class claims and composite interface lifecycle remain pending. |
| USB-STORAGE-MIGRATION | BLOCKED | Ring 3 controller grant and VFS provider admission are prerequisites. |
| USB-SAME-CONTROLLER-READ | BLOCKED | Nine baseline exclusion cases and the three-device baseline demonstrate exclusive ownership. A unified provider must bind the devices before a concurrent read/hash test can run. |
| USB-SAME-CONTROLLER-WRITE | BLOCKED | Unified read-only transport and lifecycle gates must pass first. |
| USB-HOTPLUG-LIFECYCLE | PARTIAL | Existing HID lifecycle is available. Shared lifecycle, outstanding request removal and replacement isolation depend on unified transport. |
| USB-DMA-SETTLEMENT | PARTIAL | Existing HID slot-disable fence and kernel USB provider retirement are path-specific. Generation-bound DMA settlement and owner-exit fencing are pending. |
| USB-OWNER-FAILURE | NOT_RUN | Unified grant and injected owner failure are pending. |
| USB-KEYBOARD-REGRESSION | PASS | Hosted HID tests pass. All native keyboard cases passed across the initial matrix and an isolated retry. The initial 4-vCPU desktop reactivation failure is recorded under DISPLAY-IPC-TIMEOUT. |
| DISPLAY-IPC-TIMEOUT | FAIL | Historical terminal command-output assertions failed at 1, 2 and 4 vCPUs. Two historical combined-device cases reached TTY but failed to reactivate the desktop. Root cause remains open. |
| ORDINARY-BOOT | PASS | Q35 PS/2 login, desktop activation and orderly ACPI S5 at 1, 2 and 4 vCPUs on the ordinary image. |
| PHYSICAL-QUALIFICATION | PARTIAL | Archived ISO hashes match. QEMU manual framebuffer capture and automatic no-COM1 retrieval passed on freshly built images. T440p mouse and Synaptics remain unresolved. ProDesk USB keyboard login is **NOT_RUN**. No HW-USB-04 physical run was performed. |

## Baseline and acceptance matrix

This matrix distinguishes positive legacy behavior from acceptance of the unified path. Prior hardware and QEMU results are preserved in [HW-INPUT-02](hw-input-02-qualification.md), [HW-INPUT-03](hw-input-03-qualification.md) and [USB storage](../storage/usb-storage.md).

| Case | Baseline evidence | Unified gate |
| --- | --- | --- |
| HID-only boot | Boot Mouse and USB-only graphical/TTY keyboard login passed. Keyboard matrix covered 1, 2 and 4 vCPUs. | BLOCKED on class claims |
| Storage-only boot | USB BOT transport and boot-discovered block registration passed in earlier disposable media tests. | BLOCKED on Ring 3 block provider |
| HID and storage cold | Kernel rejected multiple connected root ports, halted, released the BAR, and HID bound. Three-device USB keyboard/mouse/storage baseline also left storage unregistered. | BLOCKED |
| Mouse or keyboard hotplug while storage is active | Reserved BAR excludes Ring 3. Mouse case reproduced with one controller at all three CPU counts. | BLOCKED |
| Storage hotplug during desktop interaction | Existing HID controller has no MSC binding. Cold mouse with later storage reproduced at all three CPU counts. | BLOCKED |
| Concurrent HID with reads and writes | No joint transport. No new media data or hashes claimed. | BLOCKED |
| Repeated attach and removal, outstanding I/O, held modifier or button | Standalone HID detach and rebind and independent input state have historical passing cases. Unified teardown and storage-with-outstanding-TD cases remain pending. | BLOCKED |
| Multiple controllers | Dedicated-controller storage and HID passed in earlier testing. | NOT_RUN for unified authority |
| Composite HID | Hosted parser can select Boot interfaces from mixed descriptors. | NOT_RUN for claims and concurrent transfers on a composite device |
| Ordinary boot and orderly shutdown | Prior ordinary boot and independent S5 checks passed. | See native regression results |

Historical single-controller evidence in `target/hw-input-03-shared-matrix/` records nine 1/2/4-vCPU tests with one PCI function, `00:05.0`, and `qemu-xhci,id=hid,p2=2,p3=0`. QMP topology, slot and binding logs establish the owner in each case. Shutdown passes in those cases are separate from coexistence. The next unified gate must capture QMP `query-pci`, `info usb`, `info qtree`, and guest controller generations, class bindings, and VFS provider identity before/after each topology change. Use one xHCI function for all three devices in coexistence cells, disposable read-only media with a known payload and hash first, and compare exact guest readback and host media hashes. Require proven outstanding transfers before cancellation/removal tests. Qualify disposable writes, sync, independent host readback and guard-sector hashes only after read-only and lifecycle gates pass. Run applicable native cells at 1, 2 and 4 vCPUs.

A fresh three-device cold exclusion run at 1, 2 and 4 vCPUs used one `qemu-xhci,id=usb,p2=3,p3=0` PCI function at `00:04.0`, with mouse, keyboard and disposable read-only Mass Storage on root ports 1, 2 and 3. The kernel rejected the multi-device profile, confirmed controller halt and released BAR `0xfebd4000`. Ring 3 then took the same BAR and bound mouse and keyboard in slots 1 and 2. Storage never registered. The media SHA-256 matched before and after the matrix. This verifies the exclusion and unchanged test media. Storage transport and payload integrity remain **BLOCKED**. The first collection attempt expected a different QEMU `info usb` text format and failed its assertion. The corrected run verified the actual device entries and PCI/QOM topology. Reproduction script, command lines, topology, serial and hashes are under `target/hw-usb-04/`, with accepted guest evidence in `exclusion-verified/`.

## Fresh validation of the transport prerequisite

The ordinary default kernel and release HID service built with Cargo offline. The legacy kernel configuration passed `cargo check --offline -p sunlight-kernel --no-default-features`. The HID diagnostic configuration also passed target checking. All 14 hosted HID library tests passed, including type, slot, endpoint, TRB pointer and transfer residual checks. All 70 hosted block tests passed, including BOT/SCSI and partition validation. Both existing VFS ownership guards passed, reporting zero residual references and zero growth. Formatting and `git diff --check` passed. The archived HW-INPUT-03 ISO manifest verified all eight listed hashes.

Fresh ISO hashes and logs are under `target/hw-usb-04/`. The diagnostic checks used a separate serial-enabled capture image for compositor assertions and an auto-capture image for the no-COM1 viewer.

| Regression run | 1 vCPU | 2 vCPUs | 4 vCPUs |
| --- | --- | --- | --- |
| Ordinary Q35 boot, desktop and S5 | PASS | PASS | PASS |
| USB keyboard cold with rebind and desktop switch | PASS | PASS | FAIL first attempt, PASS isolated retry |
| USB keyboard runtime attachment, direct TTY login, mixed USB/PS/2 modifiers | PASS | PASS | PASS |
| USB mouse cold, login-time and desktop hotplug, motion, button edges, held-button removal and rebind | PASS | PASS | PASS |

The first mouse attempt used the ordinary image. All three guests reached the desktop. The button assertion timed out because the compositor edge trace is compiled out. All nine instrumented mouse cells passed the lifecycle checks and ACPI S5. Their serial records show the exact injected horizontal deltas of 15 and 35 with zero vertical movement, as well as button transitions. Manual framebuffer capture and automatic no-COM1 retrieval both passed at 1 vCPU. The 4-vCPU cold keyboard failure records USB attachment after rebind, Ctrl+F1 reaching TTY, and explicit F2 activation failure. The runner saw that guest-side failure while waiting for the success marker. The retry completed the reactivation and orderly shutdown. Evidence lives in `ordinary.log`, `keyboard.log`, `keyboard/4cpu-cold/serial.log`, `keyboard-retry.log`, `mouse.log`, `mouse/*/serial.log`, `manual-viewer.log` and `auto-viewer.log`.

The existing runners can repeat the regression checks against the two fresh images.

```sh
cargo test --offline -p sunlight-usb-mouse --target x86_64-unknown-linux-gnu --lib
python3 tools/test_hw_input_03_keyboard.py target/hw-usb-04.iso \
  --scenario cold hotplug tty mixed --out target/hw-usb-04/keyboard-rerun
python3 tools/test_hw_input_01.py target/hw-usb-04-diagnostic.iso --machine q35 \
  --topology mouse-cold mouse-login mouse --check-idle --out target/hw-usb-04/mouse-rerun
```

## Display IPC investigation

The final 1-vCPU terminal attempt under `target/hw-input-03-terminal-delivery/1cpu-desktop/` recorded USB keyboard readiness, a partial command in the Terminal framebuffer, and TTY's display request failure for label 1 with a 2000 ms deadline. Label 1 is the canonical keyboard event. TTY reaches display forwarding after receiving the event. The call accepts an SGP reply and clears the cached display capability on failure. The log conflates deadline, call error and unexpected reply. Display authenticates the TTY caller and, for text commits, queues text to the active focused window before replying. This localizes an observed failure to the forwarding path upstream of the Terminal/PTY consumer for that event. It leaves service scheduling, delivery or reply handling, and subsequent application behavior open. [TTY forwarding](../../services/tty_server/src/main.rs#L346) · [Display key handler](../../services/sunlight-display/src/main.rs#L9826)

The historical 2-vCPU shared case and 4-vCPU HID-only coexist case under `target/hw-input-03-keyboard-live/` both show keyboard route ready after rebind, Ctrl+F1 reaching TTY, and explicit F2 activation failure with TTY retaining the framebuffer. The keyboard-only switch passed across all historical CPU counts. Guest-side failure markers narrow the boundary beyond the harness wait. Display's activation reply follows framebuffer and compositor setup and encodes success. Logs do not distinguish request admission, scheduling delay, setup failure, contention or reply loss. A PTY failure alone cannot explain display activation. Storage was unregistered in the shared case and absent in the HID-only case. A separate diagnostic run can correlate TTY send, display receive, acknowledgment and client/PTY receipt with a matched PS/2 control and fixed tap timing. No scheduler, compositor or timeout changes were made. [Display activation](../../services/sunlight-display/src/main.rs#L10553) · [Historical terminal and reactivation evidence](hw-input-03-qualification.md#native-keyboard-results)

## Physical evidence

Retain HW-INPUT-03's USB, AUX, combined and auto diagnostic ISOs, checksums and no-COM1 capture retrieval procedures. The cold and runtime T440p attachment comparisons, authentic Synaptics packet acquisition and ProDesk USB-only keyboard login remain independent physical gates. There is no demonstrated causal link from the shared-controller limitation to the T440p mouse regression. [Capture and retrieval](hw-input-03-qualification.md#physical-capture-and-retrieval) · [Physical image artifacts](hw-input-03-qualification.md#physical-image-artifacts)
