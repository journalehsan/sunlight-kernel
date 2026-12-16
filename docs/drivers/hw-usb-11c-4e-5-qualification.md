# HW-USB-11C-4E-5 — Interactive session evidence

2026-12-15 · Existing [4E-4 candidate](hw-usb-11c-4e-4-qualification.md).
Local evidence in `target/4e5/`. Earlier qualifications, failures and
retired attempts remain at their original scope.

## INTERACTIVE-SESSION-EVIDENCE — PARTIAL

With `SUNLIGHT_APP_OBSERVE=1`, sessiond and sunlight-display log changes
at their existing event loops. Each previous sample suppresses duplicate
lines only. The kernel build script tracks the flag for embedded rebuilds.
These independent samples can miss intermediate states. Serial output
cannot authenticate a caller or establish a common instant across owners.

## ACCOUNT-SESSION-STATE — PASS for sampled transitions

Sessiond records the exact SessionRef, kind, lifecycle state and result of
its existing synchronous Account transition. In kernel capability/lifecycle.rs
and capability/sessions.rs, ACTIVATE (1) requires live authority and a
matching row. SUSPEND (2) suspends it. REVOKE (3) is idempotent even for
an absent row. Failure leaves state unknown. None means sessiond has no
active desktop record and says nothing about separate TTY sessions.

Login produced Desktop (id 1, epoch 1) with successful activation in
StartingRequiredComponents and Running. Degraded also requests activation
in source. Activation alone proves neither unlocked state nor per-app
membership. SESSION_CURRENT_IDENTITY and UAC prompt replies supply no
authenticated foreground binding.

## DESKTOP-LOCK-STATE — PASS for compositor observation

Super+L **FAIL**. Display synchronously requested Mezzo activation and
Mezzo's call back to display failed to enter lock. The trace stayed
unlocked. The captures named lock and unlock from that attempt cannot
qualify a lock. From Terminal, `mezzoctl lock` reached LOCK_ENTER and
display reported active, generation 2, no application focus. Sessiond
continued to report Running as its last sample. Presenter startup timed
out repeatedly. The fallback appeared in `desktop/locked.ppm`.
Normal presenter unlock remains BLOCKED.

Ctrl+F1 made display inactive with generation 2. Fresh TTY authentication
reattached the desktop. Generation cleared while inactive, Mezzo logged
SESSION_FORCE_UNLOCK_TRUSTED and display reactivated with window 5,
Terminal PID 44. This was recovery within the same login. Some captures
preceded input processing. The serial transitions determine the result.

## FOREGROUND-APPLICATION-OBSERVATION — PARTIAL

Display uses focused_window_idx and reports window ID and creation badge
(owner PID) only while active with zero lock generation. Shell overlays
can own focus. After recovery even window 8 of presenter process 51
appeared in focus. No title or PID is promoted to application identity.
Alt+Tab moved focus from Files (3,40) to Calculator (2,39) and back.
These match observed launches by PID only. The window lacks the image
record's incarnation and VM generation and a matching Account reference.

## APPLICATION-LIFECYCLE — PASS for Files restart

In desktop/serial.log, APP-IMAGE published Calculator (PID 39, incarnation
88, VM 94) and Files (40,89,96). Closing Files retired that instance
and returned focus to Calculator. Restart published Files (42,93,98)
with window 4. All three reached window_visible_on_screen. The existing
loader, liveness checks and retirement semantics are unchanged.

## OBSERVATION-ONLY-CONTRACT — PASS

No additional Account calls, permission decisions, persistent state,
capabilities, prompts or IPC fields. Sessiond records the result of its
ordinary transition. Display reads local state. Neither logger feeds
policy, VFS, UAC, Storage Manager or Files. No privileged Files exception,
format, raw-device access, mkdir trial or writable admission change.

## READ-ONLY-ENFORCEMENT — PASS hosted

The existing sunlight-fs attachment fixture preserved mode-only O_RDWR,
root readback and EOF, EROFS at zero and EOF, ordinary mode denial,
unchanged mutation count and local save/reopen. IPC and Files tests retain
zero delegation and disabled actions. Guest FAT comparison and complete
USB matrix NOT_RUN.

## HOSTED-REGRESSIONS — PARTIAL

Offline x86_64-unknown-linux-gnu results in target/4e5/test.sh and
more.sh logs. PASS for Account broker 7, IPC 188, sessiond library 27,
shell app state 30, UAC 18, Mezzo 5, kernel broker and application
lifecycle selection 27, sunlight-fs 146, Files native-svg 35 (one ignored)
and libc sun_exec, file_ops and volume_access 21 combined. Sessiond binary
compiled with zero binary tests.

Display **FAIL** with 91 passes including both new focus, exit, restart,
lock and handoff tests. Rebuilding the pre-change display main.rs from
HEAD against candidate dependencies and the workspace lock reproduced
the same six failures with 89 passes (base3.log). Earlier standalone
setup attempts lacked a dependency path and tried to unpack an uncached
version. The matching failures are:

- ambient_shadow_falloff_is_wider_and_monotone
- compact_close_hit_test_only_exposes_close_button
- compact_close_minimize_hit_test_exposes_minimize_and_close_only
- inactive_workspace_windows_do_not_receive_hit_tests
- maximize_vs_restore_hit_zone_same_rect
- move_resize_and_hide_damage_complete_old_effect_region

VFS server **FAIL** with 106 passes and the historical None unwrap
in boot_root_seed_precedes_registration_and_writable_service_publication
at file_channel.rs:111. Full libc NOT_RUN. The two unresolved stalls
remain secret_store::tests::default_options_are_private_and_bounded and
secret_store::tests::path_policy_rejects_traversal_and_staging_names.

## OWNERSHIP-GUARDS — PASS

Both `python3 tools/audit_vfs_cutover.py --check` and `--no-growth`
reported zero references and zero growth. Restored with
`cargo build --offline --package sunlight-kernel` (PASS). Verified the
ordinary ELF lacks APP-IMAGE, DESKTOP-OBS and SESSION-OBS markers
present in the observation ELF.

## NATIVE-DESKTOP-QUALIFICATION — PARTIAL

Built a debug kernel with SUNLIGHT_APP_OBSERVE=1 and packaged with
tools/make_hybrid_iso.sh. Two diskless offline SeaBIOS TCG boots, two
CPUs and 2 GiB RAM each. The QMP socket was denied in the sandbox
(native/ and fresh/). The desktop/ and logout/ runs used the local QMP
socket outside it. See guest.py, logout.py, command.json per guest,
serial logs and screen captures. The first run used desktop search,
Alt+Tab, the window close control, search again, Terminal, lock and
TTY recovery. verify.py checked the ordered observations against the
serial transcript. The first driver ended with status 143 after the
failed logout request. No assertion of clean guest shutdown.

## LOGOUT-AND-SESSION-LIFECYCLE — PARTIAL

**FAIL** for logout after fallback recovery. The confirmation appeared,
then Vortex logged logout request failed. No successful revoke or closure
was observed in this attempt.

**PASS** for ordinary shell logout and subsequent login in logout/serial.log.
After top-right logout and confirmation, Desktop (1,1) reported Stopping
with committed REVOKE, LOGOUT PASS, then None. Display became inactive
with no focus. The same user logged in to Desktop (2,1), with successful
activation during startup and Running, shell readiness and active display.
The ID changed while epoch stayed 1. Compare both fields within the boot.
The Stopping observation can reflect a repeated revoke after the synchronous
logout handler has already withdrawn authority.

## REMAINING-MILESTONE-3-DEPENDENCIES — BLOCKED

The independent observations cannot attest that the exact submitting task,
including shared-VM borrowers, owns a particular foreground window in the
same live Account and graphical session. Require authenticated delivery
and ordered invalidation through final acceptance across focus, lock,
logout, exec, exit and authority loss. Resolve the lock and recovery
failures before qualifying protected UAC handoff. Retain the
[readiness requirements](hw-usb-11c-4e-readiness.md) for all-route
mediation, SM provenance, stable FAT object and parent identity, missing
leaf verification and reconciliation through final release.

Milestone 3, runtime issuance, mkdir trial, desktop mutation, reboot
persistence, physical writable readiness and production writable readiness
all remain **BLOCKED**.
