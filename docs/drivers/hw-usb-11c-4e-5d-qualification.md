# HW-USB-11C-4E-5D — Compositor window ownership identity

2026-12-15. Continued [5C](hw-usb-11c-4e-5c-qualification.md).
Evidence: target/5d/ (driver logs, per-guest command.json, serial.log,
captures, build and test logs). Offline diskless QEMU TCG, 2 vCPU, 2 GiB.

## WINDOW-OWNERSHIP-IDENTITY — PASS

Display samples the badge before doing other IPC in CREATE_WINDOW. Two
debug observation selectors on ValidateSessionCaller require trusted
display and SUNLIGHT_APP_OBSERVE=1. Registration additionally requires
the current reply target for that PID and a live pending call (endpoint,
incarnation, call generation, no exit or outcome). Under the scheduler
lock observed_application checks the loader binding against the current
task and VM. Only the kernel has this evidence. The return tag identifies
Files or Calculator; r8/r9 carry incarnation and VM generation. Client
title, config PID, parent and launch trace supply none of these fields.

## APPLICATION-INSTANCE-ASSOCIATION — PASS

Each window retains its initial optional creator independently of routing.
No registry or later PID-based adoption. Display compares the entire
creator with a fresh live sample before reporting an application.
Missing, replaced or retired images yield None. The hosted regression
covers missing initial evidence, missing live evidence, wrong app,
same-PID reincarnation, VM replacement and two windows of one instance.
Native same-instance multiwindow NOT_RUN: both fixtures open one main
window via Window::connect_with_material.

## FOREGROUND-IDENTITY-OBSERVATION — PASS for compositor samples

DESKTOP-OBS reports the focused window and verified live application
only while active and unlocked; an unknown shell can have focus with no
application evidence. Samples are point observations, logged on change.
Authenticated foreground **session** observation remains PARTIAL.
APP-ACCOUNT still says foreground_binding=unavailable: its independent
scan cannot bind the compositor sample to the same interactive epoch.
Serial text is diagnostic, never an authenticated delivery mechanism.

## WINDOW-AND-APPLICATION-LIFECYCLE — PASS

sea-switch3 and ovmf-switch alternated Calculator window 2 (39,88,94)
and Files window 3 (40,89,96) via Alt+Tab without changing identity.
Title-bar close retired Calculator and returned focus to Files.
Relaunch registered window 4 (42,93,98), not the retired identity.
Triples are PID, incarnation and address space generation.

## LOCK-AND-TTY-LIFECYCLE — PASS

Super+L suppressed focus and application at generation 1. Password
unlock returned to the original Calculator. Ctrl+F1 in switch runs
cleared both fields; Ctrl+F2 restored window 4 with the same creator.
Missing-presenter runs reached locked fallback, password login via F1,
reattach PASS, logout and fresh login without inherited focus.

## NATIVE-SEABIOS — PASS

sea, sea-switch3 and sea-fallback completed. Preserved sea-switch
(Files visibility timeout) and sea-switch2 (Calculator visibility
timeout). Neither incomplete attempt establishes switching.

## NATIVE-OVMF — PASS

ovmf, ovmf-switch and ovmf-fallback completed. Both firmware paths used
normal3.iso and the 5A missing-unit fault in fault3.iso. Mezzo restored
and compared equal to target/5a/mezzo.good. Ordinary cargo build
--offline --package sunlight-kernel PASS (ordinary.log); APP-IMAGE,
APP-ACCOUNT, DESKTOP-OBS and SESSION-OBS markers absent from the ELF.

## SESSION-TERMINATION — PASS

sea and ovmf left Calculator open through LOGOUT PASS. Display went
inactive. The retained (39,88,94) kept its historical assignment (1,1)
with active=None. Fresh login reached SHELL_READY with focus and
application both None. Session loss did not retire or reassign the image.

## OBSERVATION-ONLY-CONTRACT — PASS

No consent, authorization, permission issuance, persistence, inheritance,
Files exception or change to EROFS, O_RDWR or writable admission.
USB matrix, mkdir, raw access and formatting NOT_RUN.

## VFS-BINARY-COMPILATION-ASSESSMENT — PASS classification; hosted binary FAIL

Historical target configuration mismatch. At base 4645bf4c8 already,
services/vfs_server/src/main.rs:5 imports usb_volume unconditionally
and :37 supplies a panic handler. src/lib.rs:12 exposes usb_volume
only on target_os=none. Linux cargo test --bin sunlight-vfs-server
excludes that module and links std via the harness, duplicating panic_impl.
5C and 5D vfs.log show E0432 and E0152. The source conflict predates
the candidate; no baseline binary rerun or VFS correction.

## HOSTED-REGRESSIONS — PARTIAL

Offline Linux x86_64 (tests and results): display 99/99 including the
previous 98, kernel identity/lifecycle/broker selection 28, Account 7,
IPC 188, sessiond 27 plus binary 0, shell state 30, UAC 18, FS 146,
Files native-svg 35 (one ignored), libc selection 21, Mezzo 5 and VFS
library 106 passed. VFS binary FAIL above. Historical FAIL, NOT_RUN here:
boot_root_seed_precedes_registration_and_writable_service_publication
(filtered) and Vortex telemetry_missing_before_first_sample_is_unavailable.
Full libc PARTIAL; stalled default_options_are_private_and_bounded and
path_policy_rejects_traversal_and_staging_names NOT_RUN.

## OWNERSHIP-GUARDS — PASS

Both tools/audit_vfs_cutover.py --check and --no-growth reported zero
ring-0 VFS references and no growth.

## MILESTONE-3-ENFORCEMENT-READINESS — BLOCKED

The missing creator dependency is resolved. Still require authenticated
delivery and invalidation across display, unlocked Running session and
Account epochs, exact submitter and borrower correlation, protected UAC
handoff, ordered admission, all-route mediation, Storage Manager provenance,
stable object/parent and missing-leaf checks, and reconciliation.
Runtime issuance, desktop mutations, reboot persistence, physical writable
readiness and production writable readiness remain BLOCKED.
