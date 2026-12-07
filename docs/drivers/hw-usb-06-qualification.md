# HW-USB-06 qualification

**PARTIAL**. The opt-in Q35 profile runs native Ring 3 USB HID and read-only
Mass Storage on one xHCI controller at 1, 2, and 4 vCPUs. The qualification
uses ISO bootstrap, QEMU 11.1.3, firmware built with xHCI initialization
disabled, and disposable read-only media. The initial controller grant is terminal for the
current boot. Live handoff and owner reassignment remain blocked.

| Milestone | Status | Evidence or boundary |
| --- | --- | --- |
| USB-DIRECT-CLAIM-ELIGIBILITY | PASS | The qualification build checks boot mount policy, PCI identity, initial halted controller state, clear command/device rings and inactive MSI/MSI-X. Stock SeaBIOS failed the initial-state check and the incumbent probe ran. |
| USB-EXCLUSIVE-INITIAL-GRANT | PASS | Native grant for embedded USB service PID 9, incarnation 56, address-space generation 36, controller generation 1. Host cases cover denial for absent authentication, duplicates, stale PID/incarnation/address space, wrong MMIO range and repeated DMA allocation. The grant uses polling and masks INTx. |
| USB-LEGACY-PROBE-EXCLUSION | PASS | Boot excludes 00:04.0 before incumbent PCI or controller writes. Direct traces contain no incumbent probe or registered USB block parent. |
| USB-RING3-BULK-TRANSPORT | PASS | Bulk-IN address 0x81 DCI 3 and bulk-OUT address 0x02 DCI 4 use independent producer rings. Transfer results match slot, endpoint and TRB pointer and validate the residual. |
| USB-RING3-MASS-STORAGE-BOT | PARTIAL | Native SCSI-transparent BOT, GET_MAX_LUN and serialized exchange pass on QEMU. Hosted BOT tests cover invalid CSWs, failed phases, stalls and bounded recovery. Native stall/reset fault injection remains open. |
| USB-SCSI-CAPACITY | PASS | Native READ CAPACITY (10) reports 8192 logical blocks of 512 bytes. Hosted cases exercise the 16-byte capacity command and rejection of overflowing capacity. |
| USB-SCSI-READ | PASS | Native READ (10) reads one and two known blocks. The hosted extended-capacity fixture exercises READ (16) at the 32-bit LBA boundary. |
| USB-STORAGE-DIAGNOSTIC-CLIENT | PARTIAL | The authenticated controller process runs a local diagnostic when a BOT device binds. It reports identity, errors, geometry and FNV-1a checksums. SUNLIGHT_USB_DIAG_LBA and SUNLIGHT_USB_DIAG_BLOCKS select the range at build time and limit reads to one 4096-byte DMA buffer. A separate capability-scoped IPC client and runtime selection are pending. |
| USB-SAME-CONTROLLER-ENUMERATION | PASS | QMP shows three genuine devices on one target PCI function. Mouse slot 1 port 1, keyboard slot 2 port 2 and storage slot 3 port 3. |
| USB-SAME-CONTROLLER-HID-STORAGE-READ | PASS | USB keyboard graphical login, mouse motion and buttons, and verified single/multiple block reads passed on the same controller. |
| USB-CONCURRENT-HID-STORAGE | PASS | Native routing recorded a genuine mouse completion during an outstanding bulk read. Keyboard login and rebind were exercised separately. |
| USB-STORAGE-HOTPLUG | PASS | Native disconnect and attach while both HID interfaces were bound. Reused storage slot 3 acquires a new device generation. Both HID devices rebind with storage attached. |
| USB-STORAGE-REMOVAL | PASS | Native device deletion during an outstanding bulk read stops the exchange with Offline. The controller disables the slot before reusing its DMA area, then a later generation reads the fixture again. |
| USB-DMA-LIFECYCLE | PARTIAL | Native timeout fencing passes at 1, 2, and 4 vCPUs. Slot settlement and reuse pass, including 100 mixed transactions at 1 vCPU. Direct controller DMA is pinned through process teardown by design. Platform-wide DMA drainage and reclamation remain open. |
| USB-OWNER-FAILURE | PARTIAL | The kernel retains the exclusive grant and DMA backing when the owner dies or execs. Hosted admission tests exercise stale identities. Native SIGKILL and process reap were observed. Launch of a replacement from the shell did not reach the claim syscall. |
| USB-INPUT-REGRESSION | PARTIAL | Direct input, ordinary legacy USB coexistence, and USB/PS/2 aggregation pass at 1, 2, and 4 vCPUs. Historical display IPC and desktop-reactivation failures remain open. |
| INCUMBENT-STORAGE-REGRESSION | PASS | Fresh ordinary ISO at 1, 2, and 4 vCPUs registered the incumbent 131072-sector USB disk, settled its VFS lease and entered ACPI S5. |
| HOSTED-VFS-BASELINE-FAILURE | FAIL | Before edits, the isolated hosted test reproduced the None unwrap at services/vfs_server/src/runtime/tests/file_channel.rs:108. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict and no-growth source audits report zero references and zero growth. |
| ORDINARY-BOOT | PASS | Fresh diskless Q35 ISO and incumbent USB storage boot with PS/2 login, graphical-to-TTY switching and orderly shutdown at 1, 2, and 4 vCPUs. |
| LIVE-OWNERSHIP-HANDOFF | BLOCKED | Mounted-filesystem withdrawal, authenticated MMIO revocation and platform DMA settlement remain independent gates. |
| PHYSICAL-QUALIFICATION | NOT_RUN | T440p mouse and Synaptics click, and ProDesk keyboard remain open. |

## Ownership and failure boundaries

The default configuration continues to use the incumbent USB storage probe.
The qualification environment variable SUNLIGHT_USB_DIRECT_QEMU=1 selects
QEMU xHCI 1b36:000d at BDF 00:04.0. The C2I1-family bootstrap must
parse successfully and contain only its RAMFS root and optional compiled
VirtIO bootfs entry. Additional or ambiguous boot attachments preserve
incumbent probing. Presence of an attached USB disk does not enter the
decision. The non-C2I1 build has no direct boot-policy approval. The existing
[boot inventory and withdrawal contract](hw-usb-05-architecture.md) covers
other configurations.

The kernel checks initial state using a temporary uncached mapping and
removes that mapping before reserving the direct path. There is no incumbent
probe, registered parent, competing USB interrupt route or kernel transfer
to settle on the eligible controller. The owner checks readiness and performs
the xHCI halt/reset sequence in Ring 3. The grant binds the embedded root
service to one exact BAR and one bounded DMA allocation, using the PID,
incarnation and address-space generation. The original authority is never
made available to a second process. If a timeout leaves DMA uncertain, the
driver fences new controller submissions and the kernel retains the backing
frames for the boot. The Q35 qualification does not use an IOMMU.

Storage reuses the HID transport's event ring and per-slot state. The BOT
adapter obtains only its bound EP0/bulk endpoint identities inside the
controller process. It verifies connection generation and port state and
blocks subsequent transfers after removal or timeout. EP0 handles GET_MAX_LUN
and the BOT recovery requests. The read-only class issues INQUIRY, TEST UNIT
READY, REQUEST SENSE, READ CAPACITY and READ CDBs and has no VFS or production
block registration route. The initial binding profile supports a single
USB2 high-speed transparent SCSI BOT interface and LUN 0. [USB-IF BOT specification](https://www.usb.org/sites/default/files/usbmassbulk_10.pdf) · [T10 SBC draft](https://t10.org/ftp/t10/document.05/05-344r0.pdf#page=70)

## Reproduction and evidence

    CARGO_NET_OFFLINE=true SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 cargo build --offline -p sunlight-kernel
    SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 bash tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel target/hw-usb-06/final-source.iso
    python3 tools/test_hw_usb_06.py target/hw-usb-06/final-source.iso target/hw-usb-06/final-source --firmware target/hw-usb-06/seabios-rel-1.17.0/out/bios.bin

The test firmware is SeaBIOS rel-1.17.0 with make defconfig, followed by
replacing CONFIG_USB_XHCI=y with # CONFIG_USB_XHCI is not set in .config
and running make -j4. Its binary SHA-256 is
2804245026446f7250e3d2bb8acb4d7a2ca1edf6cafa5ae10746e30431e0dcc7.
The stock SeaBIOS test exposed an active controller and the direct grant
was denied at 1, 2 and 4 vCPUs. [SeaBIOS 1.17.0 source](https://github.com/qemu/seabios/tree/rel-1.17.0) · [Rejection logs](../../target/hw-usb-06/direct/)

The final direct ISO SHA-256 is
1277e3c4efa1abbaef22fa3678d0235b996f860ca2b74aa403e312ad462a6587.
The QEMU harness records the full invocation and QMP topology in each run
directory. Q35 disables i8042, boots the ISO from the emulated SATA CD-ROM,
and wires usb-mouse, usb-kbd, and usb-storage to USB2 ports 1, 2, and 3
on exactly one qemu-xhci,addr=04.0,p2=3,p3=0. BAR0 is
0xfebd4000–0xfebd7fff. HID interfaces 0 use Interrupt-IN 0x81 DCI 3
in their own slots. The storage interface 0 uses Bulk-IN 0x81 DCI 3 and
Bulk-OUT 0x02 DCI 4. The QMP block graph opens an independent 4 MiB raw
image read-only and limits reads to four IOPS to provide an observable
pending transfer window for concurrent HID and cancellation.

The read-only fixture SHA-256 is
feb47c8a8a2c0fb94812b82a1993ed70767c03a51342cb7e077db407820ecffa.
LBA 0 checksums are 70fefb7cf41b6d25 for one block and
339f9cbf8622f125 for two blocks. The harness asserts both the guest
payload pattern and checksums, and records the media SHA-256 before and after
each run. After generation 3 binds at boot, mouse and keyboard respectively
rebind as generations 4 and 5, storage rebinds as generation 6, generation 7
is removed during a pending multi-block read and generation 8 completes the
read. All three guests reached ACPI S5. [Matrix log](../../target/hw-usb-06/final-source-qemu.log) · [Per-case evidence](../../target/hw-usb-06/final-source/)

Host commands and outcomes:

- cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-usb-mouse -p sunlight-block --lib passed 14 HID/transfer-event and 72 block tests. [Host log](../../target/hw-usb-06/host-final.log)
- rustc --edition 2021 --test kernel/src/usb_direct_grant.rs -o target/hw-usb-06/grant-test and target/hw-usb-06/grant-test passed both authorization tests. [Host grant log](../../target/hw-usb-06/grant-host.log)
- cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-vfs-server --lib boot_root_seed_precedes_registration_and_writable_service_publication reproduced the previously failing hosted test before changes. [Pre-change log](../../target/hw-usb-06/vfs-before.log)
- python3 tools/audit_vfs_cutover.py --check and python3 tools/audit_vfs_cutover.py --no-growth both passed.

## Stress and regressions

    python3 tools/test_hw_usb_06.py target/hw-usb-06/qualified.iso target/hw-usb-06/stress-settle --firmware target/hw-usb-06/seabios-rel-1.17.0/out/bios.bin --cpus 1 --stress 100
    python3 tools/test_hw_usb_06.py target/hw-usb-06/final-source.iso target/hw-usb-06/timeout-matrix --firmware target/hw-usb-06/seabios-rel-1.17.0/out/bios.bin --timeout
    python3 tools/test_hw_input_03_keyboard.py target/hw-usb-06/ordinary.iso --out target/hw-usb-06/input-regression --cpus 1 2 4 --scenario coexist mixed
    python3 tools/test_hw_input_01.py target/hw-usb-06/ordinary.iso --out target/hw-usb-06/regression --machine q35 --topology ordinary storage
    cargo check --offline -p sunlight-kernel --no-default-features
    cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-vfs-server --lib

- The 1-vCPU stress case completed 50 verified multi-block reads and cancelled
  50 pending reads in 100 attach/remove transactions. The run reached S5 and
  the fixture hash matched before and after. The stress ISO SHA-256 is
  b94d0f47cafe1d86159a13d9238ea20377352a7bd5e0587aebef0c07f80ba497.
  The initial stress launch missed
  the HID overlap window. A separate two-IOPS retry fenced the controller
  after its second cancellation; the passing run used four IOPS and allowed
  the driver to progress teardown between transactions. [Stress results](../../target/hw-usb-06/stress-settle/1cpu/stress.json) · [Initial attempt](../../target/hw-usb-06/stress.log) · [Earlier retry](../../target/hw-usb-06/stress-retry/1cpu/serial.log)
- The native read deadline test passed at 1, 2, and 4 vCPUs. QEMU throttled
  the genuine read-only block backend to 128 bytes/s. The first read
  completed, the second timed out, and the driver fenced the controller
  and detached its HID routes. No late read result was published, no
  second DMA allocation was recorded, and every fixture hash matched.
  A preliminary blkdebug attempt did not delay the transfer.
  [Timeout matrix](../../target/hw-usb-06/timeout-matrix.log) · [Per-case evidence](../../target/hw-usb-06/timeout-matrix/)
- Ordinary USB HID coexistence and mixed USB/PS/2 input passed at all
  three vCPU counts, including keyboard hotplug and session reactivation.
  [Input regressions](../../target/hw-usb-06/input-regression.log)
- The ordinary build and no-default-features check passed. All six Q35
  regression cases passed graphical login, PS/2 session switching and S5.
  Incumbent storage cases confirmed VFS settlement before S5. The incumbent
  harness used writable disposable FAT images. The fixture changed
  consistently in the three runs. The ordinary ISO SHA-256 is
  0137819171ac2ae8663d1d86196ccf75502835f6f3f59cc4580213d69d023b44.
  The writable fixture went from SHA-256
  402c32f3de051039cf0907d32cfd20dab8a7bae40fe71bd2ea636231589ae5ed to
  854d8974b48c818dd7c65aef00f72558881d62923cfcd23c6017881fe0dbaa7a.
  [Regression matrix](../../target/hw-usb-06/regression.log) · [Feature check](../../target/hw-usb-06/kernel-no-default.log)
- The protected FAT smoke script reached both lease commits, login-screen
  shutdown, settlement, and S5. Its assertion for the historical
  shutdown-syscall message failed. Both images matched their original bytes
  and passed fsck.fat -n. This records the observed path and leaves the
  smoke script result FAIL. The earlier sandboxed launch was unable to
  bind its Unix QMP socket. [Harness output](../../target/hw-usb-06/protected-fat-retry.log) · [Guest serial](../../target/hw-usb-06/protected-fat-retry/serial.log) · [FAT and hash verification](../../target/hw-usb-06/protected-fat-verification.log)
- The post-change hosted VFS suite finished with 99 passes and the same
  isolated failure. [Post-change VFS log](../../target/hw-usb-06/vfs-after.log)
- A 1-vCPU owner-failure attempt used PS/2 to send SIGKILL to the authenticated
  service after the read probe. The kernel logged process reap for PID 9.
  The shell could not launch the service from its embedded path, which left
  native replacement admission untested. [Owner-failure serial](../../target/hw-usb-06/owner-failure/serial.log)

## Preserved baseline and deferrals

HW-USB-05 remains **PARTIAL**. Four focused incumbent xHCI register checks
passed. Ordinary diskless ISO and incumbent USB storage shutdown passed at
1, 2 and 4 vCPUs. In the previous same-controller matrix both HID devices
bound and storage stayed unregistered. The historical fixture hashes, VFS
withdrawal contract, and hosted VFS failure remain recorded. The historical
display IPC and desktop-reactivation failures are unresolved. [HW-USB-05 qualification](hw-usb-05-qualification.md) · [HW-USB-04 qualification](hw-usb-04-qualification.md)

Active mounted-filesystem withdrawal, live handoff, full MMIO revocation,
platform-wide DMA settlement, owner-failure recovery and reassignment,
production block registration, writes, filesystem mounting, UAS, removal of
the incumbent driver and physical T440p/Synaptics/ProDesk tests remain
independent work.
