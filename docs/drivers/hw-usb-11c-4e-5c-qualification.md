# HW-USB-11C-4E-5C — Authenticated application observations

2026-12-15. Continued [5B](hw-usb-11c-4e-5b-qualification.md).
Local artifacts: target/5c/ (serial.log, command.json, captures and sibling
driver logs). The [4C-1](hw-usb-11c-4c-1-architecture-decisions.md)
foreground requirement remains open.

## AUTHENTICATED-APPLICATION-OBSERVATION — PARTIAL

The kernel can establish the live embedded image and its current Account
membership together. It cannot establish the interactive foreground owner
from the current window record. APP-ACCOUNT explicitly reports
foreground_binding=unavailable for every sample, even with a matching PID.

## ACCOUNT-SESSION-EVIDENCE — PASS for live process samples

In the opt-in debug kernel, DebugLog checkpoints from trusted display or
sessiond trigger a scan under scheduler serialization. No PID or session is
parsed from text. For each live observed_application, capability/lifecycle.rs
reuses the hosted membership predicate: match PID, incarnation and VM;
reject exit; require assigned SessionRef, live sessiond and Account roles
with matching participant lifetimes, unexpired active broker row and current
UID/GID. assigned is historical association; only active reports the
revalidated reference. None means unavailable. Unknown images produce no
record. Missing checkpoints supply no evidence; never carry a sample forward.

## FOREGROUND-SESSION-OBSERVATION — PARTIAL

Display reports window ID and owner PID from the IPC badge. It retains
neither the creator incarnation nor the image VM generation in that pair.
Even a live same-PID lookup after replacement cannot prove who created the
window. Sessiond reports Running and its reference separately. DebugLog
triggers a later sample, without an atomic cross-service snapshot, expiry
notification or delivery guarantee. Serial text itself is unauthenticated.
A trusted window-creation binding to the exact task/image, refreshed against
live routing and the same session/interactive epoch, is still required.

## LOCK-STATE-OBSERVATION — PASS for display isolation

sea3 and ovmf3 entered generation 1 with focus None, reached presenter
ready and returned to Calculator after password entry. Active membership
alone does not indicate unlock. This observes display isolation, not a
separate Mezzo transaction completion receipt.

## TTY-HANDOFF-LIFECYCLE — PASS

sea-switch3 and ovmf-switch4 used Ctrl+F1 then Ctrl+F2. Display
reported inactive with no focus, then active with (4,42) restored.
No terminal revoke or new login was needed for this temporary switch.

## APPLICATION-IDENTITY-PRESERVATION — PASS

Both switch runs alternated Calculator and Files via Alt+Tab. Files
(40,89,96) and Calculator (39,88,94) retained active (1,1) across focus
changes. Title-bar close retired Calculator and returned focus to Files.
The new Calculator (42,93,98) had a distinct identity before TTY handoff.

## NATIVE-DESKTOP-QUALIFICATION — PASS for independent observations

Offline diskless QEMU TCG, 2 vCPU, 2 GiB, SeaBIOS and OVMF. In addition
to the four normal3.iso runs, sea-fallback3 and ovmf-fallback3 used
fault3.iso with the 5A missing presenter unit. Both reached locked
fallback, Ctrl+F1, password login, reattach PASS, logout and fresh login.
No injected state or unlock IPC. No authenticated foreground join claimed.

Retained preliminary desktop.iso runs: sea-switch completed; ovmf-switch
missed Files visibility, ovmf missed lock entry and sea missed palette
focus. Repeated activation traces were noisy, so the final build samples
only on service checkpoints. Final ovmf-switch3 timed out awaiting F2
after Running. Kept that attempt and used a separate ovmf-switch4 guest.

## SESSION-TERMINATION — PASS

sea3 and ovmf3 left Calculator open. Session (1,1) reached Stopping with committed
revoke, LOGOUT PASS and None. Display went inactive. The retained image
(39,88,94) still carried assigned (1,1), but active was None at stopping
and on fresh Running (2,1) and activation with no focus. No reassignment
by matching credentials or automatic application teardown.

## OBSERVATION-ONLY-CONTRACT — PASS

No new syscall, credential, session store, permission, Files exception or
policy change. No focus-based consent, inheritance or persistence. EROFS
and mode-only O_RDWR semantics unchanged. USB matrix, mkdir, formatting,
raw access and writable trials NOT_RUN.

## HOSTED-REGRESSIONS — PARTIAL

Offline x86_64-unknown-linux-gnu: PASS kernel selection 28 including
wrong epoch, suspend, reactivate and revoke on a retained noncurrent task;
Account broker 7, IPC 188, sessiond 27 (binary zero), display 98/98,
Mezzo 5, shell app state 30, UAC 18, FS 146, Files native-svg 35
(one ignored), libc launcher/file/volume 21, VFS library 106 (one
historical test filtered). See results and vfslib.log. Additional VFS
binary host target FAIL to compile (usb_volume import and duplicate
panic_impl, vfs.log); the runtime tests belong to the library.

Historical FAIL retained, NOT_RUN here: Vortex
telemetry_missing_before_first_sample_is_unavailable and VFS
boot_root_seed_precedes_registration_and_writable_service_publication.
Full libc PARTIAL; stalled default_options_are_private_and_bounded and
path_policy_rejects_traversal_and_staging_names NOT_RUN.

## OWNERSHIP-GUARDS — PASS

Both tools/audit_vfs_cutover.py --check and --no-growth reported zero
references and zero growth. Mezzo compared equal to target/5a/mezzo.good.
Ordinary cargo build --offline --package sunlight-kernel PASS (ordinary.log).
APP-ACCOUNT, APP-IMAGE, DESKTOP-OBS and SESSION-OBS markers present in
normal3.iso and fault3.iso were all absent from the ordinary ELF.

## REMAINING-MILESTONE-3-DEPENDENCIES — BLOCKED

Not ready for enforcement qualification. In addition to the window and
epoch binding, require exact submitter and borrower attribution, protected
UAC handoff, ordered invalidation through acceptance, all-route mediation,
Storage Manager provenance, stable object and parent identity, missing-leaf
checks and reconciliation. Runtime issuance, desktop mutations, reboot
persistence, physical writable readiness and production writable readiness
remain BLOCKED.
