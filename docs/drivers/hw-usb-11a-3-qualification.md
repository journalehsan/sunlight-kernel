# HW-USB-11A-3 — Native read-only USB VFS and physical diagnostics

The native matrix passed in 30 guests, with one login retry. All six
outstanding-read cases removed the device before the backend could finish
the transfer. Neither physical machine has been tested.

| Gate | Status | Evidence |
|---|---|---|
| NATIVE-READ-ONLY-VFS-MATRIX | PASS | All six clean mount guests listed the FAT root, verified both files, and unmounted. One exclusive Ring 3 xHCI claim and no incumbent probe in each guest. |
| PRE-LOGIN-AUTHORIZATION | PASS | Registered VFS identity received role 3 through the direct owner and read sector zero before interactive authentication. The login surface can appear earlier. |
| FILE-CONTENT-INTEGRITY | PASS | Native component compared each byte through EOF; independent host extracts below. |
| READ-ONLY-ENFORCEMENT | PASS | Every clean mount reported errno 30. Native CDB traces contain only 00, 12, 1a, 25 and 28 hex. |
| NATIVE-REMOVAL-MATRIX | PASS | Four independent removal cases per firmware and CPU count. |
| OUTSTANDING-READ-REMOVAL | PASS | Six matching accepted requests, fetched TDs, async packets, pre-release QEMU cancellations and OFFLINE outcomes. |
| EXACTLY-ONCE-LEASE-RELEASE | PASS | Commit, grant revocation and lease release match one to one. Replacement also settles its own distinct lease. |
| REPLACEMENT-DEVICE-ISOLATION | PASS | Old file description and pathname rejected after reconnect; a new grant and mount read the changed README. |
| MOUNT-UNMOUNT-STRESS | PASS | SeaBIOS/1 vCPU retry: 20 consecutive cycles with fresh identities on one connected device. The first run failed during cycle 14. |
| RESOURCE-SETTLEMENT | PASS | Native VFS settlement through pre-S5; controller DMA remains separately retained. |
| ORDINARY-S5-SHUTDOWN | PASS | All 30 matrix guests used the shell shutdown command, wrote ACPI S5 and exited QEMU 0. |
| INCUMBENT-STORAGE-REGRESSION | PASS | Established ordinary image detected incumbent USB storage and shut down normally; see regression evidence. |
| PROTECTED-FAT-REGRESSION | PASS | Established protected FAT ELF reached S5 and passed both closed-image checks. |
| FIXTURE-INTEGRITY | PASS | Original FAT fixture, A, and B have the established SHA-256 digests. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict and no-growth checks reported zero findings. |
| PHYSICAL-DIAGNOSTIC-ISO | PARTIAL | Hardware diagnostics and write exclusion; physical Ring 3 storage admission is unavailable. |
| DIAGNOSTIC-ISO-QEMU-BOOT | PASS | Final ISO booted under SeaBIOS and OVMF, displayed framebuffer diagnostics, and shut down normally in the storage regressions. |
| T440P-PHYSICAL-QUALIFICATION | NOT_RUN | No manual observations for this image. |
| HP-PRODESK-PHYSICAL-QUALIFICATION | NOT_RUN | No manual observations for this image. |
| HW-USB-11B-WRITABLE-VFS-READINESS | BLOCKED | Writable VFS and physical write qualification are deferred. Read-only evidence does not establish safe write or barrier semantics. |

## Matrix evidence

Evidence is under `target/hw-usb-11a-3/`, with the exact QEMU launch arguments
in each guest's `command.json`, the accepted source and identity in
`serial.log`, QEMU CDBs in `commands.trace`, and final status in
`shutdown.json`. The flight runs also retain `events.jsonl` and full xHCI
transfer trace. `matrix-audit.jsonl` contains the independent per-guest
audit. The first-attempt process statuses are in `matrix-exit.txt`.

| Firmware | vCPUs | Clean mount | Closed removal | Held removal | Replacement | In-flight removal |
|---|---:|---|---|---|---|---|
| SeaBIOS | 1 | PASS | PASS | PASS | PASS | PASS |
| SeaBIOS | 2 | PASS | PASS | PASS | PASS | PASS |
| SeaBIOS | 4 | PASS | PASS | PASS (retry 1) | PASS | PASS |
| OVMF | 1 | PASS | PASS | PASS | PASS | PASS |
| OVMF | 2 | PASS | PASS | PASS | PASS | PASS |
| OVMF | 4 | PASS | PASS | PASS | PASS | PASS |

Base `f22b2417bf6516a6622d9930434714f4835f40f4` plus the pre-existing USB
work. Matrix ISO is a byte-identical copy of the 11A-2 `native2.iso`,
SHA-256 `e84c37c08a631eeb07d5719ab88f14d9e0f6994d59f938876c310f604ce81ea0`.
It uses the build profile documented in 11A-2: `SUNLIGHT_USB_PROVISION=1`,
`SUNLIGHT_USB_DIRECT_QEMU=1`, `SUNLIGHT_USB_FIRMWARE_QEMU=1`,
`SUNLIGHT_USB_RUNTIME=1`, `SUNLIGHT_USB_VFS_READ=1`,
`SUNLIGHT_INPUT_DIAGNOSTICS=1`, and USB capture with serial mirroring.
QEMU 11.1.4 uses Q35 with i8042 disabled and its default SeaBIOS unless
the OVMF pflash pair is supplied. OVMF CODE SHA-256 is
`cbabb20bb33d960f9106e0d76cd0668000ffc5bbcc2de3717eb4db7806532801`,
and the pristine VARS SHA-256 is
`5d2ac383371b408398accee7ec27c8c09ea5b74a0de0ceea6513388b15be5d1e`.
Every OVMF guest gets a private variable store. Mouse, Boot Keyboard
and storage are on ports 1–3 of PCI 00:04.0. USB keyboard operates
both logins and the shell; mouse registration is independently verified.

All matrix guests matched every ordered QEMU READ(10) LBA against the
Ring 3 provider's accepted request list, including the independent
provisioning read when admitted. In the flight case the last CDB was
submitted, with terminal OFFLINE rather than delivered data. For example,
`sea-1-flight` holds offset 1050112 (LBA 2051), length 512. Provider request
27 uses TRB `0x10c7340`, DMA `0x10c7a00`, and QEMU cancels SCSI tag 54
after QMP removal and before opening the backend gate. The guest cancels
that generation-3, endpoint-3 TRB; no completion-first removal is counted.
Clean, closed, held and replacement cases verify README.TXT (24 bytes,
FNV-1a64 `f230b3d8dbfc106b`) and DATA.BIN (8192 bytes,
`4a275d4d2552d325`). Replacement uses source 2, connection 4 with a
different README, and rejects the stale mount ID. Initial source 1 is
connection 3, controller generation 1.

Per guest, the accepted-sector counts were 64 clean, 63 closed, 71 held,
82 replacement, and 24 in-flight. All six firmware/vCPU combinations
had the same counts.

At pre-S5, each admitted parent is Vacant with no descriptions, references,
committed or active lease, pending blocks, transport or flush work, retained
block data, or unresolved binding. Matrix direct-parent mapping users are
unreported (`None`). The Ring 3 controller logs its own retained 16-page
arena: VFS settlement does not reclaim it. The unchanged retired-ring pool
and fencing policies remain in force. There was no repeated physical
reconnect stress or allocator-wide DMA census.

| Fixture or independent host extract | SHA-256 |
|---|---|
| 11A-1 fixture.img | `a8a9149755a13ce1728b92c63755d5212f95065a18f9bbe9700e371debfd4a60` |
| A.img | `f48d7e01abe6ce9f3a71127cf9ff3aa45839ecae71c5189832352eb0870f2642` |
| B.img | `2514f1f01736c491798499b44cbda7469efc09d2f7de5ce667c151efe0225766` |
| A README.TXT | `ca2ea1d74f172109f53fc5e5785b713d126412539907e466e23f97c0bf8c6fab` |
| B README.TXT | `39dac96a4e895e14909d0834c1e616b5f244854dabbb236ee5ae2fe5dec6668f` |
| A and B DATA.BIN | `ec0b7b0c08f59cca20bbe3d82d7279a51833ec3459075d08f981267bfa122539` |

```sh
D=target/hw-usb-11a-3
F=target/hw-usb-11a-2
OVMF=/usr/share/OVMF/x64
mkdir -p "$D"
cp "$F/native2.iso" "$D/native.iso"
for firmware in sea ovmf; do
  for cpus in 1 2 4; do
    for scenario in mount closed held replace flight; do
      name="$firmware-$cpus-$scenario"
      args=(--cpus "$cpus")
      if [[ $firmware == ovmf ]]; then
        args+=(--ovmf "$OVMF/OVMF_CODE.4m.fd" --ovmf-vars "$OVMF/OVMF_VARS.4m.fd")
      fi
      if [[ $scenario != mount ]]; then args+=(--case "$scenario"); fi
      if [[ $scenario == replace ]]; then args+=(--replacement "$F/B.img"); fi
      python3 tools/test_hw_usb_11a_1.py "$D/native.iso" "$F/A.img" "$D/$name" "${args[@]}"
      python3 tools/audit_hw_usb_11a_3.py "$D/$name" "$scenario"
    done
  done
done
python3 tools/test_hw_usb_11a_1.py "$D/native.iso" "$F/A.img" "$D/sea-4-held-retry1" --cpus 4 --case held
python3 tools/test_hw_usb_11a_1.py "$D/native.iso" "$F/A.img" "$D/stress-sea-1" --cpus 1 --cycles 20
python3 tools/test_hw_usb_11a_1.py "$D/native.iso" "$F/A.img" "$D/stress-sea-1-retry1" --cpus 1 --cycles 20
python3 tools/audit_hw_usb_11a_3.py "$D/stress-sea-1-retry1" mount --cycles 20
sha256sum target/hw-usb-11a-1/fixture.img "$F"/{A,B}.img
for image in "$F"/{A,B}.img; do
  for file in README.TXT DATA.BIN; do mtype -i "$image" "::$file" | sha256sum; done
done
```

Initial runs used three concurrent QEMU workers. The SeaBIOS 4-vCPU held
guest timed out entering F2 before removal, and the next attempt passed.
Both attempts are preserved. The first audit assumed sector zero preceded
login rendering; the corrected check requires it before authentication and
the switch to F2. No production changes were required for the matrix.

The first stress guest completed 13 cycles. In cycle 14 the application
verified README, then returned errno -5 during DATA.BIN. Its last accepted
block request 851, LBA 32, completed successfully; the trace does not
establish the cause of the application failure. The harness terminated
that guest when the success marker was absent. A fresh guest completed all
20 cycles and ordinary S5 on the same ISO without code changes. Each cycle
showed one reservation, one backend, zero descriptions at attachment, and
one revocation and release; there was no device removal. Unique mount IDs
ran from 9223372041149743107 to 9223372041149743259, leases 1 to 20, and
provider grants 5 to 1202 (nonconsecutive). The audit matched 1,242 READ(10)
LBAs to accepted and individually terminal requests. Final descriptions,
references, leases, attachments and outstanding work were zero. The same
16-page controller arena remained retained. This checks the USB VFS
resources and controller arena, not allocator-wide memory consumption.
Both cycle ledgers and the failed guest's logs are preserved.

## Diagnostic image

Use this artifact for input, storage discovery, topology,
and ownership observations. The profile keeps the incumbent USB discovery
and read path, advertises READ and USB only, rejects incumbent write and
flush entry points, and skips the incumbent writable service admission
probe. It reuses the existing capture buffer and viewer. It does not use
QEMU-specific controller grant or firmware takeover settings. The Ring 3
USB VFS provider still requires the direct Q35-only grant; the ordinary
physical Ring 3 BAR grant is a HID path and does not authorize VFS storage.
If the incumbent retains a controller, a later HID attachment on that
controller does not transfer ownership. No manual FAT mount through the
incumbent is expected because the existing incumbent mount admission
requires write and flush. Record that as BLOCKED, without trying other
mount policies or driver takeovers.

Build identity: kernel package `sunlight-kernel 0.2.10151-alpha.2`, default
kernel Cargo features, base and working tree as described above with the
diagnostic read-only guard. BIOS and x86-64 UEFI El Torito entries. The
guard, runtime USB and VFS read profile plus framebuffer diagnostics are
enabled; write, provisioning, active, retirement, wrap and short test
options, direct QEMU ownership and firmware takeover are unset.

| Artifact | Identity |
|---|---|
| ISO path | `/home/ehsantor/Projects/sunlightos-kernel/target/hw-usb-11a-3/physical-read-only.iso` |
| ISO size | 340,387,840 bytes |
| ISO SHA-256 | `1277c20802eaf11f1c4eafaedb27f049979feecd8fcc40abebb8c89a7cedac01` |
| Packaged ELF SHA-256 | `273bb54fd7760916f83c83029b05ac574452311976ac93b62c305d8b8847a1a7` |

```sh
D=target/hw-usb-11a-3
env -u SUNLIGHT_USB_DIRECT_QEMU -u SUNLIGHT_USB_FIRMWARE_QEMU \
  -u SUNLIGHT_USB_PROVISION -u SUNLIGHT_USB_WRITE_TEST -u SUNLIGHT_USB_ACTIVE_TEST \
  -u SUNLIGHT_USB_RETIREMENT_TEST -u SUNLIGHT_USB_WRAP_TEST -u SUNLIGHT_USB_SHORT_TEST \
  -u SUNLIGHT_BOOT_RESOURCE_MODULE SUNLIGHT_USB_DIAGNOSTIC_READ_ONLY=1 \
  SUNLIGHT_INPUT_DIAGNOSTICS=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_USB_VFS_READ=1 \
  cargo build --offline -p sunlight-kernel
cp target/x86_64-unknown-none/debug/sunlight-kernel "$D/physical-read-only.elf"
env -u SUNLIGHT_INPUT_CAPTURE_SERIAL -u SUNLIGHT_BOOT_RESOURCE_MODULE \
  SUNLIGHT_INPUT_CAPTURE=both tools/make_hybrid_iso.sh \
  "$D/physical-read-only.elf" "$D/physical-read-only.iso"
sha256sum "$D/physical-read-only."{elf,iso}
stat -c '%s %n' "$D/physical-read-only.iso"
xorriso -indev "$D/physical-read-only.iso" -report_el_torito plain
python3 tools/test_hw_input_03_viewer.py "$D/physical-read-only.iso" manual \
  --out "$D/iso-final-viewer"
python3 tools/test_hw_input_01.py "$D/physical-read-only.iso" --machine q35 \
  --topology ordinary storage --read-only-storage --cpus 1 --out "$D/iso-final-sea-retry1"
O=/usr/share/OVMF/x64
python3 tools/test_hw_input_01.py "$D/physical-read-only.iso" --machine q35 \
  --topology storage shared-mouse-hotplug --read-only-storage --cpus 1 \
  --ovmf "$O/OVMF_CODE.4m.fd" --ovmf-vars "$O/OVMF_VARS.4m.fd" \
  --out "$D/iso-final-ovmf-retry2"
```

The earlier `physical-pre-guard.iso` was superseded after source review.
`physical-first-guard.iso` booted and showed the viewer but the strict CDB
check found an incumbent SYNCHRONIZE CACHE (tag 9) from a capability probe
that bypassed the first write/flush entry point guard. The final profile
skips that writable service admission. Initial final-image storage guests
reached S5 but the runner required a VFS settlement marker for a device
that was never admitted as a writable VFS lease. The diagnostic check now
requires explicit read-only admission, actual sector reads, and clean S5.
OVMF retry 1 exposed a trace parsing assumption: OVMF also uses tag 1 for
INQUIRY. The corrected check starts at the incumbent xHCI reset boundary.
The trace retains firmware CDBs separately, including SeaBIOS and OVMF
WRITE(10) attempts before that boundary; the QEMU backing is read-only.
The guest CDB check applies from the incumbent reset to S5.
Final SeaBIOS storage and both OVMF storage boots each show one INQUIRY,
three TEST UNIT READY, one READ CAPACITY and two READ(10) after reset;
there is no guest WRITE or SYNCHRONIZE CACHE. The fixture hashes were
unchanged. In the OVMF shared case the incumbent retained PCI 00:04.0 and
a mouse added later did not bind. The independent viewer guest on the
final ISO showed a PCI/BAR and port snapshot, confirmed release of the
failed storage probe, then the Ring 3 HID grant and mouse slot/interface.
Frozen framebuffer images and OCR are in `iso-final-viewer/`.

### Manual procedure

Prefer optical boot if available; record the boot medium and controller BDF.
Use a disposable, physically write-protected read-only FAT fixture and
record its digest before and after. A guest profile cannot prevent
preboot firmware commands. Never unplug the boot medium during a run.
Record model, firmware mode and settings, ISO checksum, peripheral model,
physical port and boot/hotplug order. Take photos of failures too.

On F1, **Ctrl+Alt+F8** opens the framebuffer viewer. **Ctrl+Alt+F9** marks
an operation, **Ctrl+Alt+F10** freezes, and **Page Up**, **Page Down** and
**Home** page through the evidence. From the desktop, freeze and switch to
F1 with **Ctrl+F1** before opening the viewer. **Esc** exits; **Ctrl+Alt+F11**
starts a fresh capture after freezing. The 2,048-record buffer reports drops;
keep actions short and include the session/drop header in photos.

Read the PCI identity, BAR, port and firmware state, then find the storage
probe, retained ownership or Ring 3 grant, HID slot/generation, interface
and registration, mouse edges and their desktop route. Use `storagectl
devices`, `storagectl devices --json` and `storagectl mounts` at the shell;
record whether the device is read-only and whether an attachment
actually appeared. Observe modifier down/up through behavior without
recording credentials. Detailed grant and inventory events, transfer and
fence status, retained DMA and pre-S5 counters are in the optional serial
path where emitted; the framebuffer does not display a complete VFS lease,
keyboard report or DMA census. With no keyboard, photograph the last visible
screen and report the viewer as inaccessible for that boot.

For the **ThinkPad T440p**, perform separate cold USB and runtime USB runs
on the same port and firmware. Exercise the PS/2 keyboard before touching
USB. Mark touchpad motion, mechanical click and release, taps, TrackPoint
motion, and each TrackPoint button separately. In the cold USB run, leave
the mouse untouched until login and observe idle selection, then move and
press/release each button. In the runtime run, hotplug on an empty desktop
with buttons untouched, observe any marquee, then mark a deliberate drag
and release. Remove the mouse after idle and, on a separate run, while held.
Check that selection terminates and internal sources still work. Historical
physical result: internal motion worked, clicks were unreliable, and USB
hotplug could leave a stuck selection that did not appear in the cold run.
QEMU does not settle this regression.

For the **HP ProDesk 600 G3**, cold boot with USB mouse and keyboard. Log
in using USB alone; check typing, Shift, Ctrl and Alt press/release, mouse
motion and separate button edges. In a separate run, hotplug one device at
a time, then remove/rebind each and check that a held modifier or button
does not persist. Test attached storage with mouse and keyboard, record
the actual PCI/BAR and port associations, and identify whether the devices
share a controller. Keep the cold and hotplug observations separate.

On both machines, record USB storage detection and inventory, mount state
and file reading only if the system positively exposes an authorized
read-only source, and disconnect only the test medium. Note whether the
owner and other devices keep working. Use the ordinary shutdown command,
record poweroff or its last visible checkpoint, and compare the fixture hash
offline. Neither manual checklist contains an executed physical result.

## Regression evidence

```sh
D=target/hw-usb-11a-3
python3 tools/test_hw_input_01.py target/hw-usb-08/ordinary-serial.iso \
  --machine q35 --topology ordinary storage --cpus 1 --out "$D/regression-incumbent"
python3 tools/test_vfs_protected_boot_poweroff.py target/hw-usb-07/protected-fat.elf "$D/regression-protected"
python3 tools/test_hw_usb_06.py "$D/native.iso" "$D/retained-retry2" --runtime --retained --takeover --cpus 1
SUNLIGHT_USB_VFS_READ=1 cargo test --offline --target x86_64-unknown-linux-gnu \
  --lib --no-fail-fast -p sunlight-fs -p sunlight-vfs-server -p sunlight-sm -p sunlight-usb-mouse
SUNLIGHT_USB_VFS_READ=1 cargo test --offline --target x86_64-unknown-linux-gnu \
  --lib -p sunlight-vfs-server --features vfs-c2e-candidate
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
git diff --check
```

The ordinary and protected FAT regressions use the established binaries.
The same native matrix image passed the retained-result regression: request
6 produced one terminal outcome, and its 1,024-byte hash was identical
before and after detach, with a distinct replacement request. The first
harness invocation used unsupported `--out`; the next guest received the
truncated shell command `sunlightctl usb n`. The retained retry with
`--takeover` passed; all logs are preserved.
The same run shows USB mouse movement and delivered press/release edges,
along with the Boot Keyboard route and USB-only login. This is virtual
hardware coverage.

Hosted sunlight-fs 140/140, storage manager 4/4, USB service 50/50. Hosted
VFS remains **FAIL**, 99/1 by default and 101/1 with the feature, in
`boot_root_seed_precedes_registration_and_writable_service_publication`.
The HEAD reproductions in 11A-2 are preserved. No assertion, seed, or
ownership guard was changed.
