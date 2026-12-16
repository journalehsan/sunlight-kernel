# HW-USB-11C-4E-2 — Identity evidence and client compatibility

2026-12-15 · 4645bf4c8 plus existing candidate. Hosted qualification,
x86_64-unknown-linux-gnu, offline logs in target/4e2-dkaZvH/. No guest
replay. [4E-1](hw-usb-11c-4e-1-qualification.md) remains the prior ledger.

## IDENTITY-EVIDENCE-FOUNDATION

**Partial.** The kernel Account broker now exposes active_session_credentials
internally in capability/sessions/launch.rs. It reads registered UID/GID
only for the exact SessionRef in Active state strictly before deadline.
session_allocation_live uses the same predicate. No exported query or token.

The test-only Scheduler::observe_current_membership in capability/lifecycle.rs
compares the submitting task's PID, incarnation and VM generation to VFS
Caller, takes membership from the process, checks both live service roles
and compares current UID/GID with the broker row under the broker lock.
The hosted Scheduler supplies synthetic process records; registration and
transitions use the actual broker. Tested missing membership, changed
PID/incarnation/VM, UID or GID, either role lost, wrong ID/epoch, inactive,
expiry boundary, suspension, reactivation and revoke. Inventory unchanged
across lookup. A matching root member establishes only membership. No
runtime VFS join, image authentication or admission guard was exercised.

## EXISTING-IDENTITY-INTERFACE-READINESS

kernel/src/ipc/vfs_registration.rs process_identity supplies the instance
fields. Shared descriptor ownership is not proof of the issuer. Process
account_membership exists and can carry across fork; it cannot distinguish
an approved launch. The clipboard credential syscall is clipboard-only.
process/spawn.rs session_image_identity identifies shell and Wayland only.
sessiond sync_account_session_authority activates StartingRequiredComponents
and Degraded as well as Running. Account alone cannot prove unlocked,
foreground graphical eligibility. No general authenticated image/display
binding or live interactive proof reaches ordinary VFS requests.

## CLIENT-COMPATIBILITY-BASELINE

**Hosted before/after observation.** sunlight-fs storage_tests::
client_open_baseline_across_attachment_observation used retained anchors,
local tmpfs and separate in-memory FAT attachments with read-only true
and false. The latter models the filesystem boundary only, not SM admission.
UID=GID 1001 and 0; FAT HELLO.TXT observed 0:0 0755. Local authorization
callback permits; FAT create/truncate callback supplies immutable-root
EROFS. Actual service policy is tested separately by VFS attachment tests.

| Client path represented | Measured on both FAT profiles before and after lookup |
|---|---|
| Files source / Edit read_utf8_file / libc read-only | Both callers opened and read all eight fixture bytes. |
| Files exclusive destination create | Root EROFS, user PermissionDenied at parent; new name absent. |
| Edit write_utf8_file (write/create/truncate existing) | Root EROFS, user PermissionDenied at file mode; no truncation. |
| libc and Helios existing WRONLY / RDWR | Root obtained both handles without the authorization callback; RDWR read eight bytes. User PermissionDenied on both. On read-only FAT, root writes at offset zero and EOF returned EROFS. No writable FAT write attempted. |
| Local editor-style save and RDWR reopen | Both callers saved and reopened exact bytes (original then shorter new), including truncation. |

All cases returned to baseline handle count; no FAT device mutations.
Initial probe expected EROFS for non-root creation; retained failure in
probe. Anchored mutation_leaf checks parent write permission first.
Corrected expectation in probe2 and full fs run; no enforcement change.

Native and Linux service opens share compat-linux open_flags::parse in
arch/x86_64/syscall.rs. Added parser coverage for both modes with and
without append; access and append survive without create/truncate.
EOF writes here are positional backend checks, not live append syscalls.
Files UI and libc copy tests ran separately. Edit library tests do not run
its GUI; application flag patterns were replayed at the filesystem boundary.
No end-to-end client errno, native desktop or Linux binary run claimed.

**Projected impact:** refusing existing write-capable opens would break
the observed root RDWR read pattern on affected publications, even for
read-only media. Keep ordinary reads and local access, preserve existing
error precedence and resolve that compatibility decision before tightening.

## DEFAULT-DENY-PRESERVATION

No new permission, inherited decision, publication, prompt or enforcement
change. Zero delegation and immutable-root refusals remain covered. A
mode-only handle is not evidence of consent or of a successful mutation.

## NEGATIVE-REGRESSIONS

Hosted Cargo library passes: kernel broker_session_tests 20, IPC 188,
FS 146, FAT 26, compat-linux 33, Edit 4, sessiond 27, UAC 18, SM 6,
USB 83. Files native-svg binary 35 passed, one ignored. libc file_ops 9
and volume_access 1 passed; full libc remains incomplete. VFS library
106 passed, historical boot_root_seed_precedes_registration_and_writable_service_publication
**FAILED** again at file_channel.rs:111 (None unwrap). Retain prior binary
build failures, Persian failure and retired unsettled seaw despite clean
hash, and [4D](hw-usb-11c-4d-qualification.md) native evidence at original scope.

## OWNERSHIP-GUARDS

Both tools/audit_vfs_cutover.py --check and --no-growth passed: zero
references and zero growth. Ordinary cargo build --offline --package
sunlight-kernel passed. Build evidence only.

## REMAINING-IMPLEMENTATION-DEPENDENCIES

Bind the actual submitter to trusted launch/display identity and live
Account and sessiond eligibility through final acceptance. VFS must retain
policy, UAC authenticate any later decision and SM establish exact healthy
non-system provenance. Resolve mode-only compatibility, pinned FAT parent
and missing-leaf checks, admission fencing and owner-death reconciliation.
Reuse original accepted-operation outcome and resource release independently
of withdrawal and durability; no new live settlement evidence here.

## MILESTONE-3-READINESS

**BLOCKED** pending these dependencies and route and race qualification.
Future mkdir only on an admitted disposable FAT volume remains disabled.
Desktop mutations, reboot persistence, physical writable readiness and
production writable readiness remain **BLOCKED**.
