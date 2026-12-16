# HW-USB-11C-4E-5B — Desktop session termination and focus

2026-12-15. Continued [5A](hw-usb-11c-4e-5a-qualification.md).
Evidence under target/5b/: each guest has command.json, serial.log,
qemu.log and available captures; sibling logs record driver checkpoints.
Offline diskless TCG, 2 vCPU, 2 GiB, virtio VGA. No guest state editing.

## STALE-FOCUS-ROOT-CAUSE — PASS

Replayed 5A normal2.iso in before. As in 5A sea2, session 1 stopped,
Account revoke committed, sessiond reported None and display went inactive.
When session 2 became active, window 2 of Calculator PID 39 regained focus.
The observer accurately reported the compositor's real routing decision:
focused_window_idx selects the last visible focusable window. The TTY
sent identical deactivation messages for a VT switch and terminal handoff.
Removing the old shell exposed the surviving window. Filtering the log
would have left keyboard routing unchanged.

## APPLICATION-LIFETIME-CONTRACT — PASS

sessiond begin_stop revokes Account authority and stops managed shell,
Wayland and optional components. finalize_stop retires runtime state.
There is no general teardown of independently launched native processes.
kernel/src/process/application_instance.rs ties image identity to a live
caller, incarnation and VM. Replacement retires the previous image;
scheduler finish retires it on exit. Neither losing focus nor losing an
Account session constitutes exec or exit. No PID sweep or synthetic retirement.

## SESSION-TERMINATION — PASS

Only a definitive Stopped or Failed poll in tty_server marks
SESSION_DEACTIVATE word 0 as SESSION_ENDED. A poll miss retains the handle.
Display validates the existing TTY caller. Temporary VT switches retain
zero and preserve focus. Session and display observations are asynchronous;
None in sessiond and inactive in display are separate checkpoints.

## FOREGROUND-STATE-RETIREMENT — PASS

After releasing keys and drag state, display minimizes retained focusable
windows on terminal handoff, excluding the lock presenter. This covers
windows behind the shell and on other workspaces. Existing activation
restores minimized windows. No process, image or window is destroyed.
This qualifies delivered handoffs only; no new delivery guarantee or
cross-user window access control is implied.

## FRESH-SESSION-ISOLATION — PASS

sea2 and ovmf: sessions 2 and 3 activated with focus None after
Calculator was left open each time. No image retirement was required.
This result covers inherited foreground focus only.

## NATIVE-LOGOUT-QUALIFICATION — PASS

SeaBIOS sea2 and OVMF ovmf each completed two confirmed shell logouts
and three desktop logins. sea-switch2 and ovmf-switch3 independently
launched Files and Calculator, alternated via Alt+Tab three times and
closed Calculator via its title bar. Focus alternated between (3,40)
and (2,39). Calculator retirement (39,88,94) returned focus to Files.

Preserved attempts: repro failed to bind sandbox QMP. sea, sea-switch
and ovmf-switch2 timed out before Calculator visibility; ovmf-switch
timed out before Files visibility. These are inconclusive for logout.
Later runs limited concurrency, separated switching from lock tests
and added a palette focus wait to the driver.

## LOCK-AND-RECOVERY-REGRESSIONS — PASS

sea2 and ovmf each completed two Super+L presenter unlocks with password
entry. sea-fallback and ovmf-fallback used the 5A missing presenter
unit fault in fault2.iso. Both reached locked fallback, Ctrl+F1,
authenticated TTY reattach, LOGOUT PASS and a new Running session with
no inherited focus. No injected unlock or Account transition.

## DISPLAY-REGRESSIONS — PASS

display2.log: 98/98 including all original 97. display.log preserves
the first new test failure: the host fixture had no mapped scanout.
The test checks fresh focus while active and restores windows with
scanout disabled as in other routing tests.

## OBSERVATION-ONLY-CONTRACT — PASS

No new authority or observation path. APP-IMAGE, SESSION-OBS and
DESKTOP-OBS are independent. Window owner PID is not an authenticated
application binding. Offline hosted results in results and package logs:
kernel identity/broker selection 27, IPC 188, Account broker 7, sessiond 27
(binary compiled, zero tests), Mezzo 5, shell state 30, UAC 18, FS 146,
Files 35 (one ignored), libc launcher/file/volume selection 21 passed.

Unrelated suites NOT_RUN here. Preserve 5A Vortex FAIL
telemetry_missing_before_first_sample_is_unavailable and historical VFS FAIL
boot_root_seed_precedes_registration_and_writable_service_publication.
Full libc remains PARTIAL: default_options_are_private_and_bounded and
path_policy_rejects_traversal_and_staging_names previously stalled.

## OWNERSHIP-GUARDS — PASS

tools/audit_vfs_cutover.py --check and --no-growth: zero references,
zero growth. Restored Mezzo byte-for-byte against 5A mezzo.good.
Ordinary cargo build --offline --package sunlight-kernel PASS (ordinary.log).
markers records offsets for APP-IMAGE, DESKTOP-OBS, SESSION-OBS, shortcut
acknowledgement and a literal fault string. All three observation prefixes
are absent from the ordinary ELF and present in both test images. Shortcut
acknowledgement remains. Literal fault string search is inconclusive in
both images; guest behavior determines fallback coverage.

## REMAINING-MILESTONE-3-DEPENDENCIES — BLOCKED

Milestone 3 and every writable readiness gate remain BLOCKED. Authenticated
session/application binding, protected UAC handoff, borrower attribution,
ordered invalidation, all-route mediation, Storage Manager provenance,
stable object and parent identity, missing-leaf checks and reconciliation
remain outstanding. Runtime issuance and mkdir trial disabled. EROFS and
O_RDWR unchanged. USB matrix, formatting and writable trials NOT_RUN.
