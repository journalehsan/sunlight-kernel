# HW-USB-07 qualification

**PARTIAL**. The pre-probe firmware audit reproduced two distinct rejection
conditions. The independently launched `sunlightctl usb` client verified
native runtime single- and multi-block reads on the HW-USB-06 direct grant.
Stock SeaBIOS and OVMF both passed initial preparation in the audited Q35 TCG profile. Controller replacement remains blocked.

| Milestone | Status | Evidence or boundary |
| --- | --- | --- |
| USB-FIRMWARE-STATE-AUDIT | PASS | Q35 cold boot and QMP system reset with each of three firmware images. See register values below. |
| USB-FIRMWARE-HANDOFF-CONTRACT | PASS | Preparation authority, success criteria, and quarantine conditions are defined below. |
| USB-STANDARD-SEABIOS-TAKEOVER | PASS | Q35 takeover and the HW-USB-06 transport qualification passed at 1, 2 and 4 vCPUs. |
| USB-OVMF-TAKEOVER | PASS | Q35 takeover and the HW-USB-06 transport qualification passed at 1, 2 and 4 vCPUs. Independent runtime client cases also passed at 2 and 4 vCPUs. |
| USB-EXCLUSIVE-OWNERSHIP | PASS | Existing authenticated generation-one direct grant, one Ring 3 owner and one retained DMA allocation in the runtime image. |
| USB-RUNTIME-IPC | PASS | Native runtime discovery, copied reads and admission rejection passed. Native SCSI sense fault injection remains open. |
| USB-INDEPENDENT-DIAGNOSTIC-CLIENT | PASS | USB TTY starts independent native `sunlightctl usb` processes. The driver survives invocations and different runtime ranges. |
| USB-AUTHENTICATED-BLOCK-READ | PASS | Account-bound root TTY clients returned 512 and 1024 bytes with fixture-matching checksums. |
| USB-MULTI-CLIENT-READ | PASS | Concurrent independent clients passed at 1, 2 and 4 vCPUs. A longer earlier 1-vCPU attempt hit IPC deadlines. |
| USB-CLIENT-EXIT-SETTLEMENT | PASS | Native client exit and reap preceded hardware completion. The USB owner discarded the result. |
| USB-STORAGE-REMOVAL | PASS | OVMF runtime clients received Offline on in-flight removal and verified a read after reattachment at 2 and 4 vCPUs. |
| USB-CONCURRENT-HID-STORAGE | PARTIAL | Genuine HID completions overlap native bulk reads. The owner drains and forwards buffered HID in the service loop after the current BOT exchange. |
| USB-RUNTIME-STRESS | PASS | Stock SeaBIOS verified 100 stress reads at 1, 2 and 4 vCPUs. The 4-vCPU HID overlap and removal checks passed on retry. |
| USB-IDLE-CPU | PASS | Charged owner CPU time measured across quiet runtime-IPC intervals at 1, 2 and 4 vCPUs. |
| USB-CONTROLLER-FENCING | PASS | Independent runtime IPC reached a transport deadline and fenced at 1, 2 and 4 vCPUs on the clean direct profile. |
| USB-REPLACEMENT-OWNER | BLOCKED | Terminal grant and retained DMA backing persist after owner exit. |
| PROTECTED-FAT-SMOKE | PASS | Corrected assertions passed with the archived protected FAT guest ELF and newly generated fixtures. Original marker failure preserved. |
| HOSTED-VFS-BASELINE-FAILURE | FAIL | Isolated test reproduced the historical `None` unwrap at `file_channel.rs:108`. |
| VFS-OWNERSHIP-GUARDS | PASS | Fresh strict and no-growth source audits showed zero findings and zero growth. |
| ORDINARY-BOOT | PASS | Fresh ordinary Q35 boot, desktop, TTY and S5 at 1, 2 and 4 vCPUs. |
| INCUMBENT-STORAGE-REGRESSION | PASS | Fresh ordinary Q35 USB disk registration and S5 at 1, 2 and 4 vCPUs. HW-USB-06 lease-settlement evidence retained. |
| PHYSICAL-QUALIFICATION | NOT_RUN | See physical procedure below. |
| LIVE-OWNERSHIP-HANDOFF | BLOCKED | Mounted-filesystem withdrawal, authenticated MMIO revocation and platform DMA settlement remain open. |

## Read-only firmware audit

QEMU 11.1.3, Q35 with i8042 disabled, 1536 MiB, SATA CD-ROM ISO bootstrap,
one `qemu-xhci,addr=04.0,p2=3,p3=0` (PCI 1b36:000d), USB mouse on port 1,
USB keyboard on port 2 and a 4 MiB read-only raw USB Mass Storage device on
port 3. The audit ran at 1 vCPU. QMP `system_reset` repeated firmware boot in
the same process. This tests the platform reset model with the same devices
attached. OS-initiated reboot and physical warm reboot remain NOT_RUN.

| Firmware | PCI command / BAR0 | Operational state on both passes | Firmware ring and interrupt evidence |
| --- | --- | --- | --- |
| HW-USB-06 SeaBIOS rel-1.17.0, xHCI disabled | `0x0103`, BME clear, `0xfebd4000` | `USBCMD=0 USBSTS=1`, halted and ready, `CONFIG=0`, each `PORTSC=0x00020ee1` | CRCR, DCBAAP and interrupter 0 all zero. Direct admission accepted. |
| Stock SeaBIOS `Arch Linux 1.17.0-2-2` (package 1.17.0-2), `/usr/share/qemu/bios-256k.bin` | `0x0107`, BME set, `0xfebd4000` | `USBCMD=1 USBSTS=8`, running and ready, `CONFIG=0x40`, each `PORTSC=0x00000e03` | Cold CRCR `0x5ffdfc01`, DCBAAP `0x5ffdfd80`, ERSTSZ 1, ERSTBA `0x5ffdfd40`, ERDP `0x5ffdfa68`, IMAN 1 (IP set). Earliest rejection is the active-controller check. |
| OVMF Arch package `edk2-ovmf 202608-1`, `/usr/share/OVMF/x64/OVMF.4m.fd` | `0x0007`, BME set, `0xc000000000` | `USBCMD=0 USBSTS=9`, halted and ready with event-interrupt status set, `CONFIG=0x40`, each `PORTSC=0x00000e03` | Cold CRCR `0x5e220001`, DCBAAP `0x5e21f000`, ERSTSZ 1, ERSTBA `0x5e21f240`, ERDP `0x5e221e40`, IMAN 3 (IE and IP set). Earliest rejection is the programmed command ring or device context check. |

All firmware profiles exposed xHCI 1.0, CAPLENGTH `0x40`,
HCSPARAMS1/2/3 `0x03001040/0xf/0`, HCCPARAMS1 `0x00087001`, DBOFF
`0x2000`, RTSOFF `0x1000` and HCCPARAMS2 `0`. The extended capability
chain contains Supported Protocol entries at `0x20` and `0x30`. The USB2
entry covers ports 1–3 and the USB3 entry covers zero ports. There is no
USB Legacy Support capability in this topology, so USBLEGSUP semaphores
and USBLEGCTLSTS SMI controls are inapplicable. The three PCI capability
checks passed before the xHCI eligibility checks. The snapshot reports xHCI
interrupt state separately from PCI MSI/MSI-X enablement.

The kernel collected these snapshots using a temporary uncached alias before
the incumbent BAR sizing, reset, controller programming, transfer or block
registration. Incumbent probe messages follow the denied snapshots and
are absent for the direct reservation. Stock SeaBIOS xHCI setup enables PCI
bus mastering, resets the controller, creates the command/event/device
structures, starts the controller and keeps it running when devices are
found. Disabling firmware xHCI compilation removes that initialization. The
halted OVMF snapshot still contains firmware ring and context pointers, so
HCHalted alone does not identify a firmware-unused controller.
[SeaBIOS 1.17.0 xHCI source](https://github.com/qemu/seabios/blob/rel-1.17.0/src/hw/usb-xhci.c) · [QEMU USB emulation](https://www.qemu.org/docs/master/system/devices/usb.html) · [Serial evidence](../../target/hw-usb-07/)

Audit ISO SHA-256 `2321ddd7ad37a8319817d6f8884e648ddf6d260952ed606436ef91943b6df724`.
Firmware SHA-256 values:

- Stock SeaBIOS `b7dea28b1ab93d43f427232f5f6ab07c828fd97765d9b1daaf1b1712b39946e2`.
- OVMF `2a489a243844bc210f46c6d2093766830a97763ee1456ef83f8b3ae033f41f4c`.
- HW-USB-06 firmware `2804245026446f7250e3d2bb8acb4d7a2ca1edf6cafa5ae10746e30431e0dcc7`.

## Initial firmware takeover contract

1. Close controller admission by PCI identity, BDF and exact BAR before any
   incumbent writes. Require a resolved boot inventory with no filesystem,
   storage attachment or incumbent dependency for that controller. Reserve
   preparation authority in an exclusive private state. Operational BAR/DMA
   authority is published only after settlement.
2. Walk xHCI extended capabilities under validated bounds. If USB Legacy
   Support exists, assert the OS-owned semaphore, wait boundedly for firmware
   to release BIOS ownership, and settle the applicable firmware SMI sources
   using their documented enables and write-one-to-clear fields. An absent
   legacy capability still requires evidence about firmware access from the
   platform handover model. A stuck BIOS semaphore, unknown SMI ownership or
   inaccessible state blocks preparation.
3. Mask and settle the interrupt routes, including PCI INTx and any enabled
   MSI/MSI-X configuration. Prevent new submissions and observe endpoint and
   command settlement according to the platform's handover contract.
   Clear Run/Stop only when operational access is ready, then wait for
   HCHalted. Firmware ownership release does not establish a DMA barrier.
4. Fence PCI bus mastering after halt and read back PCI command. Require
   platform drainage of previously issued DMA accesses. Reset only a halted
   controller when the profile documents reset as safe. Wait boundedly for
   HCRST and CNR to clear, then verify halted state, inactive interrupts,
   and cleared command, device and interrupter references. Observe and
   validate PCI state again before operational publication. PCI BME readback
   and elapsed time do not establish drainage. A platform-specific emulation
   contract may establish it if the exact virtualization path demonstrably
   cancels all old endpoint activity and retires old DMA references.
5. On success, drop preparation mappings and publish the existing exact
   BAR grant to one embedded identity, with a new controller generation and
   freshly allocated transport state. A pre-preparation denial preserves the
   incumbent route under its existing checks. After any state-changing
   preparation operation, a failure, impossible readback, or timed-out
   transition must retain quarantine and keep any still-reachable backing
   pinned. Quarantine cannot trigger a fallback owner or a new grant.

The initial state audit made no controller writes. The separate
`SUNLIGHT_USB_FIRMWARE_QEMU=1` preparation option applies only to the
direct Q35 TCG profile, BDF 00:04.0 and the audited register signature,
including its lack of USB Legacy Support. The operator must use QEMU 11.1.3,
one of the recorded boot firmware images, and the emulated peripherals in
the harness. CPUID and PCI/MMIO identities are guards, not version or
peripheral attestation. Stock SeaBIOS enters the OS without continuing any
USB service via the firmware's SMI handler. OVMF's xHCI ExitBootServices
callback cancels the polling timer and halts the controller.

Preparation is serialized on the boot CPU before any incumbent probe of
the BDF. It masks INTx with MSI/MSI-X already inactive, clears Run/Stop
and xHCI interrupt enables, waits for HCHalted with CNR clear, and fences
PCI BME. In the exact QEMU model, HCRST executes synchronously within
the MMIO write handler. It clears DCBAAP before disabling slots, cancels
and unmaps old USB packets, removes endpoint retry timers, and discards all
event ring references. The emulated storage device drops its packet and
cancels the backend request. That cancellation chain and the absence of
physical USB passthrough supply the DMA boundary for this profile.
Each register wait uses the existing two-second TSC deadline. Preparation
verifies reset completion, cleared ring state, HCHalted,
CNR clear and interrupt settlement for all 16 interrupters. Only after
unmapping the private alias does boot re-enable BME for the new owner and
publish the existing grant. A failed state-changing preparation masks
the function, attempts to fence BME and stops boot in quarantine.
No replacement authority or buffer reclamation follows it. The direct
clean-controller path still runs without firmware preparation.
[xHCI 1.2 §§4.2, 5.2, 5.4.1–2 and 7.1](https://cdrdv2-public.intel.com/625472/625472_xHCI_Rev1_2b.pdf) · [QEMU 11.1.3 xHCI](https://raw.githubusercontent.com/qemu/qemu/v11.1.3/hw/usb/hcd-xhci.c) · [QEMU 11.1.3 emulated storage](https://raw.githubusercontent.com/qemu/qemu/v11.1.3/hw/usb/dev-storage.c) · [SeaBIOS 1.17.0 SMM](https://raw.githubusercontent.com/qemu/seabios/rel-1.17.0/src/fw/smm.c) · [EDK II xHCI ExitBootServices](https://raw.githubusercontent.com/tianocore/edk2/master/MdeModulePkg/Bus/Pci/XhciDxe/Xhci.c)

On systems without an IOMMU the authenticated Ring 3 controller service,
controller, and platform DMA behavior are trusted. A scoped CPU BAR mapping
cannot constrain bus-master accesses to the granted frames. After owner
failure the terminal record and DMA frames remain pinned. Native replacement
requires demonstrated prior MMIO revocation, interrupt settlement, controller
quiescence, platform DMA settlement, request and bounce-buffer reclamation,
and generation advancement. HW-USB-06's native owner exit and failed attempt
to launch a replacement remain in its own report.

## Runtime native path

`SUNLIGHT_USB_RUNTIME=1` enables the read-only endpoint on the eligible
direct controller path, including a successfully prepared firmware controller. Build without that variable to reproduce the
controller-local HW-USB-06 diagnostic. The native executable is the
existing embedded `sunlightctl`, running independently of the USB owner.

- `sunlightctl usb list` and `sunlightctl usb info PORT` report device identity
  (root port, USB VID:PID, LUN 0), logical blocks and logical block size.
- `sunlightctl usb read PORT LBA COUNT` copies the returned data through
  register IPC and prints requested/returned lengths, duration and FNV-1a.
  `verify PORT LBA COUNT HEX_FNV` checks the expected hash. `stress PORT LBA
  COUNT ITERATIONS` repeats and verifies a consistent result. `cancel PORT
  LBA COUNT` requests cancellation after a priming read for a throttled
  fixture.
- Kernel-supplied reply target matching authenticates the current call
  against a live UID 0 account session and process incarnation. The kernel
  validates the endpoint owner against the original controller grant. A
  nameserver SEND token confers discovery only. Ring 3 issues opaque device
  capabilities scoped to the authenticated process and controller and
  connection generations. Capability values and request IDs are monotonically
  assigned and stop at exhaustion. A port number is a discovery selector.
- The worker serializes BOT. Its copied response queue allows four client
  identities, one device grant and one request per client, 4096 bytes per
  request, 16 KiB total retained payload, and one 4096-byte local read
  buffer. Copies use aligned 32-byte chunks with explicit release. Unreleased
  results expire after ten seconds. The driver checks nonzero block count,
  length multiplication, LBA addition and capacity before submission. The
  driver retains per-device BOT tag and recovery state across requests.
- A cancel suppresses delivery while a running BOT exchange reaches terminal
  state. There is no client-driven release of a DMA buffer. Device removal
  returns Offline and permits DMA-area reuse only after slot settlement.
  Existing per-TD 1000 ms timeouts cause fencing and retain the controller DMA.
  Service exit drops IPC endpoints and software results. The terminal hardware
  grant survives service exit. A late result for an exited client is
  discarded after revalidating its identity. No runtime operation publishes
  a VFS block device, registers a parent, mounts a filesystem or writes media.

## Reproduction

```sh
SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 \
  cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 \
  bash tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel target/hw-usb-07/audit.iso
python3 tools/test_hw_usb_06.py target/hw-usb-07/audit.iso target/hw-usb-07/seabios \
  --cpus 1 --firmware /usr/share/qemu/bios-256k.bin --audit
python3 tools/test_hw_usb_06.py target/hw-usb-07/audit.iso target/hw-usb-07/ovmf \
  --cpus 1 --firmware /usr/share/OVMF/x64/OVMF.4m.fd --audit
python3 tools/test_hw_usb_06.py target/hw-usb-07/audit.iso target/hw-usb-07/clean \
  --cpus 1 --firmware target/hw-usb-06/seabios-rel-1.17.0/out/bios.bin --audit

SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 \
  cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 \
  bash tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel target/hw-usb-07/runtime.iso
python3 tools/test_hw_usb_06.py target/hw-usb-07/runtime.iso target/hw-usb-07/runtime-matrix \
  --runtime --takeover --cpus 1 2 4 --firmware /usr/share/qemu/bios-256k.bin
```

The reproducible read-only fixture SHA-256 is
`feb47c8a8a2c0fb94812b82a1993ed70767c03a51342cb7e077db407820ecffa`. The
per-case command, PCI and USB topology, serial logs and before/after hashes
are under `target/hw-usb-07/`. The initial runtime guest observed USB
`46f4:0001`, 8192 logical blocks of 512 bytes, generation 1 for the controller,
and generation 3 for the storage connection. The USB TTY ran separate
`sunlightctl` instances at PIDs 40–46. LBA 0 checksums were
`70fefb7cf41b6d25` (one block) and `339f9cbf8622f125` (two blocks). The
first idle-backend reads rounded to 0 ms at the guest's 10 ms clock
resolution. The first cancellation attempt raced a completed command and
returned Stale. That failed attempt is retained. [Initial runtime logs](../../target/hw-usb-07/runtime-r2/1cpu/)

## Native measurements

The standard-firmware transport ISO SHA-256 is
`7a6174c5109562ad395528a25e05a8e627fc12eb11f88ffce36fc2dc9bef2d0e`.
It enables firmware preparation and exercises the established controller-local
read diagnostic so the firmware matrix is independent of the client matrix.
The standard-firmware runtime ISO SHA-256 is
`8f5d998322f575acbca7d430740313248ce977368014cfeb26b7484c3ea2fab0`.
An additional lifecycle image with widened client IPC deadlines and more
negative probes has SHA-256
`daa46cbacd71952491b55ee04b701b759af6c1eb268532f23308007f2a953df1`.

```sh
SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 \
  env -u SUNLIGHT_USB_RUNTIME cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 \
  bash tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel target/hw-usb-07/firmware-transport.iso
python3 tools/test_hw_usb_06.py target/hw-usb-07/firmware-transport.iso target/hw-usb-07/firmware-ovmf \
  --takeover --cpus 1 2 4 --firmware /usr/share/OVMF/x64/OVMF.4m.fd
python3 tools/test_hw_usb_06.py target/hw-usb-07/firmware-transport.iso target/hw-usb-07/firmware-stock \
  --takeover --cpus 1 2 4 --firmware /usr/share/qemu/bios-256k.bin
```

The measured ownership transition was exclusive boot preparation, BME
fenced and rings cleared, private alias removed, controller reserved before
the legacy probe, authenticated PID 9/incarnation 56/address space 36
generation-one claim, and one 13-page retained DMA allocation. Both HID
devices used endpoint `0x81`/DCI 3 in their own slots. The storage interface
used `0x81`/DCI 3 and `0x02`/DCI 4 in slot 3. The 1-, 2- and 4-vCPU stock SeaBIOS
and OVMF transport cases passed graphical and TTY login, motion and button edges,
HID hotplug, single- and multi-block verification, HID overlap, removal
during a pending read, reconnection, and guest ACPI S5. Explicit
cancellation and storage-removal errors also passed via independent runtime
clients on OVMF at 2 and 4 vCPUs. An earlier 1-vCPU OVMF attempt copied
correct fixture bytes but lost a keystroke while typing the expected hex
checksum. The harness rejected the mistyped command.
[Stock SeaBIOS transport](../../target/hw-usb-07/firmware-stock/) · [OVMF transport](../../target/hw-usb-07/firmware-ovmf/) · [Runtime logs](../../target/hw-usb-07/takeover-ovmf/)

The stock SeaBIOS 1-vCPU stress loops produced 50 verified 512-byte reads
from LBA 0 and 50 verified 1024-byte reads from LBA 1 in separate native
processes. Inside these loops there were 100 completed, zero cancelled,
zero failed and zero rejected reads. They copied 76,800 bytes in
24,620 guest ms, about 3.12 kB/s with the four IOPS fixture throttle.
The LBA 1 checksum was `1541a0a60f4c3b25`. An additional probe rejected
malformed counts, an invalid device capability, count overflow and a
client that dropped UID 0. Two additional clients issued overlapping
reads and produced four successful completions before hitting bounded IPC
deadlines. That longer parallel attempt failed. The log contains no
duplicate completion ID. The fixture hash matched at guest termination.
[Stress and first parallel attempt](../../target/hw-usb-07/stock-matrix/1cpu/)

The passing 2-vCPU stock SeaBIOS suite returned 121 verified successful
reads totaling 95,232 bytes, one explicit cancellation with zero delivered
bytes, and one in-flight removal reported Offline. A separate request
was abandoned by the exiting client and one stale connection capability
was rejected after reconnect. The harness rejected three invalid ranges or
sizes and the probe recorded four more rejections. Its two 50-read
batches took 12,210 ms and 12,250 ms. Independent clients PIDs 49 and 50
each completed five additional reads. The suite reached S5 with the fixture
unchanged and no duplicate completion ID. The final clean-profile 1-vCPU
lifecycle reproduced client exit before the bulk completion, cancellation,
removal, reconnect, stale-capability rejection and two parallel clients.
Its probe additionally tested the LBA addition overflow and oversize count.
[Stock 2-vCPU mixed run](../../target/hw-usb-07/stock-matrix/2cpu/) · [Final 1-vCPU lifecycle](../../target/hw-usb-07/final-lifecycle/1cpu/)

The final stock SeaBIOS 1-vCPU run completed 113 verified reads (89,088
bytes), one logical cancellation, one in-flight removal and one abandoned
request. The 100-read portion copied 76,800 bytes in 24,650 guest ms.
Successful reads took 0–260 ms with a median of 220 ms. The two independent
parallel clients completed, and the guest reached S5 with the original
fixture hash. The 4-vCPU stock run completed all 100 stress reads in
24,760 guest ms, ten additional parallel-client reads, client exit,
stale-capability rejection and cancellation. The first overlap assertion
missed its timing window. The retry sent mouse movement and keyboard
transitions across eight reads, observed overlaps for both HID slots,
returned Offline for in-flight removal, verified the reconnected device,
and reached S5. Both 4-vCPU fixtures remained byte-identical. These three
runs recorded zero duplicate completion IDs.
[Final stock 1 vCPU](../../target/hw-usb-07/final-stress/1cpu/) · [Stock 4-vCPU stress](../../target/hw-usb-07/stock-matrix/4cpu/) · [Stock 4-vCPU retry](../../target/hw-usb-07/stock-4-retry/4cpu/)

QMP injected mouse and keyboard during a pending runtime bulk TD. The
2-vCPU OVMF mouse completion at 72,770 ms reached the input route at
72,980 ms. The corresponding 4-vCPU timestamps were 77,300 and 77,320 ms.
The final clean-profile 1-vCPU timestamps were 100,270 and 100,390 ms.
These samples include the wait for the storage operation before forwarding
buffered input. A native hardware SCSI sense/stall injection case remains
NOT_RUN.
[OVMF 2 vCPU](../../target/hw-usb-07/takeover-ovmf/2cpu/serial.log) · [OVMF 4 vCPU](../../target/hw-usb-07/takeover-ovmf/4cpu/serial.log) · [Clean profile 1 vCPU](../../target/hw-usb-07/final-lifecycle/1cpu/serial.log)

Unloaded transfers often measured 0–10 ms at 10 ms clock resolution.
The stock SeaBIOS 1-vCPU runtime case recorded 0–260 ms with a median of
210 ms across its 106 successful reads. The OVMF 2-vCPU runtime case
completed four 1024-byte reads in 700 ms and the 4-vCPU case in 780 ms
under the same intentional throttle. These are measurements, with no
performance pass threshold.

| Runtime case | No-request sample wall time | Controller service CPU time |
| --- | ---: | ---: |
| Stock SeaBIOS, 1 vCPU | 2010 ms | 19.083 ms |
| OVMF, 2 vCPUs | 2020 ms | 66.469 ms |
| OVMF, 4 vCPUs | 2010 ms | 196.738 ms |

These are scheduler-charged samples during startup with no runtime block
requests. The USB owner uses a 10 ms IPC receive deadline when idle.
They include periodic HID work and varying host TCG contention. The fixed
slot and copy buffer limits prevent request-dependent allocation growth in
the service. Longer-running system-wide resource measurements remain open.

The clean-profile runtime fencing matrix used `--runtime --timeout` and
the real QEMU block backend at 128 B/s. Each cell verified one initial
1024-byte read, returned Timeout with zero bytes on the next request,
detached both HID routes, retained a single DMA allocation and preserved
the fixture. The harness stopped the fenced guests. The final runtime image repeated the 1/2/4-vCPU run
and watched five more seconds without a late successful completion.
Native reassignment remains blocked. [Initial runtime fencing](../../target/hw-usb-07/runtime-r3-fence/) · [Final runtime fencing](../../target/hw-usb-07/final-fence/)

The owner-exit case used PS/2 to keep the TTY available after terminating
the USB service. The client discovered the disk before SIGKILL. After PID 9
was reaped, a fresh client reported that the authenticated endpoint was
unavailable. The kernel had published one controller grant and one retained
DMA allocation, and the guest reached S5 with an unchanged fixture. This
case exercised idle service exit. Service death during a hardware transfer
and replacement-owner admission remain unqualified.
[Owner-exit run](../../target/hw-usb-07/final-owner-exit/1cpu/)

The separate runtime lifecycle and stress commands used the following
profiles. Omitting `--lifecycle` runs the transport and read cases without
the additional admission, client-exit and parallel-child probes.

```sh
python3 tools/test_hw_usb_06.py target/hw-usb-07/takeover.iso target/hw-usb-07/stock-matrix \
  --runtime --lifecycle --stress 100 --cpus 1 2 4 --firmware /usr/share/qemu/bios-256k.bin
python3 tools/test_hw_usb_06.py target/hw-usb-07/final-runtime.iso target/hw-usb-07/final-lifecycle \
  --runtime --lifecycle --cpus 1 --firmware target/hw-usb-06/seabios-rel-1.17.0/out/bios.bin
python3 tools/test_hw_usb_06.py target/hw-usb-07/final-runtime.iso target/hw-usb-07/final-fence \
  --runtime --timeout --cpus 1 2 4 --firmware target/hw-usb-06/seabios-rel-1.17.0/out/bios.bin
python3 tools/test_hw_usb_06.py target/hw-usb-07/final-runtime.iso target/hw-usb-07/final-stress \
  --runtime --takeover --lifecycle --stress 100 --cpus 1 --firmware /usr/share/qemu/bios-256k.bin
python3 tools/test_hw_usb_06.py target/hw-usb-07/final-runtime.iso target/hw-usb-07/stock-4-retry \
  --runtime --takeover --cpus 4 --firmware /usr/share/qemu/bios-256k.bin
python3 tools/test_hw_usb_06.py target/hw-usb-07/final-runtime.iso target/hw-usb-07/final-owner-exit \
  --runtime --owner-exit --cpus 1 --firmware target/hw-usb-06/seabios-rel-1.17.0/out/bios.bin
```

## Protected FAT and baseline preservation

The protected build enters the SettleShutdown service continuation before
the generic syscall log line. The continuation itself enters ACPI S5 only
after successful pre-S5 inventory validation. The historical harness
required the generic fallthrough message from a different branch. The
corrected smoke requires the login-screen request, both active lease
identities, ordered per-lease synchronize and release, successful service
settlement, both parents vacant with no references to outstanding work, then
the kernel's settlement confirmation before the first S5 write. It retains
ACPI entry, guest exit, fsck, byte comparison and fixture payload checks.
The archived ELF passed the corrected guest run. The first sandboxed launch
could not bind a private QMP socket. [Old result](../../target/hw-usb-06/protected-fat-retry.log) · [New result](../../target/hw-usb-07/protected-fat-retry.log) · [New guest evidence](../../target/hw-usb-07/protected-fat-retry/)

Both protected FAT fixture hashes matched their originals. Boot SHA-256 is
`7e2e57145bec614bf81d926df2ff7b26be4658927515b219375d482d055601d7` and
the second disk SHA-256 is
`32d8593185276f2022fef863c9dd076381d21227cba1bc87ae813d422b1afa73`.

Fresh hosted USB tests passed 14 driver tests, 72 block tests and both grant tests. The
isolated hosted VFS test reproduced its historical failure and both source
ownership guards passed. The HW-USB-06 baseline retains its graphical and
TTY input, HID/USB–PS/2 coexistence, native verified reads, 50 reads plus 50
cancellations, 1/2/4-vCPU timeout fence, unchanged read-only fixtures and
incumbent/ordinary shutdown results. Fresh ordinary Q35 regressions passed all six
diskless/storage cells at 1, 2 and 4 vCPUs. The ordinary ISO SHA-256 was
`6d29379506d088c6c955af42935a01de30c24ec6edbf8e5cb2c302ae6c384187`.
The no-default-features check passed. Historical display IPC and desktop
reactivation failures remain recorded. [HW-USB-06 qualification](hw-usb-06-qualification.md) · [Host test logs](../../target/hw-usb-07/)

## Physical preparation

The opt-in images built with both Q35 ownership options disabled are
`target/hw-usb-07/physical-auto-final.iso` (SHA-256
`d84aca25ede06bec7202b3383a7ca9e58a4109c41d022bc6012893a733da49c0`) and
`target/hw-usb-07/physical-both-final.iso` (SHA-256
`d5cc5ad521d1cd3a1253647d9e1e2ffc558dbbc253a55f10ca5932b735440b0c`).
The automatic viewer passed in QEMU and showed the pre-probe firmware
snapshot without the COM1 capture mirror.
[Viewer log and OCR evidence](../../target/hw-usb-07/physical-viewer/)

Use the existing HW-INPUT-03 USB/AUX or auto diagnostic build with
`SUNLIGHT_INPUT_DIAGNOSTICS=1`, `SUNLIGHT_INPUT_CAPTURE=usb` (or `aux`,
`both`, `auto`) at ISO creation, and standard ownership policy. Record
revision, system model, firmware version and boot mode. Preserve the
no-COM1 viewer workflow (Ctrl+Alt+F9 mark, Ctrl+Alt+F10 freeze,
Ctrl+Alt+F8 view, photograph all pages and drop counts). The physical diagnostic build samples the PCI command and first page of
the decoded xHCI BAR before the incumbent probe. The snapshot reports when
the interrupter is outside that window. Its viewer uses the ordinary
ownership policy. The Q35-specific preparation and runtime storage paths
remain scoped to the emulation profile. [Viewer and retrieval](hw-input-03-qualification.md#physical-capture-and-retrieval)

- **ThinkPad T440p — NOT_RUN.** Capture available firmware and initial xHCI
  routing diagnostics, boot with the USB mouse disconnected, and log in using
  PS/2. Mark and attach the USB mouse without moving it. Capture enumeration
  and first reports, then record movement and left/right press and release.
  Repeat with the same mouse and port attached before power-on. Collect
  Synaptics movement and mechanical clicks separately with AUX capture.
  Test TrackPoint movement and buttons in an independent marked segment.
- **HP ProDesk — NOT_RUN.** Boot with USB keyboard and mouse attached and
  capture available firmware and initial controller diagnostics. Attempt USB
  graphical login, shortcuts and session switches. Mark pointer movement and
  press/release tests. Run a read-only storage test only after physical
  ownership and platform settlement gates are independently established.

## Changes and independent deferrals

Firmware audit and IPC authentication are in `kernel/src/usb_storage.rs`,
`kernel/src/usb_xhci.rs`, `kernel/src/arch/x86_64/syscall.rs`, `kernel/src/ipc/mod.rs` and
`kernel/src/usb_direct_grant.rs`. The wire contract is
`ipc/src/usb_storage.rs` and its syscall declaration is in `ipc/src/lib.rs`.
The Ring 3 service changes are in `services/sunlight-usb-mouse/src/main.rs`,
`storage_ipc.rs`, `usb_mouse.rs`, and `usb_mouse/storage.rs`. Reusable
BOT state is in `sunlight-block/src/usb_msc.rs`. The independent client is
in `services/sunlightctl/src/usb_storage.rs` and its command dispatch in
`services/sunlightctl/src/main.rs`. The build hook is `kernel/build.rs`.
The harnesses are `tools/test_hw_usb_06.py` and
`tools/test_vfs_protected_boot_poweroff.py`.

Writable storage, production block publication and production VFS mounting,
mounted-filesystem withdrawal, live handoff, platform DMA settlement, full
authenticated MMIO revocation, incumbent kernel storage removal, USB Attached
SCSI, physical T440p mouse repair, Synaptics click qualification, and ProDesk
qualification remain independently tracked.
