# HW-USB-11C-4E-5A — Desktop lock and session recovery

2026-12-15. Continued the [4E-5 candidate](hw-usb-11c-4e-5-qualification.md).
Local evidence lives in `target/5a/`. The original `target/4e5/` contains
the two guest transcripts, captures, display.log and base3.log. All guest
runs here use offline diskless TCG, two CPUs, 2 GiB and virtio VGA.
Each guest directory retains command.json, serial.log and available captures.
The sibling log records driver progress. A capture name alone proves no transition.

## SUPER-L-ROOT-CAUSE — PASS

In 4E-5 desktop and the same ISO in before1 and before2, the shortcut
reached Mezzo. Display waited up to five seconds for LOCK_ACTIVATE while
Mezzo waited one second for that same event loop to handle LOCK_ENTER.
Mezzo returned error 4 and remained unlocked. The independent Terminal
request in before1 entered lock. This call cycle predates the observation
changes. The dedicated LOCK_SHORTCUT reply acknowledges EnteringLock
before the callback. Only display's generation establishes isolation.
Synchronous callers retain LOCK_ACTIVATE results.

The first rebuild exposed a packaging defect. sea1 received error 3 with
the old December 13 Mezzo ELF. kernel/build.rs reused any valid cached
Mezzo even after a source change. sea-fallback1 also used that stale
binary. Both images are excluded. Mezzo now follows display's existing
source tracking and rebuild path. See build2.log and fault2.log.

## LOCK-PRESENTER-ROOT-CAUSE — PASS for diagnosis

For each presenter spawn in 4E-5 desktop and before1, Vortex logged
ordinary shell startup and unavailable session hello. The five-second
deadline expired three times. This is separate from the shortcut cycle.
The embedded aliases share an ELF. The legacy launch marker in RDI is
overwritten by sunlight-libc std_runtime startup reading argc from the
exec stack. prepare_capability_child supplied zero arguments. The kernel
now includes just the presenter alias as argv[0] for those two paths,
using the existing Vortex selector. This is an exec stack construction
change. The role still requires Mezzo's expected PID, generation, display
authority and owned window. Password authentication, grant consumption,
UID/GID matching and LOCK_LEAVE checks are unchanged.

## FALLBACK-RECOVERY-LOGOUT — PASS for controlled recovery

4E-5 desktop logged a failed logout after TTY reauthentication. The last
wrong-mode presenter (51) owned focused window 8. Each duplicate shell
logged unavailable session hello. Vortex request_session_action returns
false locally without a binding. This explains a failed request from that
shell. The original error line has no caller PID, so attribution of that
specific click remains PARTIAL. No evidence requires relaxing sessiond
caller checks or changing Account revoke. before1 reproduced the duplicate
shell and reattach but lost the cursor sprite before logout. before2
reproduced the shortcut failure but missed the Terminal lock. Neither
driver failure counts as a logout result.

For sea-fallback2 and ovmf-fallback2 the temporary fault2 build selected a nonexistent
presenter unit (fault.diff). Only the unit name changed. After three
LOCK_ENTER events the fallback remained isolated. Ctrl+F1, a second
successful TTY login, the existing trusted reattach while inactive and
reactivation restored the same desktop. Shell confirmation produced
committed revoke, LOGOUT PASS, None and a fresh login. The temporary
source was restored and compared with mezzo.good. No driver sends
unlock IPC or edits guest state.

## DISPLAY-REGRESSION-ASSESSMENT — PASS

The preserved HEAD-source comparison failed six tests with 89 passing.
The candidate reproduced all six with 91 passing in pre-display.log.
Only fixtures and assertions changed for these failures. No evidence
connects them to the session defects.

| Test | Disposition |
| --- | --- |
| ambient_shadow_falloff_is_wider_and_monotone | Integer alpha rounds the last sample to zero. Check the outer quarter and monotonicity at every step. |
| compact_close_hit_test_only_exposes_close_button | The old point hit EdgeTop. Check absent minimize geometry and the first unused slot away from resize. |
| compact_close_minimize_hit_test_exposes_minimize_and_close_only | Slot one contains minimize. Check absent maximize geometry and empty slot two. |
| inactive_workspace_windows_do_not_receive_hit_tests | Both windows were on active workspace one. Assign the second to another workspace. |
| maximize_vs_restore_hit_zone_same_rect | Preserve equal-frame comparison and hit test at actual panel-offset maximized geometry. |
| move_resize_and_hide_damage_complete_old_effect_region | DirtyList merges overlaps. Verify all four union edges and subsequent hide damage. |

## NATIVE-LOCK-AND-UNLOCK — PASS on SeaBIOS and OVMF

sea2 and ovmf2 used normal2.iso with SUNLIGHT_APP_OBSERVE=1. The desktop launched
Calculator 39, incarnation 88, VM 94, window 2. Two real Super+L cycles
entered generations 1 and 2, both active with focus None. Presenters 40
and 41 registered and reached ready. enter, prompt and after captures
show the glance, password prompt and return to Calculator for each cycle.
After Return and password submission, generation cleared, a presenter
window briefly appeared in the unlocked sample, then focus returned to
(2,39). No fallback or trusted TTY reattach occurred. In sea2 each presenter
logged a denied lookup and eventual exit 143 under ExitOnLastWindowClosed. This qualifies the visible
workflow, without asserting a clean presenter exit or a sessiond
UnlockCompleted acknowledgement.

## SESSION-LIFECYCLE — PARTIAL

After both SeaBIOS sequences passed ordered checks, the same two images
ran with OVMF. Logout and fresh login PASS in all four runs. See verify.py
and verified4. A preliminary check on the still-running sea-fallback2
lacked the fresh login until the guest finished. Desktop (1,1) Running was followed by Stopping with
committed REVOKE, LOGOUT PASS, None and inactive display. A new Desktop
(2,1) reached shell readiness and Running with successful activation.
No locked or inactive sample exposed focus.

With Calculator left open there was no APP-IMAGE retirement before fresh
login. Display again sampled (2,39) despite a clean-looking sea2 fresh
capture. sessiond begin_stop handles the shell, Wayland and optional
components. Display deactivation releases keys and drag state while
preserving windows for TTY return. Neither establishes ownership of an
arbitrary launched app. Automatic retirement across logout is unverified
and cross-login focus remains unresolved. No PID-based sweep or blanket
window removal was added. Do not infer fresh session membership from focus.

The extra sea-close run completed two unlocks but the pointer matcher
only recognized arrow and text sprites. Its pointer.ppm contains the
vertical resize cursor. This was a harness failure before the close click.

sea-close2 reached the close hover with a wider sprite matcher but
timed out waiting for retirement. The trace cannot establish click
delivery. sea-close3 used cursor-specific hotspots, slower motion and
a pause before clicking. Explicit close PASS after two ordinary unlocks.
APP-IMAGE retired Calculator (39,88,94) before logout. Fresh activation
sampled focus None. See verified5. This control does not qualify automatic
cleanup of an open application.

## OBSERVATION-ONLY-CONTRACT — PASS

The existing APP-IMAGE, DESKTOP-OBS and SESSION-OBS samples remain
independent. No observation authorizes an operation. The shortcut carries
no application identity or Account authority. Sessiond owns Account
transitions, Mezzo owns lock state and display owns input isolation.

## HOSTED-REGRESSIONS — PARTIAL

Offline x86_64-unknown-linux-gnu results in after and package logs.
PASS for display/compositor 97 including lock isolation and observations,
Mezzo 5, Account broker 7, IPC 188, sessiond library 27 (binary compiled,
zero tests), shell app state 30, UAC 18, kernel broker and application
identity selection 27, sunlight-fs 146, Files native-svg 35 (one ignored)
and libc sun_exec, file_ops and volume_access 21.

Vortex native-svg FAIL with 68 passes. The unchanged sidebar test
telemetry_missing_before_first_sample_is_unavailable expects the first
missing sample to change state. SidebarState::new already sets unavailable
and open preserves it. This unrelated test mismatch is outside lock scope.

VFS server FAIL with 106 passes and the historical
boot_root_seed_precedes_registration_and_writable_service_publication
None unwrap at file_channel.rs:111. Full libc NOT_RUN. The two stalled
secret_store tests default_options_are_private_and_bounded and
path_policy_rejects_traversal_and_staging_names remain unresolved.

## OWNERSHIP-GUARDS — PASS

Both tools/audit_vfs_cutover.py --check and --no-growth reported zero
kernel references and zero growth. See check and growth.

Ordinary build PASS with `cargo build --offline --package sunlight-kernel`
after restoring Mezzo. See ordinary.log and markers. The ordinary ELF
contains the new shortcut acknowledgement and lacks all three observation
prefixes present in normal2.iso and fault2.iso.

## REMAINING-ARCHITECTURAL-DEPENDENCIES — BLOCKED

Milestone 3 and all writable gates remain BLOCKED including runtime
issuance, mkdir trial, desktop mutation, reboot persistence, physical
and production writable readiness. Authenticated application to foreground
session binding, protected UAC handoff, borrower attribution and ordered
invalidation through acceptance remain separate work. Retain all
[readiness requirements](hw-usb-11c-4e-readiness.md) including all-route
mediation, Storage Manager provenance, stable FAT object and parent
identity, missing-leaf validation and final reconciliation. USB matrix,
formatting and mutation trials NOT_RUN. No EROFS or O_RDWR change.
