# HW-USB-11C — Sunlight Files (PARTIAL)

Based on the dirty candidate at 4645bf4c8 and the limited
[11B admission](hw-usb-11b-2b-3b-3a-6-qualification.md). All prior failures,
retired media and historical evidence stand. Full matrix NOT_RUN.

Files polls public StorageCtl INVENTORY and INVENTORY_MOUNTS on UI ticks.
The qualified whole-device USB READ record (17) identifies the single
candidate; additional candidates fail closed. Only the exact source at /mnt
is opened. The device row shows information on click. The existing root-only
storagectl helper requests mount or unmount by source or mount incarnation;
Files receives no new capability. A child exit alone cannot confirm success.
No mutation retry. SM retains grant policy, VFS retains FAT validation,
busy checks and withdrawal. Desktop notification overlays do not supply
authoritative mount events. Feedback uses Files status and Sunlight UI sidebar.

## Native desktop

Evidence under target/hw-usb-11c: build, read.build, desktop.py, command.json,
serial.log, commands.trace, PPM captures and per-attempt host logs. Q35,
two vCPUs, USB keyboard/mouse, xHCI port 3, graphical root login, fresh
64 MiB copies of sea-read-2cpu.before.img, fsck.fat -vn before launch,
both block nodes read-only, separate OVMF variables. Attempts 1 discovered
the device but missed the mount click; both attempt 2 dock probes timed out
(FAIL). Preserved pointer misses. Attempt 3 used additional interactive QMP
input; the launcher alone does not replay these corrections. QMP quit ends
capture, not guest S5 evidence.

| Gate | Result | Evidence or limit |
|---|---|---|
| FILES-STORAGE-INTEGRATION | PARTIAL | Desktop root client path verified. Non-root denial and in-session Files restart NOT_RUN. |
| REMOVABLE-DEVICE-DISCOVERY | PASS | Both firmware runs: hotplug before Files startup, source 1 connection 3, 131072 blocks. Live reinsertion below. |
| DEVICE-STATE-PRESENTATION | PARTIAL | USB 1, 64 MiB, mount/open/unmount visible. Info click NOT_RUN. No free-space, quarantine or per-mount write flag in public rows. |
| READ-ONLY-MOUNT | PASS | sea3 and ovmf3 pid 43 exit 0 then Files mount 9223372041149743107. |
| FILE-NAVIGATION | PASS | Both navigate_done /mnt. ovmf3/123-action.ppm shows DATA.BIN and README.TXT; 195-action.ppm shows Sunlight Edit displaying the seed text. |
| UNMOUNT | PARTIAL | sea3 pid 44 exit 0 then Files mount None. OVMF voluntary unmount NOT_RUN. |
| SAFE-EJECT | BLOCKED | No separate eject contract. Unmount is not hardware eject. |
| UNEXPECTED-REMOVAL | PASS | ovmf3 device_del during browsing with editor open; source removed, VFS disconnect and withdrawn with zero handles, Files Ok(None). Editor retained loaded text. |
| RECONNECTION | PASS | ovmf3 same read-only backing reinserted, source 2 connection 4, Files mount None. No automatic reopen. |
| WRITABLE-QEMU-SCOPE | NOT_RUN | No Files writer or writable audit. Qualified CLI contender synchronizes through fixture signals in storagectl usb-write; ordinary mount does not run that choreography. No bypass added. |
| ERROR-PRESENTATION | PARTIAL | Unavailable state observed. Helper collapses errors to exit 1; busy, denied and uncertain share an unconfirmed message. Native busy and uncertain cases NOT_RUN. |
| DESKTOP-RESPONSIVENESS | PARTIAL | Dock, ordinary folder, USB navigation and editor worked. No latency bound, ordinary-profile desktop boot NOT_RUN. |
| LOCALIZATION-AND-THEMES | PARTIAL | English dark desktop observed. Environment-selected Persian strings and theme colors; Persian and light desktop NOT_RUN. |
| INDEPENDENT-IMAGE-AUDIT | PARTIAL | Both attempt 3 read-only image SHA-256 matched pristine 460f03f404a569e2dc1a125253690d73797a5141ae5101aa2240d0152792570b. No write settlement inference. |
| VFS-OWNERSHIP-GUARDS | PASS | audit_vfs_cutover.py --check and --no-growth zero remaining/new. |
| PHYSICAL-WRITABLE-READINESS | BLOCKED | Physical testing NOT_RUN. |
| PRODUCTION-WRITABLE-READINESS | BLOCKED | No admission change. |

## Regression evidence

Hosted x86_64-unknown-linux-gnu Files native-svg 31 PASS, one ignored;
UI 278 and SM 6 library tests PASS. Initial combined binary harness FAIL
(duplicate panic handlers); library rerun in libs. Default VFS 105 PASS,
one FAIL: boot_root_seed_precedes_registration_and_writable_service_publication.
Historical failure preserved. Ordinary cargo build --offline -p sunlight-kernel
PASS (ordinary.log). No change to FAT operations or descriptor lifecycle.

## HW-USB-11C-1 — PARTIAL (2026-12-14)

New evidence: target/hw-usb-11c-1/{sea1,ovmf1}, respectively SeaBIOS
and OVMF, Q35 2 vCPU. Rebuilt read profile and hybrid ISO with the
Format-capable Files ELF. Fresh read-only copies, same preflight and
interactive harness as above (run.py); the first automated Mount clicks
opened Desktop and Documents respectively. Retained those misses. Manual
QMP corrections are required; mount.ppm is not proof of mounting.

| Gate | Result | Native observation or limit |
|---|---|---|
| Insertion and discovery | PASS | Both hotplugged before Files launch. Both dock.ppm captures show USB 1, 64 MiB, Not mounted and Mount. |
| Device menu and Format | PASS | English dark: sea1/23-action.ppm and sea1/51-action.ppm; ovmf1/38-action.ppm and ovmf1/55-action.ppm. Unavailable choices, destructive warning, disabled Start and active Cancel. Escape dismissed both; subsequent Mount worked. |
| Validation and localization | PARTIAL | Hosted stale identity, modal cancellation and both locales/themes passed. Native Start click, Cancel button, stale dialog invalidation, English light and Persian light/dark captures NOT_RUN. Formatting BLOCKED pending 11D. |
| Read mount and navigation | PASS | Both serial logs show Files mount 9223372041149743107; both nav.ppm show /mnt with DATA.BIN and README.TXT. |
| Unmount and removal | PARTIAL | SeaBIOS voluntary unmount returned to mount None. OVMF device_del while browsing: withdrawn handles=0, Files Ok(None), reinsertion source 2 connection 4 mount None. Reciprocal cases NOT_RUN. Separate safe eject BLOCKED. |
| Desktop and input | PARTIAL | Dock launch, menu, Escape, navigation, TTY switch and shell input worked. Restart and native busy refusal NOT_RUN. Zero handles is not a busy probe. |
| Desktop writes | NOT_RUN | No writable contender synchronization through Files established. No writable image audit or change to 11B admission. |
| Guest shutdown | PARTIAL | Both guest shells received shutdown and both wrote ACPI S5. Host harness FAIL: post-shutdown QMP broken pipe in both logs; no recorded QEMU exit code. |
| Independent read-only audits | PASS | Both preflight checks and post-run fsck.fat -vn (sea1.after, ovmf1.after) passed. Both SHA-256 equal the pristine digest above. Historical sea3 and ovmf3 also passed fresh read-only checks. |

Hosted rerun (files, libs): Files 34 PASS, one ignored; SM 6 and UI 278
PASS. Default VFS 105 PASS, same one boot-root ordering FAIL as above.
Both VFS ownership guards PASS (check, growth). Ordinary kernel restored
after ISO packaging: cargo build --offline -p sunlight-kernel PASS
(restored.log). Physical and production writable readiness remain BLOCKED.
All earlier failures and outstanding gates remain in force.

## HW-USB-11C-2 — PARTIAL (2026-12-14)

Evidence: target/hw-usb-11c-2. Interactive run.py reused the 11C-1
read.iso with fresh read-only FAT copies on Q35, two vCPUs, fresh OVMF
variables. sea1.log and ovmf1.log here are launcher syntax failures before
boot; sea2 and ovmf2 are the native attempts. Host logs record the QMP
actions, including pointer misses. No production shutdown change.

Both original 11C-1 harness failures remain FAIL. Both serial tails show
zero descriptions/refs, vacant parent, no outstanding work, settlement
confirmation and an S5 write. The action loop still used QMP and its
finally block unconditionally sent quit to a closed pipe. Pipe closure
cannot establish the time or status of process exit. Historical exit
status NOT_RUN. The revised harness sends the final Return down edge,
waits for QEMU and records status, S5 and settlement in shutdown.json.

| Gate | Result | Observation |
|---|---|---|
| Guest settlement | PASS | sea2/serial.log:4374 and ovmf2/serial.log:5692: zero descriptions/refs, vacant parents, no committed mount, lease, pending blocks/transport/flush, mappings, retained data/DMA or unresolved work. |
| Guest S5 and host exit | PASS | Both wrote S5 and both QEMU processes returned 0 without QMP quit. |
| Voluntary read-only unmount | PASS | ovmf2/620.ppm Unmounted and inventory mount None; complements prior SeaBIOS. |
| Removal and discovery | PASS | SeaBIOS source 1 disconnected and withdrawn with zero handles, Files Ok(None) in Documents (639.ppm); source 2 unmounted (757.ppm). Previous OVMF browsing case retained. |
| Mount after reconnection | FAIL | SeaBIOS storagectl pid 44 reported -5 and exited 1. Cause unresolved. No mount published. |
| Failure presentation | PARTIAL | sea2/912.ppm shows unconfirmed operation and Not mounted. No automatic retry observed. Uncertain mutation NOT_RUN. |
| Restart and reconstruction | PARTIAL | OVMF Files pid 41 reaped (1116.ppm desktop), pid 46 rediscovered source 1 and identical mount 9223372041149743115 (1412.ppm). SeaBIOS restart NOT_RUN. |
| Busy refusal and normal release | NOT_RUN | No verified live holder spanning a user unmount request. |
| Writable Files admission fixture | BLOCKED | Ordinary storagectl mount lacks the usb-write contender handshake. A desktop harness still needs to observe contender readiness, actual binding and checked rejection before allowing Files mutations. |
| File and directory creation, copy, rename, deletion | NOT_RUN | Neither firmware ran a desktop writer. |
| Exact content, synchronization, writable unmount and reboot persistence | NOT_RUN | No changed image to verify. |
| Independent read-only FAT consistency | PASS | Both preflights and post-run fsck.fat -vn passed; hashes records byte-identical SHA-256 with pristine. |
| English light and Persian light | NOT_RUN | Files uses Window::run with sunlight_dark; no native light fixture exercised. |
| Persian dark, RTL, alignment, clipping, focus and Escape | NOT_RUN | No localized sidebar, menu or dialog captures. English dark disabled Start and Escape evidence remains 11C-1 only. |
| Hosted Files, SM and UI | PASS | files: 34 passed, one ignored. libs: 6 and 278 passed. |
| Default hosted VFS | FAIL | libs: 105 passed, boot_root_seed_precedes_registration_and_writable_service_publication failed again. |
| Ownership guards and ordinary build | PASS | check and growth zero; ordinary: cargo build --offline -p sunlight-kernel succeeded. |
| Physical and production writable readiness | BLOCKED | No admission change. Formatting and separate eject remain BLOCKED. Full matrix NOT_RUN. |

## HW-USB-11C-3 — read-only remount (2026-12-14)

11C-2 sea2 remains FAIL. Its serial.log:3004 shows disconnect with zero
handles, grant revocation, lease 1 release, withdrawal and Files Ok(None).
At 3072 source 2 appears on connection 4. At 3194 parent 2 acquires lease
2 and SM grants read generation 6. USB reserves the binding but never logs
the first scoped grant. VFS reports Stale, releases lease 2 and compensates
before pid 44 reports -5. No replacement mount was published.

The harness lost the fixture identity: sea2.log action 757 omitted serial
on device_add. tools/test_hw_usb_11a_1.py:75 provisions a random serial
in both host-record and the initial device. Discovery and read authorization
do not establish scoped readiness. In sunlight-usb-mouse/src/storage_ipc.rs:30
scoped issuance requires a parsed serial; sunlight-sm/src/block.rs:118
requires equality with the record. The historical trace cannot distinguish
missing parsed serial from rejection of a different value. Either prevents
the required scope. Volume::bind failure maps to Stale at
services/vfs_server/src/directory/attachment/native.rs:177; the prepare
reply maps errors to errno 5 at line 981. No production defect demonstrated.

Evidence: target/hw-usb-11c-3, unchanged 11C-1 read.iso, Q35 two vCPUs.
cycle.py insert restores the last little-endian u64 of each host-record as
16 hex digits on replacement; connection, source, grants and lease are new.
One cycle per fresh boot/image because the record covers connections 3 and 4.
Focused sea1, repeats sea2–5 and sea8, replay ovmf1. Controller logs retain
pointer misses and early assertions; resumed from observed guest state.
Excluded FAIL attempts: sea6 disconnected with one handle, no confirmed
withdrawal and shutdown timeout; sea7 remounted but controller timed out
before second read confirmation. Neither counts as settled.

| Gate | Result | Seven completed runs |
|---|---|---|
| REMOUNT-FAILURE-ROOT-CAUSE | PASS | Fixture identity omitted; corrected harness only. |
| MEDIA-WITHDRAWAL | PASS | Source 1 withdrawn, lease 1 released. |
| RECONNECTION-DISCOVERY | PASS | Source 2, connection 4, 64 MiB. |
| ATTACHMENT-READINESS | PASS | Fresh lease 2, both preflight scopes confirmed. |
| NATIVE-REMOUNT | PASS | Files opened /mnt again; fresh Edit process displayed SunlightOS HW-USB-11A-1. |
| FILES-STATE-CONSISTENCY | PASS | Mounted → absent → new unmounted source → new mount → unmounted. |
| RECONNECTION-REPEATABILITY | PASS | Five additional complete SeaBIOS cycles; two incomplete attempts retained. |
| RESOURCE-SETTLEMENT | PASS | Normal unmount, lease 2 release and shutdown settlement. |
| CLEAN-SHUTDOWN | PASS | shutdown.json confirms S5 and QEMU status 0. |
| INDEPENDENT-IMAGE-AUDIT | PASS | audit lists matching before/after editor text crops and pristine SHA-256; *.fsck passed fsck.fat -vn. Visual text comparison is not a guest byte digest. |

Hosted Files 34 PASS (one ignored), SM 6 and UI 278 PASS. Initial wrong
package selector in libs; libs2 preserves default VFS 105 PASS, historical
boot_root_seed_precedes_registration_and_writable_service_publication FAIL.
Both ownership guards PASS (check, growth); ordinary offline kernel build
PASS (ordinary). Overall desktop qualification PARTIAL. Physical and
production writable readiness BLOCKED. Writable operations, persistence,
busy-release, localization and full matrix NOT_RUN.

## HW-USB-11C-4 — PARTIAL (2026-12-14)

Evidence: target/hw-usb-11c-4, SeaBIOS and OVMF, Q35 two vCPUs,
fresh 64 MiB seed copies, isolated serial records and OVMF variables.
First helper build failed (missing import); fixture2.patch is the temporary
storagectl mount handshake used only in the test ISOs. Attempts 1 and 3
failed launcher parsing. Attempt 2 switched sessions but did not confirm
mount from the desktop; retired. Attempt 4 (mount.py) used TTY for fixture
setup only: independent contender launch, same-peer grants and parked stat,
storagectl mount 1 /mnt, signal after binding, checked rejection and waiter
exit. All file operations and Unmount were graphical. See drive.py, per-run
host action logs, serial.log, command.json, native PPMs and shutdown.json.

On both desktops the USB row showed Open /mnt and Unmount without a
writability indication. Ctrl+Shift+N, paste of Welcome to SunlightOS.txt
and New Text File each produced VFS errno 30. Files correctly reported
failure and zero copies; F5 retained only DATA.BIN and README.TXT.
Sea/OVMF captures respectively: 81/99 (folder), 604/632 (paste),
636/677 (menu), 749/785 (text). No automatic replay observed.

The attachment was writable. Files lacks the storage administrator
authority used by storagectl. See kernel/src/arch/x86_64/syscall.rs
has_storage_admin, open and namespace forwarding, and
services/vfs_server/src/directory.rs authorize_write. The ordinary user
policy in sunlight-fs/src/policy.rs does not authorize /mnt even for uid
zero. A mounted runtime path alone is insufficient. Granting Files
storage administration or relaxing immutable-root policy is outside scope.

Separate production failure: copying README.TXT to /root/Documents
reported zero completed and a reservation error (524/541). Syscall 150
unconditionally returns EBADF. The shared copy helper now tolerates that
response only for optional preallocation after exclusive creation; actual
read, write and destination close errors still fail. Hosted file_ops 9 PASS
including reservation failure and partial destination cleanup.

Attempt 4 controllers asserted on the wrong withdrawal string after
Unmount. Neither operation was repeated. Both logs confirm synchronization,
authenticated receipt, writable withdrawal, lease release, Files mount None,
zero descriptions/refs, Vacant parent with no pending work and settled S5
with status 0. Both fsck.fat -vn audits passed and complete SHA-256 matched
the pristine 460f03f404a569e2dc1a125253690d73797a5141ae5101aa2240d0152792570b.
No image repair or writable reuse.

Attempt 5 (fixed.py, fixed.iso): fresh guests and media after the copy
fix. Sea5/ovmf5 (lowercase directories) 81/63.ppm show Documents after
F5 with README.TXT and one item copied; 166/175 show selection and
167/176 show Edit displaying SunlightOS HW-USB-11A-1 (24 characters).
Visual and size evidence, not a digest of guest RAM. Early withdrawal
assertions preceded completion; waited for authoritative records without
reissuing. Both repeated the clean settlement and exact pristine audit.

| Gate | Result | Limit |
|---|---|---|
| WRITABLE-QEMU-ADMISSION | PASS | Both firmware pairs, exclusive contender PASS, writable receipt. No Files write entitlement implied. |
| GUI-FILE-CREATION | FAIL | New Text File rejected on USB. |
| GUI-DIRECTORY-CREATION | FAIL | New Folder rejected; child navigation BLOCKED. |
| GUI-FILE-COPY | PARTIAL | USB to local PASS after fix; local to USB FAIL. |
| GUI-RENAME | NOT_RUN | No Files rename action for files or directories. |
| GUI-DELETE | NOT_RUN | No Files delete action; Cut is a move. |
| DIRECTORY-LISTING-CONSISTENCY | PARTIAL | F5 consistent after rejection and successful local paste; no changed USB directory. |
| AUTHORITATIVE-OPERATION-COMPLETION | PARTIAL | VFS denials, local copy reopened, no false success seen. Uncertain operation injection NOT_RUN. |
| DESKTOP-RESPONSIVENESS | PARTIAL | Navigation, refresh and editor responsive afterward; no in-copy overlap proof or incremental progress UI. |
| CLEAN-UNMOUNT | PASS | Both pairs synchronized, authenticated withdrawal and S5. |
| RESOURCE-SETTLEMENT | PASS | Lease released, mount absent, pre-S5 descriptions and refs zero, Vacant parent. |
| INDEPENDENT-FAT-AUDIT | PASS | Four clean unchanged images; no successful USB mutation to audit. |
| REBOOT-PERSISTENCE | BLOCKED | No new USB data; unchanged read-only replay NOT_RUN. |
| OWNERSHIP-GUARDS | PASS | check2 and growth2 zero. |

Hosted files2 34 PASS, one ignored; libs2 SM 6 and UI 278 PASS,
default VFS 105 PASS, historical boot_root_seed_precedes_registration_and_writable_service_publication
FAIL (initial wrong package selector retained in libs). Ordinary offline
kernel build restored after removing temporary instrumentation (ordinary2
PASS). Physical and production writable readiness BLOCKED. Format Start
disabled; hardware eject, busy-release, localization and matrix NOT_RUN.
