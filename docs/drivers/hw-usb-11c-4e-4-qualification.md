# HW-USB-11C-4E-4 — Trusted application instance identity foundation

2026-12-15 · Existing candidate. Local evidence under `target/4e4/`.
This extends [4E-3](hw-usb-11c-4e-3-qualification.md) within the
[4C-1 decisions](hw-usb-11c-4c-1-architecture-decisions.md) and
[readiness limits](hw-usb-11c-4e-readiness.md).

## APPLICATION-IDENTITY-FOUNDATION — PASS for two embedded native images

SunApp retains resolution, aliases, bundle validation and ordinary spawn.
Files and Calculator use the same canonical IDs and display names in the
launcher and loader via `ipc/src/application.rs`. A label has no authority.
The loader recognizes the full slice by address and length against the
kernel's immutable Files and Calculator ELF objects after successful native
loading in `exec_into_process_inner`. This reuses the embedded provenance
mechanism used for network discovery. The two applications have no service
role through this mechanism.

The ordinary and coordinated executable acquisition routes can supply
borrowed embedded bytes. A VFS-owned copy, even byte-identical, cannot
match. Empty, ambiguous, unknown and Linux images have no observation.
Neither argv, manifest, alias, filename, UID nor launch trace establishes
identity. A direct spawn of the same embedded executable has the same
image label. This proves loaded image origin within this boot. It does
not attest the parent launcher, a signed third-party bundle, a window
or subsequent process behavior.

## APPLICATION-INSTANCE-LIFECYCLE — PASS at the process boundary

The private process field starts empty in both constructors. The loader
records the kernel VFS Caller tuple at successful commit. Under scheduler
serialization `observed_application` checks the current PID, incarnation,
VM generation and existing process lifetime. No PID-indexed cache or
descriptor-owner lookup is involved. Borrower tasks get no independent
label. A native group follows the existing retained-owner lifetime.
A failed replacement returns before changing the binding. Successful
exec replaces it even for an unknown image. Loss of liveness suppresses
observation before resource cleanup takes the record. The retire trace
marks removal, which can lag termination.

Hosted cases exercise two independent launches, cross-instance mismatch,
retirement by liveness, PID reuse, changed VM, fresh launch, ambiguous
or copied bytes and incompatible personality. Exec rollback was reviewed
in source. Native exec replacement and thread-group teardown were NOT_RUN.

## OBSERVATION-ONLY-CONTRACT — PASS

The only consumer is an opt-in debug serial trace. No new syscall, wire
field, VFS admission, capability, Files exception or permission decision.
Serial text is diagnostic and cannot authenticate a caller. The VFS status
interface and zero delegation masks remain unchanged. No raw device,
formatting, mkdir trial, protected policy change or writable expansion.

## EXISTING-CLIENT-COMPATIBILITY — PASS within tested scope

The launcher tests cover the two canonical routes and aliases, existing
bundle handling, explicit environment validation and Helios manifest
restrictions. Ordinary commands retain their existing resolution and
spawn behavior. The shell state tests and existing Files status tests
passed. Live Helios and a broad CLI inventory were NOT_RUN. The Persian
shaping, notification and libc copy corrections remain in place.

## READ-ONLY-ENFORCEMENT — PASS hosted

`client_open_baseline_across_attachment_observation` retains existing
mode-only O_RDWR behavior. Root reads the fixture, writes at zero and
EOF return ReadOnlyFilesystem (EROFS), and the added readback verifies
the same eight bytes and EOF. Ordinary write opens remain mode-denied.
The fixture checks unchanged device mutation count and local save/reopen.
No guest FAT operation or USB matrix replay.

## NATIVE-IDENTITY-OBSERVATION — PASS for focused desktop lifecycle

Built the debug kernel with `SUNLIGHT_APP_OBSERVE=1`, packaged it with
`tools/make_hybrid_iso.sh` and booted a diskless, offline two-CPU
SeaBIOS/TCG guest. Used desktop search and window close controls.
`native/serial.log` records these events in order. All three published
PIDs reached window_visible_on_screen.

| Event | Image | PID | Incarnation | VM generation |
|---|---|---:|---:|---:|
| Publish | calculator | 39 | 88 | 94 |
| Publish | files | 40 | 89 | 96 |
| Retire | files | 40 | 89 | 96 |
| Publish | files | 42 | 93 | 98 |
| Retire | calculator | 39 | 88 | 94 |

The shell recorded the last Files window closing, termination and removal
of PID 40. Calculator remained open through restart. Closing Calculator
left the new Files window visible in `native/peerclosed.ppm`. Stopped
the guest with that window open. The display logs corroborate launch
and exit only. No authenticated window or interactive-state join.

Earlier attempts are retained. The sandbox denied the QMP socket before
boot. In `first/`, initial search left the palette open, retry showed both
applications, Alt-F4 did not close Files and cursor detection stopped the
driver before retirement. The completed run used a longer desktop wait
and pointer retries.

## HOSTED-REGRESSIONS — PARTIAL

Offline `cargo test --target x86_64-unknown-linux-gnu` results follow.

| Scope | Result |
|---|---|
| Kernel hosted library | PASS 3 application instance, 4 pending child lifecycle, 20 broker session |
| libc targeted | PASS 11 sun_exec, 9 file_ops, 1 volume_access |
| IPC, Account broker | PASS 188 and 7 |
| sessiond, shell app state, UAC | PASS 27, 30 and 18 |
| Files with native-svg | PASS 35, one ignored |
| sunlight-fs | PASS 146 including strengthened readback |
| VFS server | FAIL 106 passed, one historical failure |

`boot_root_seed_precedes_registration_and_writable_service_publication`
still unwraps None in `file_channel.rs:111`. The initial launcher test
compile missed the Application import. Corrected and rerun successfully.
Full libc was NOT_RUN here and remains PARTIAL. The two outstanding
stalls from 4E-3 are `secret_store::tests::default_options_are_private_and_bounded`
and `secret_store::tests::path_policy_rejects_traversal_and_staging_names`.
All earlier failures remain recorded at their original scope, including
the retired unsettled seaw timeout, earlier Persian failure, optional
build failures and incomplete guest attempts.

## OWNERSHIP-GUARDS — PASS

Both `python3 tools/audit_vfs_cutover.py --check` and `--no-growth`
reported zero references and zero growth. Restored with
`cargo build --offline --package sunlight-kernel` without observation
or qualification options. PASS. Verified the ordinary kernel ELF lacks
the debug marker present in the observation build.

## REMAINING-ARCHITECTURAL-DEPENDENCIES — BLOCKED

No broader kernel change was needed for internal observation.
User-space authenticated delivery tied to the exact submitting task,
the live Account reference and the verified display instance is still
missing. Shared-VM borrowers require explicit correlation. Interactive
foreground and unlocked-state qualification are deferred. Other images
need trusted provenance before labeling. No snapshot fences admission.

Milestone 3 remains BLOCKED pending those joins, ordered invalidation,
complete route mediation, SM provenance, stable FAT object and parent
identity, and reconciliation through final release. Runtime issuance,
the mkdir trial, desktop mutations, reboot persistence, physical writable
readiness and production writable readiness all remain BLOCKED.
