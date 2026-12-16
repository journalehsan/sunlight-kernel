# HW-USB-11C-4E-5G — Desktop lifecycle qualification

2026-12-16. Continued [5D](hw-usb-11c-4e-5d-qualification.md),
[5E](hw-usb-11c-4e-5e-qualification.md) and [5F](hw-usb-11c-4e-5f-qualification.md)
under the [4C-1 decisions](hw-usb-11c-4c-1-architecture-decisions.md)
and [4E readiness review](hw-usb-11c-4e-readiness.md). Prior reports
retained. The earlier target/5f directory was absent at intake. New local
evidence lives under target/5g, including builds, commands, serial traces,
captures, driver logs, fault.diff and verify.py.

## AUTHORITATIVE-LIFECYCLE-OBSERVATION — PARTIAL

| Owner | Evidence supplied | Limit |
| --- | --- | --- |
| Account | The trusted /sbin/uac_service issues the login proof. The kernel broker checks registered participants, credentials, expiry and active generation under the scheduler and broker locks. | No ordered subscription for display. A live issuer does not establish responsiveness. The separate sunlight-account-broker metadata service cannot establish desktop login. |
| sessiond | sync_account_session_authority commits state. Only Running Desktop publishes via selector 9 before reply/receive. Receive or timeout withdraws the publication before dispatch. | Even a normal 50 ms receive timeout can break continuity. |
| Application identity | Loader and scheduler identify Files and Calculator. Display retains the authenticated synchronous CREATE_WINDOW creator and compares app, PID, incarnation and VM with a new lookup. | Retirement and replacement invalidate identity. Window pruning and foreground sampling can lag exit. No identity by window title or PID alone. |
| Display and TTY | Display owns focus, lock generation and active routing. Authenticated TTY activation supplies the session ID and epoch. | An undelivered handoff or a change between dispatch boundaries may be invisible. |

In the opt-in debug build, ValidateSessionCaller selector 10 returns the
5E application and membership fields plus the Running publication sequence
in RDI (raw message label). Only trusted display can query it. The kernel
tags accepted nonempty sessiond publications under scheduler serialization
because it alone can bind the publisher to the broker owner and sample
the live participants and image together. The checked counter spans service
restarts within a boot. Exhaustion leaves no publication. There is no new
session registry or input from serial output.

## OBSERVATION-CONSISTENCY — PARTIAL

Display retires a matched epoch before reporting a successor when a newer
publication is observed, even across a missed withdrawal with an identical
SessionRef. Publication numbers are independent of display-local epochs.
A gap in numbers cannot count semantic transitions. Idle renewals can
generate many epochs and extra diagnostic output. Epoch zero means
unavailable. Missing or regressing sequence, inconsistent routing, missing
or mismatched creator or session, and zero lifetime fields cannot confirm
a context. A fresh lookup can confirm a later point. No ordering guarantee
extends to another display process, a stalled observer or a later operation.

## SERVICE-UNAVAILABILITY-HANDLING — PARTIAL

Hosted checks cover participant exit, same-PID replacement, withdrawal,
zero sequence, future timestamp, expiry at exactly 25 ticks and republication.
At 100 Hz this is nominally 250 ms, a diagnostic cutoff chosen to allow
several normal receive intervals. It depends on advancing scheduler time
and another sample. Both fault guests still logged a match after the stall
marker before expiry. A publication within the cutoff establishes only
recent Running evidence. Immediate outage detection is unproven.

## SERVICE-RESTART-LIFECYCLE — PARTIAL

In sea-fault1 and ovmf-fault1 the temporary missing Mezzo presenter unit
left the desktop locked. Ctrl+F1, password login and CREATE reattach PASS
restored Calculator PID 39 with a new epoch (11 and 8 respectively).
The test build then paused sessiond after publication for two guest seconds
and exited with code 1. Both traces show unavailable with creator retained
before exit (SeaBIOS lines 1743/1748, OVMF 1711/1716). sunlightd replaced
PID 33 with PID 40. SERVICE_READY, SESSION-OBS None and the independent
APP-ACCOUNT scan showing historical (1,1) with active=None corroborate
loss of membership. No old match reappeared in capture. Fresh interactive
recovery after supervisor restart, native Account issuer restart and
display restart are NOT_RUN. Silence alone proves no transition.

## NATIVE-DESKTOP-LIFECYCLE — PASS for sampled workflows

Offline, diskless QEMU TCG, two vCPUs and 2 GiB per guest. The drivers
use tools/desktop_tty_ux_gate.py with QMP hardware input. No direct unlock
or session-state injection. Both normal2 traces show Files PID 39, Calculator
41, Alt+Tab to Files and back, Ctrl+W retirement, Files focus and a fresh
Calculator (41,92,96 → 42,93,98 for PID, incarnation, VM). Ctrl+F1
produced inactive with no focus, Ctrl+F2 restored PID 42 (SeaBIOS epoch
60 before handoff and 69 on return, OVMF 59 and 68 at first observation).
Super+L then suppressed focus. Both fault1 traces cover authenticated
fallback as described above.

In sea-normallock2 and ovmf-normallock2, Enter opened the password
form. Password unlock restored Calculator PID 39 at epochs 24 and 23.
Both presenters logged a denied nameserver lookup and exit 143 as in
[5A](hw-usb-11c-4e-5a-qualification.md). Visible unlock succeeded.
A sessiond UnlockCompleted acknowledgement is unverified. Shell logout
with Calculator open showed committed Stopping, LOGOUT PASS, None and
inactive routing. A second password login reached Running (2,1) and
activation with no focus, context unavailable. The surviving Calculator
retained assigned (1,1) with active=None on both guests.

Unsuccessful attempts retained. ovmf-normal1 timed out waiting for
Calculator after Files. sea-normal1 switched successfully but Alt+F4
did not produce the expected return to Files. Both normal2 and both
normallock drivers timed out on unlock after typing at the glance screen
without first opening the password form. These are failed end-to-end
attempts. Only their completed transitions count. first.py, second.py
and native.py preserve the input revisions. verify.py checked all ten
traces for retirement before replacement, sequential local epochs,
nondecreasing nonzero publications on matches and consistency of matched
focus, routing and creator PID. No errors or unmatched epoch records in
summary. A trace ending without retirement says nothing about later state.

## OBSERVATION-ONLY-CONTRACT — PASS

No new permission, consent, storage policy, filesystem decision or
authorization consumer. Selectors 7–9 retain their call shapes. The new
selector is debug-only with SUNLIGHT_APP_OBSERVE=1. The ordinary offline
kernel build succeeded. Mezzo and sessiond sources compare byte-for-byte
with their pre-injection copies. The ordinary ELF lacks DESKTOP-OBS,
SESSION-OBS, INTERACTIVE, APP-ACCOUNT, APP-IMAGE, the publication log
field and 5G-FAULT (markers). Both diagnostic images contain the five
observation prefixes. Only fault.iso contains the fault log prefix.
Ordinary ISO staging was rebuilt from the ordinary ELF.

## EXISTING-CLIENT-COMPATIBILITY — PASS within tested scope

Unchanged client request formats, existing Files and Calculator windows,
session IPC, legacy display tests and ordinary build. No general claim
for arbitrary applications or cross-version diagnostic peers.

## READ-ONLY-ENFORCEMENT — PASS for preservation

No edits to VFS, EROFS, O_RDWR, mount or admission paths in this step.
Prior read-only evidence stands at its original scope. Native media
enforcement replay, mkdir trial, raw access, formatting and writable
admission were NOT_RUN. No new enforcement guarantee.

## HOSTED-REGRESSIONS — PARTIAL

Offline x86_64-unknown-linux-gnu. Display binary 102 passed (all 101
prior plus lifecycle), display library 2, sessiond 27, Account metadata
broker 7 + 12, IPC 188 + 9, shell appstate 30, UAC 18, Mezzo library 5.
Kernel identity.log 28 passed including application_instance, broker
session tests and Account publication and grant cases, overlapping the
initial 25. Mezzo binary FAIL E0152 duplicate panic_impl. Vortex --lib
attempt failed because there is no library target. Shell appstate ran
separately. Prior Vortex telemetry_missing_before_first_sample_is_unavailable,
VFS binary E0432/E0152 and boot_root_seed_precedes_registration_and_writable_service_publication
failures remain open. Full libc and its stalled default_options_are_private_and_bounded
and path_policy_rejects_traversal_and_staging_names remain NOT_RUN here.

## VFS-OWNERSHIP-GUARDS — PASS

tools/audit_vfs_cutover.py --check and --no-growth both succeeded.
Zero ring-0 references and zero growth.

## MILESTONE-3-READINESS — BLOCKED

The observer can diagnose delivered transitions and bound the age of a
sessiond publication. It cannot certify uninterrupted foreground ownership
or fence a submission against concurrent revocation. Remaining prerequisites
include loss-detecting cross-owner lifecycle delivery, exact submitter and
borrower binding, ordered invalidation at final admission, all-route coverage,
Storage Manager provenance, stable object, parent and missing-leaf checks,
reconciliation and a separately protected consent path before issuance.
Milestone 3 was not started. Production and physical writable admission
remain blocked.
