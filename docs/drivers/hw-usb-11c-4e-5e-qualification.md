# HW-USB-11C-4E-5E — Authenticated interactive context

2026-12-16. Continued [5D](hw-usb-11c-4e-5d-qualification.md).
Local evidence: target/5e/; final images and guest directories under verified/.
Diskless offline QEMU TCG, 2 vCPU, 2 GiB. Each guest retains command.json,
serial.log, captures and a sibling driver log.

## CROSS-SERVICE-CONTEXT-CORRELATION — PASS for point observations

In the opt-in debug build, sessiond brackets its stable reply/receive
interval with ValidateSessionCaller selector 9. It supplies a reference
only after a committed transition for its Running Desktop. Immediately
after receive (including timeout) it clears the sample before dispatch
or supervision. The field belongs to the trusted sessiond process.
There is no second session table. Only the kernel can compare the exact
broker participants, current task and loaded image under scheduler
serialization. The existing display lookup returns the corroborated
reference in r10/r12 alongside the live creator in r8/r9 and app tag.

## APPLICATION-ACCOUNT-CONSISTENCY — PASS

Display requires the original authenticated CREATE_WINDOW creator,
including app, PID, incarnation and VM generation. The same live lookup
checks current credentials and unexpired active membership, both live
broker participants and the registered owner's published reference.
Historical assignment alone cannot match. APP-ACCOUNT remains a separate
scan with no foreground evidence; no serial record is an input.

## SESSION-FOREGROUND-CONSISTENCY — PASS for delivered handoffs

TTY supplies its desktop handle on authenticated activation including
F2 return. Display compares both ID and generation with the lookup
inside its single-threaded focus sample. A retained activation identifies
the last handoff only. Inactive or locked routing suppresses the creator
and prevents a match. The compositor owns this result, not VFS.

## UNAVAILABLE-EVIDENCE-HANDLING — PASS

Missing or mismatched evidence yields context=unavailable, including
an unknown shell, no focus and intervals of sessiond mutation. Changes
are logged, not every poll. Silence supplies no evidence. A match
expires as a claim about current state immediately after its sample.

## OBSERVATION-LIFECYCLE — PASS

Login activated (1,1) without an application match. Alt+Tab alternated
Files and Calculator. Closing Calculator restored Files. Relaunch
replaced Calculator (39,88,94) with (42,93,98) in window 4 (PID,
incarnation, VM generation). F1 suppressed the match; F2 restored it.
Super+L suppressed focus at generation 1; password unlock restored
Calculator. With Calculator open, logout revoked active membership
despite retained assignment (1,1). Fresh activation (2,1) had no focus.
Missing presenter runs reached locked fallback, F1 password reattach,
logout and fresh login. No synthetic state injection.

## NATIVE-SEABIOS — PASS

verified/sea, sea-switch2 and sea-fallback completed. Preserved
verified/sea-switch (second Calculator visibility timeout) and
preliminary sea-switch (palette focus timeout).

## NATIVE-OVMF — PASS

verified/ovmf, ovmf-switch and ovmf-fallback completed. Preserved
preliminary ovmf-switch (first Calculator visibility timeout).
Preliminary sea and ovmf completed but long records truncated the
context field. Final runs use compact status and activation before
the desktop fields. All preliminary artifacts remain outside verified/.

## OBSERVATION-ONLY-CONTRACT — PASS

Foreground conveys no consent. No permissions issued, inherited or
persisted, no Files exception, no change to EROFS, mode-only O_RDWR
or writable admission. mkdir, raw devices, formatting and USB matrix
NOT_RUN. Mezzo compared equal to target/5a/mezzo.good after the fault
build. Ordinary offline sunlight-kernel build PASS (ordinary.log).
markers records all four diagnostic prefixes absent from the ordinary
ELF and present in both final ISOs. The formatted status is not a
contiguous literal in either diagnostic ISO.

## DISPLAY-REGRESSIONS — PASS

display.log: original 99 passed. display2.log: 100 passed including
missing activation, missing Running evidence, wrong epoch and lock.

## HOSTED-REGRESSIONS — PARTIAL

Offline Linux x86_64 (tests, results and package logs): kernel selection
29 including wrong participant, mismatched epoch and withdrawal with
unchanged membership; Account 7, IPC 188, sessiond 27 (binary 0),
shell state 30, UAC 18, FS 146, Files 35 (one ignored), libc selection
21, Mezzo 5 and VFS library 106 passed.

VFS binary FAIL as in 5D: host excludes usb_volume and conflicts with
the binary panic handler (E0432/E0152). Historical FAIL, NOT_RUN here:
boot_root_seed_precedes_registration_and_writable_service_publication
(filtered) and Vortex telemetry_missing_before_first_sample_is_unavailable.
Full libc PARTIAL: previously stalled default_options_are_private_and_bounded
and path_policy_rejects_traversal_and_staging_names NOT_RUN.

## OWNERSHIP-GUARDS — PASS

tools/audit_vfs_cutover.py --check and --no-growth: zero references
and zero growth (check, growth).

## MILESTONE-3-ENFORCEMENT-READINESS — BLOCKED

Observation prerequisites for enforcement are not all satisfied.
No continuous interactive generation spanning focus loss and regain,
guaranteed handoff delivery, or authenticated submission-time transfer
and invalidation fence to UAC/VFS. No liveness guarantee for a hung
service. Still require exact submitter and borrower correlation,
protected consent, ordered admission, all-route mediation, Storage
Manager provenance, stable object/parent and missing-leaf checks and
reconciliation. Desktop mutations, reboot persistence, physical
writable readiness and production writable readiness remain BLOCKED.
