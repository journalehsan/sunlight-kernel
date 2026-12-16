# HW-USB-11C-4E-5H — Observation architecture closure

2026-12-16 · Documentation and source review only.

**OBSERVATION-PHASE-CLOSURE: PASS**

Continuous, instantaneous cross-service observation is **not required**.
The [4B milestone plan](hw-usb-11c-4b-access-architecture.md) separates
advisory status from enforcement and issuance. [4D](hw-usb-11c-4d-qualification.md)
records owner approval of the [4C-1 design](hw-usb-11c-4c-1-architecture-decisions.md)
and qualification of the observation UI. The design requires verified
foreground initiation and confirmation, live eligibility at use and
ordered invalidation. It gives no diagnostic sample authority over a
later operation. Even a perfectly current sample could be followed by
logout before VFS accepts work.

## Completion criterion and evidence

Close observation when the following four checks hold for the qualified
clients and delivered workflows. Reopen it for a failure of these checks,
such as accepting expired evidence or presenting unknown status as a
grant. Additional polling, exhaustive restart coverage and a global event
stream are outside this exit criterion.

| Check | Evidence and extent of the claim |
| --- | --- |
| Identify a window creator without trusting client labels | [5D](hw-usb-11c-4e-5d-qualification.md) binds the authenticated synchronous creation call to Files or Calculator, PID, incarnation and VM generation. Display compares the retained creator with a live lookup. A title, reused PID or later lookup cannot supply missing creation evidence. |
| Correlate a point in time and expose missing evidence | [5E](hw-usb-11c-4e-5e-qualification.md) joins active, unlocked display focus and the last delivered authenticated TTY activation to a matching Running Desktop SessionRef (ID and generation), live Account participants, active membership and current credentials. Historical assignment and independent serial scans cannot complete the join. |
| Retire observed matches locally and bound the age of Running evidence | [5F](hw-usb-11c-4e-5f-qualification.md) retires the previous display epoch before a successor. [5G](hw-usb-11c-4e-5g-qualification.md) also breaks continuity on a newer publication even if the same SessionRef returns between samples. The lookup rejects expired publications. |
| Preserve advisory behavior and isolation | 4D and the [4E review](hw-usb-11c-4e-readiness.md) establish the desktop baseline. 5D–5G keep diagnostics opt-in. 5G records ordinary build marker absence, unchanged client requests and passing VFS ownership guards. No authorization consumer was added. |

A **confirmed match** describes the inputs available at that display
sample. Consecutive repeats describe sampled equality within one display
lifetime. They cannot exclude intervening focus loss and regain, a missed
TTY handoff or a change after lookup. Local retirement is no acknowledgement
from another owner. A boot-scoped publication sequence survives sessiond
replacement, but renewals can occur without a semantic transition. Sequence
gaps cannot count user actions or establish continuous eligibility.

**Unavailable** means the observer cannot confirm a match. Missing or
mismatched creator, activation or Running evidence, a zero or regressing
sequence, inactive routing, lock or exhausted epoch allocation yield no
positive epoch. Epoch zero can coexist with a known creator. Silence
provides no sample at all. Neither condition establishes logout, an
operation denial or permission. Discard stale evidence and require a fresh
match for any later observation.

## What 25 scheduler ticks bound

[Sessiond](../../services/sunlight-sessiond/src/main.rs) publishes a
committed Running Desktop before reply/receive and withdraws it after
receive, including the normal 50 ms timeout, before dispatch. The
[kernel publication path](../../kernel/src/arch/x86_64/syscall.rs) stamps
the publication with scheduler time. At lookup the
[membership check](../../kernel/src/capability/lifecycle.rs) requires
`global_tick.checked_sub(publication_tick)` to succeed with age **0–24**
alongside all other checks. A future stamp or age **25 or greater** fails.
[Display](../../services/sunlight-display/src/main.rs) applies its own
focus, activation and sequence checks.

At 100 Hz the cutoff is nominally 250 ms, allowing several ordinary
receive intervals. It bounds only the age of the sessiond publication
accepted at lookup. Both 5G fault guests still matched after sessiond
stalled, then sampled unavailable before exit. A live participant may
be unresponsive. Expiry depends on advancing ticks and becomes visible
only on another lookup. A stalled display has no deadline to report a
change. There is no wall-clock outage bound, freshness bound for every
owner, guaranteed event delivery, consent lifetime or revocation grace
period. Shortening the interval cannot close the check-to-use race.

5G's **PARTIAL** lifecycle, consistency, outage and restart findings stand.
SeaBIOS and OVMF covered sampled switching, relaunch, lock, password
recovery, logout and fresh login across runs. Sessiond replacement was
observed. Fresh interactive recovery after that restart, native Account
issuer and display restarts remain untested. Visible unlock does not
prove the sessiond acknowledgement. Prior failed attempts, partial hosted
results and unrun cases retain their original status.

## REMAINING-DEPENDENCIES

No further observation work is required for this scope. Evaluate the
following guarantees in enforcement design, retaining the [4E qualification
plan](hw-usb-11c-4e-readiness.md).

* Bind the actual submitter, including shared-VM borrowers and transferred
  descriptions, to authenticated image, instance, current credentials and
  live interactive membership. Recheck at request, decision and admission.
  Pending consent must detect intervening focus loss even if focus returns,
  except for authenticated handoff to protected UAC UI. Require correlated,
  cancellable, replay-resistant consent before any future issuance.
* Require loss-detecting lifecycle coordination and a live guard through
  VFS acceptance. Missing proof, owner loss or stale generations deny
  admission even with dropped notifications. Close dependent epochs to
  new work and wait for earlier admission sections before acknowledging
  revocation. Cancel unaccepted work. Reconcile accepted work through
  authoritative terminal outcome and resource release across owner death.
  Fenced and drained are separate states. Unknown outcomes stay fenced.
* Join Storage Manager's independent provenance, health and lease ceiling
  to one non-system removable VFS publication. Serialize checks of pinned
  objects or anchored parents and missing leaves. Refuse ambiguous FAT
  reuse. Mediate each effect on every route or prove it unreachable,
  including existing opens, descriptor I/O, mappings and namespace changes.
  Retain ordinary traversal, modes, protected boundaries and root checks.

## MILESTONE-3-READINESS: BLOCKED

Full integration and acceptance remain blocked. Observation closure
allows a separate design review. It grants no implementation approval.
VFS remains the sole enforcement owner. Foreground, serial output, a
recent publication and Files UI state confer no rights. No Files or root
exception, inheritance, persistence, raw access, formatting, mount privilege
or writable expansion. Desktop mutations, reboot persistence and physical
and production writable readiness remain blocked.

Preserve zero supported, requestable and effective delegation masks,
unavailable status for invalid or stale evidence, and disabled cut, paste
and creation including shortcuts. Retain permitted reads and outbound copy,
notification clearing, English/Persian shaping, RTL paths, both themes
and existing libc copy and error handling. Preserve read-only and
immutable-root EROFS and existing mode-only O_RDWR behavior. The qualified
mkdir refusal does not establish coverage of existing writable opens.

## MINIMUM-NEXT-MILESTONE-SCOPE

The next separately authorized step is a **design-only enforcement review**
using the [4C route inventory](hw-usb-11c-4c-qualification.md). Its finite
deliverable is a route table identifying the caller, required live proofs,
last reversible point, invalidation order and negative test for each
effect. Record unresolved mode-only open compatibility and per-profile
FAT credential decisions for owner review. Specify how to demonstrate
dropped-event, revoke/use, disconnect and last-close races and unchanged
denied media. Leave unproved routes blocked. No positive grant is needed
for Milestone 3. Isolated consent and native writable qualification retain
their separate Milestone 4 and 5 gates.

5H started no milestone, changed no runtime behavior and replayed no
qualification matrix.
