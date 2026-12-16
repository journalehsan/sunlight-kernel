# HW-USB-11C-4E-5F — Interactive observation epochs

2026-12-16. Continued [5E](hw-usb-11c-4e-5e-qualification.md).
Evidence in target/5f/. The unit of ordering is one display process lifetime.

## INTERACTIVE-EPOCH-CONTRACT — PASS

In the opt-in observation build, display compares the existing 5E sample
at its receive-loop boundary. Equality includes routing activity, lock
generation, focused window and PID, authenticated creator (application,
PID, incarnation and VM), TTY activation and corroborated Running Account
reference. An unchanged match retains its nonzero number and increments
a saturating repeat count. A new authenticated activation forces a boundary
even when the handle repeats. Zero denotes unavailable. Checked allocation
cannot wrap; exhaustion leaves subsequent observations unavailable.

## CONTINUOUS-CONTEXT-TRACKING — PARTIAL

Tracking spans consecutive observed states only. No new timer, polling
loop, registry or IPC. Display processes focus, lock and TTY messages
serially and prunes dead windows in existing maintenance. TTY's bounded
send_display_request can fail and still select the TTY surface.
Sessiond withdraws its Running sample after receive, including timeout,
then republishes eligible state. Display can miss both edges between
lookups. Neither process exit nor Account change provides this observer
a complete ordered stream. Silence, intermediate changes within one
dispatch, stalled services and restarts cannot certify continuity.

## ORDERED-INVALIDATION — PASS locally

InteractiveEpoch::observe takes the prior number before replacing the
sample and allocating any successor. INTERACTIVE retire and repeat count
precede epoch and DESKTOP-OBS in output. This is local observation order,
possibly after an IPC reply, not an acknowledgement barrier. Serial is
diagnostic only. A number cannot be compared across display lifetimes.

## OBSOLETE-OBSERVATION-RETIREMENT — PASS locally

Loss of foreground ends a match without retiring the image. Exit retires
the creator independently. Session termination revokes membership even
for surviving images. Neither return to a window nor restoration of the
same Account reference recovers an observed retired number.

## UNAVAILABLE-EVIDENCE-HANDLING — PASS for sampled gaps

Missing live creator, missing Running reference, mismatched activation,
lock, inactive routing and unknown focus yield zero. The authenticated
creator can remain visible in diagnostics without a matched session.
Undelivered transitions remain outside this guarantee.

## DISPLAY-REGRESSIONS — PASS

display.log: 101 passed, including all prior 100. Added stable repeats,
switch and return, lock, inactive routing, withdrawal, mismatch, creator
loss, replacement, fresh session and exhaustion.

## HOSTED-REGRESSIONS — PARTIAL

Offline Linux x86_64 (tests, results): Account 7, IPC 188, sessiond 27
(binary 0), shell state 30, UAC 18, FS 146, Files 35 (one ignored),
libc selection 21, kernel identity/broker selection 29, Mezzo 5 and
VFS library 106 passed. VFS binary FAIL: historical E0432 (usb_volume
excluded on host) and E0152 (duplicate panic_impl). Historical FAIL,
NOT_RUN here: boot_root_seed_precedes_registration_and_writable_service_publication
and Vortex telemetry_missing_before_first_sample_is_unavailable. Full libc
PARTIAL: stalled default_options_are_private_and_bounded and
path_policy_rejects_traversal_and_staging_names NOT_RUN.

## OWNERSHIP-GUARDS — PASS

tools/audit_vfs_cutover.py --check and --no-growth: zero references
and zero growth (check, growth).

## OBSERVATION-LIFECYCLE — PASS for delivered events

Diskless offline QEMU TCG, 2 vCPU, 2 GiB. See final.py, per-guest
command.json, serial.log, captures and sibling logs. order.py checks
retire-before-successor, increasing allocation and agreement with match
status. In order, C means Calculator, F Files, 0C/0F an observed gap with
creator still present. Empty traces are startup failures. No inference
from end of capture. Both normal runs showed two password unlocks,
logout with Calculator open, and fresh desktop (2,1) without focus.
Both fallback runs used fault.diff, locked fallback, Ctrl+F1, password
reattach PASS, logout and fresh login. No deliberate IPC drop or hung
service injection (NOT_RUN); native 0C gaps establish unavailable evidence
but do not identify its cause.

## NATIVE-SEABIOS — PASS

sea2: 1C (89 repeats), lock, unavailable, 2C, 0C, 3C, lock,
unavailable, 4C. Logout left historical assignment (1,1) with active=None.
sea-switch3: 4F → 5C → 6F → 7C, close to 8F, launcher, 9F,
restart 10C → inactive → 11C → 0C → 12C. sea-fallback: 1C → locked
→ inactive → 2C on recovery. Preserved sea-switch2 palette focus timeout.

## NATIVE-OVMF — PASS

ovmf2: 1C (93 repeats), lock, unavailable, 2C, 0C, 3C, lock,
unavailable, 4C. ovmf-switch2: 3F → 4C → 5F → 6C, repeated gaps
through 10C, close to 11F, launcher, 12F, restart 13C → inactive →
14C. Calculator (PID, incarnation, VM) changed from (39,88,94) to
(42,93,98). ovmf-fallback: 3C → locked → inactive → 4C.
Initial sea, ovmf, sea-switch and ovmf-switch FAIL before boot:
sandbox denied QMP socket bind. All retained. pre-normal3.iso excluded.

## OBSERVATION-ONLY-CONTRACT — PASS

Mezzo restored byte-for-byte against target/5a/mezzo.good. Ordinary
offline sunlight-kernel build PASS (ordinary.log); markers shows all
five prefixes absent from ordinary ELF and present in both diagnostic
ISOs. No consent, issuance, inheritance, persistence, Files exception,
foreground authorization or writable expansion. EROFS and O_RDWR unchanged.
mkdir, raw access, formatting and complete USB matrix NOT_RUN.

## MILESTONE-3-ENFORCEMENT-READINESS — BLOCKED

Observation prerequisites remain incomplete: no loss-detecting authority
stream or atomic cross-owner invalidation and submission fence. Still need
exact submitter/borrower binding, protected UAC consent, all-route mediation,
Storage Manager provenance, stable object/parent and missing-leaf checks,
and reconciliation. Runtime issuance, desktop mutations, reboot persistence,
physical and production writable readiness all remain BLOCKED.
