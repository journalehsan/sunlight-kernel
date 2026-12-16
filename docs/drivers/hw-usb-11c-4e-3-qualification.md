# HW-USB-11C-4E-3 — Trusted application and interactive session evidence

2026-12-15 · Existing candidate. Prior evidence and failures retain their
original scope in [4E-2](hw-usb-11c-4e-2-qualification.md),
[4E-1](hw-usb-11c-4e-1-qualification.md) and
[4C-1](hw-usb-11c-4c-1-architecture-decisions.md). New logs are in
`target/4e3/`.

## TRUSTED-APPLICATION-IDENTITY — BLOCKED

SunApp bundle resolution in `sunlight-libc/src/sun_exec.rs` validates
manifest fields, resolves launch entries, and logs launch metadata.
The shell and the `sun-exec` and `sun-open` front ends ultimately use
ordinary spawn with an executable path and arguments and optional environment.
The application ID in a bundle or launch trace has no authenticated binding
to the resulting process. The kernel's `session_image_identity` recognizes
sessiond's shell and Wayland images for their dedicated roles. VFS transport
identifies the actual submitter by PID, incarnation and VM generation.
Membership can survive fork and descriptor ownership can differ from the
submitter. None of those facts supplies a trusted general app-to-instance
association. The missing dependency is an owner-authenticated binding of a
verified launch image and display instance to those exact process coordinates,
with lifetime evidence across exec and exit.

## INTERACTIVE-SESSION-EVIDENCE — PARTIAL

Sessiond owns a live session reference, kind, lifecycle state and component
process generations. Its `SESSION_CURRENT_IDENTITY` handler returns a
summary in Running or Degraded without joining the reply to the VFS caller.
Account activation also covers StartingRequiredComponents. The Login
reattach path documents that the display can be locked independently of
sessiond's state. UAC owns its elevation prompts and authenticated replies,
which give no general interactive-session observation to VFS. The missing
dependency is a caller-bound observation of the matching live graphical epoch
and current foreground and unlocked state from the session and display owners.
A session snapshot cannot establish that this evidence remains valid at use.

## ACCOUNT-MEMBERSHIP-VERIFICATION — PASS (hosted)

Preserved the Account broker's exact-reference credential lookup and the
hosted scheduler verifier. The verifier uses the submitting process's
instance coordinates, its own Account membership and matching UID/GID. It
requires the live sessiond and Account roles and an active broker row
before deadline. It returns an observation only. The native kernel does
not expose this verifier to VFS. There is no runtime identity join to extend
using the current interfaces, so this qualification makes no runtime change.

## O_RDWR-COMPATIBILITY-ASSESSMENT — PASS

Current anchored open behavior deliberately distinguishes descriptor access
mode from mutation. In `sunlight-fs/src/vfs/anchored.rs`,
`open_file_guarded_beneath` checks traversal and file modes, authorizes
truncate and creation before effects, and has explicit branches for sealed,
private and protected paths. Ordinary existing-file opens without a mutation
can reach the backing filesystem even with the write access bit set.
Writes to read-only FAT still fail with EROFS. This is the implemented and
regression-tested contract. The evidence does not establish a general
guarantee that every filesystem accepts such opens.

Keep the existing semantics for this milestone. Any later open-time refusal
should be scoped to the removable publication policy after measuring actual
clients on that route. It would take away the existing root RDWR read path
and change when an error is returned. Preserve access-mode and path error
ordering and avoid silently downgrading an RDWR descriptor.

## READ-ONLY-ENFORCEMENT — PASS (hosted)

The FS fixture replayed root RDWR reads followed by writes at offset zero
and EOF returning ReadOnlyFilesystem. Ordinary credentials were denied on
the existing fixture's mode. The VFS attachment tests exercised immutable
publication policy independently of the fixture. The observation path
retains zero delegation masks and no issuance. Files' hosted status tests
cover the Read-only volume label, disabled mutation actions and rejection
of stale publication evidence. Files presents the effective volume mode.
The presence of a write-capable descriptor does not change it.

## NATIVE-IDENTITY-OBSERVATION — NOT_RUN

The candidate exposes neither runtime Account membership verification on
the ordinary VFS path nor the required caller-bound application and display
evidence. The requested authenticated desktop lifecycle observation is
BLOCKED at those interfaces. No guest desktop run, logout or app-exit
observation, live local filesystem comparison or live FAT write probe was
performed in this milestone. The complete USB matrix was not replayed.

## EXISTING-CLIENT-COMPATIBILITY — PARTIAL

libc stdio `fopen("r+")` requests mode-only O_RDWR, so a caller that
successfully opens and reads the fixture through that mode would fail at
open under a stricter rule. Native and Helios service opens preserve this
flag pattern through the common parser. The protected-boot tooling also
uses existing-file O_RDWR but runs under separate protection policy.
Neither example establishes a shipped app dependency on removable FAT.
Files' outbound copy reads its source and creates destinations exclusively.
Edit reads with read-only flags and requests write/create/truncate for
saving. Neither needs mode-only O_RDWR for those paths. The FS replay
checks both local save/reopen and removable read/refusal. A deployed
native or Helios client inventory on removable FAT remains unverified.

## HOSTED-REGRESSIONS — PARTIAL

Offline hosted x86_64-unknown-linux-gnu suites passed for Account (7),
kernel broker sessions (20), sessiond (27), UAC (18), IPC (188),
sunlight-fs (146) and Files native-svg (35 passed, one ignored). libc
file_ops (9) and volume_access (1) passed. The full libc run was stopped
after the two secret_store tests exceeded 60 seconds, so full libc
qualification remains PARTIAL. The VFS suite had 106 passes and one
historical **FAIL** in
`boot_root_seed_precedes_registration_and_writable_service_publication`
at `file_channel.rs:111` (None unwrap). Prior optional build failures and
retired native attempts remain in the historical ledger.

## OWNERSHIP-GUARDS — PASS

Both `tools/audit_vfs_cutover.py --check` and `--no-growth` passed
with zero references and zero growth. The ordinary
`cargo build --offline --package sunlight-kernel` passed with no
qualification features specified.

## REMAINING-MILESTONE-3-DEPENDENCIES — BLOCKED

The launch and display bindings must join to the actual submitting caller
and live Account reference. Session and instance invalidation must fence
admission through final acceptance, including logout, lock, exec, exit and
authority loss. VFS still owns policy and needs healthy SM provenance, a
pinned FAT parent and missing-leaf verification for any later mkdir trial,
plus accepted-operation and release reconciliation. Future UAC decisions
require foreground authentication. Runtime permission issuance and the
mkdir trial remain disabled. Desktop mutations, reboot persistence,
physical writable readiness and production writable readiness remain
**BLOCKED**. Formatting and wider writable admission remain out of scope.
