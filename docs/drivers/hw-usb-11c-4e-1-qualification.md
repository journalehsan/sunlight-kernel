# HW-USB-11C-4E-1 — Enforcement before issuance

2026-12-15 · 4645bf4c8 plus existing candidate. Hosted tests and contract
review only. [4D](hw-usb-11c-4d-qualification.md) records approval of the
owner split and isolation model. The choices below refine
[4C-1](hw-usb-11c-4c-1-architecture-decisions.md) against
[4E](hw-usb-11c-4e-readiness.md); they are proposals pending ratification.

## IDENTITY-CONTRACT

**Established:** VFS RPC Caller distinguishes PID, incarnation and address
space generation. Shared descriptor table ownership differs from the actual
issuer. Account SessionRef distinguishes session ID and generation; sessiond
can activate Account during startup or degradation. Neither activation nor
the existing shell/Wayland image checks authenticate an arbitrary desktop app.

**Proposed:** VFS joins the submitting Caller and current UID/GID to trusted
launch image and display identity, Account membership and a Running, active,
unlocked graphical sessiond epoch. Require live proofs at final use and,
later, request and confirmation. UAC authenticates the foreground decision;
VFS alone retains it. No label supplied by an app, UID (including root),
descriptor transfer, fork, exec, PID reuse or second login substitutes for
this join. Missing proof denies. No persistence or inheritance.

## FAT-OPERATION-SCOPE

**Established:** FAT canonical spelling does not supply a stable object ID
(sunlight-fs storage_tests::canonical_fat_spelling_and_honest_identity_capabilities).
SM admission is a ceiling. No desktop effects are delegated.

**Proposed:** mediate all eight effects independently; enable none in M3.
For a later first trial consider mkdir only at one missing leaf under a
pinned parent, with alias/collision and parent generation checked under the
namespace lock. If parent identity cannot be proved, even mkdir stays out.
Defer file creation and subsequent modify/append, truncate, rename, replace,
unlink and rmdir pending stable object identity across FAT entry reuse.
Rename requires both parents, source and any victim; replace and temporary
cleanup are separate effects. No subtree, metadata, allocation, shared
writable map, raw access or formatting. Deny uncovered alternate routes.

Require SM proof of healthy non-system removable origin, source, provider,
device, connection and lease generations joined to VFS service lifetime,
publication incarnation, writable mode and scopes. Reject private, boot,
protected, quarantined, unknown or foreign nested targets. Recheck traversal,
synthetic credentials, parent/object modes and mount flags independently.

## COMPATIBILITY-CONTRACT

**Established:** directory.rs create authorization does not establish coverage
of existing mode-only opens. Neither UI state nor zero masks prove denial.
Keep StorageCtl 11, copied 34/35, RPC v1 and old-peer unavailable behavior.

**Proposed:** preserve local access, ordinary reads, outbound copy, existing
EROFS and real partial I/O and close errors. Deny uncovered removable write
opens before publishing a handle, including O_WRONLY/O_RDWR without create
or truncate and append. Never silently downgrade. Use EACCES for new policy
denials and ESTALE for invalidated bindings. No Files exemption. Measure
native libc, Rust and Helios as root and non-root on local, read-only and
gated writable profiles first: record errno, handle, bytes and namespace
before/after observation, including tools opening read-write just to read.
Record synthetic UID/GID and modes per profile. Impact remains unmeasured.

## REVOCATION-ORDERING

**Established:** publication changes stale old views. This is not a live
inter-service admission barrier. **Proposed:** serialize epoch closure with
final validation through acceptance. Check before open insertion, truncation
or publication, namespace commit, and each sequential/positional write,
append or resize before irreversible update or owner handoff. Check original
description rights and decision generation; later approval cannot upgrade it.

If closure wins, cancel pending replies and unaccepted work without effects.
If acceptance wins, retain the original operation. Acknowledge fenced only
after closing admission and waiting for earlier admission sections to exit.
Apply to revoke, expiry, lock, switch, logout, degradation, suspend, exit,
exec, credential change, removal, downgrade, withdrawal and authority loss
or restart. Missing guards deny even if notifications are dropped. Reconnect
and restart restore nothing.

## RESOURCE-SETTLEMENT-CONTRACT

Reuse [final descriptor settlement](hw-usb-11b-2b-3b-2b-qualification.md):
live references give busy without withdrawal; final close or acknowledged
owner retirement releases the service row. Keep cleanup and required writeback
possible; removed handles are cleanup only. Decisions never pin mounts.

**Proposed join:** retain original owner, attachment and operation generation
past requester death. Drained requires authoritative success or confirmed
failure plus operation resource release. Cancellation, DMA release, a new
owner or a clean image cannot establish outcome. Preserve partial results;
unknown remains fenced, retire affected fixtures without retry, forced
cleanup, repair or writable remount. Separately require applicable authenticated
sync receipt, withdrawal, absent mount, released lease, zero descriptions
and references, vacant parent and no unresolved work. Drain alone proves
neither durability nor eject.

## NEGATIVE-TEST-FOUNDATION

**PASS at hosted scope.** Offline x86_64-unknown-linux-gnu logs in
target/4e1-3O3GU1/. No live decision, hardware submission or race inferred.

| Boundary | Executed evidence |
|---|---|
| Default refusal | VFS attachment test now checks Write and Delete alongside Create/Mkdir for root and user around observation. This exercises immutable-root authorize_write, not every syscall. |
| Missing consent, expired instance/session, revoke | Existing IPC desktop_contract_tests slot rejects empty/pending use, changed caller, login or epoch and revoked IDs even after fresh approval on identical bindings. Added GID and device generation mismatches. Synthetic transitions only, no clock or authentication proof. |
| Removed/replaced, protected or unavailable | FS observation, withdrawal, republication and quarantine tests; slot rejects changed connection, lease, protected, unknown and read-only media. |
| Unsupported operations | FAT chmod returns Unsupported with unchanged mode. IPC rejects every single-bit delegation, including reserved bits and matching forged masks, across all seven observation states. Codec rejection is not syscall mediation. |
| Accepted outcomes | USB request_outcome late cancellation preserves success, device failure and indeterminate results through DMA release without retry. IPC slot rejects wrong receipts and partial settlement. Separate layers, no live end-to-end drain claim. |

Cargo library passes: IPC 188, FAT 26, FS 145, sessiond 27, SM 6, UAC 18,
USB 83, UI default 278 and svg 279. Files native-svg binary 35 passed,
1 ignored. libc file_ops 9 and volume_access 1 passed; full libc remains
incomplete. VFS library **PARTIAL**: 106 passed, historical
boot_root_seed_precedes_registration_and_writable_service_publication
**FAIL** at file_channel.rs:111 (None unwrap). Initial hosted binary attempt
failed E0432/E0152; retained separately from library evidence. Both
audit_vfs_cutover.py --check and --no-growth PASS, zero references and growth.
Retain 4D observation, notification, Persian/RTL and libc copy corrections,
earlier failures and retired unsettled seaw. No native matrix replay.

## OUTSTANDING-OWNER-DECISIONS

1. Accept measured client impact, FAT credential matrix and errno precedence
   before tightening existing opens.
2. Ratify launch/display and live membership proof interfaces, SM provenance,
   FAT parent/object guarantees and the proposed narrow effect boundary.
3. Ratify guard acquisition and closure, each route's acceptance point,
   receipt correlation and owner-death reconciliation before integration.
4. Separately before issuance approve trusted UI, exact bundles and cleanup,
   decision/cancel/revoke/drain messages, limits, timeouts and capacity errors.
   The 4C-1 trial values remain proposals.

## MILESTONE-3-IMPLEMENTATION-READINESS

**BLOCKED.** Next: characterize clients and obtain decisions 1–3. Implement
the missing authoritative joins and guards through existing owners only once
approved. Acceptance then requires route-by-route denial or unreachability,
observed races on both sides of acceptance including owner death and lost
notifications, independent unchanged-image and settlement evidence, ordinary
and gated build checks and independent coverage review before issuance.
No new rights, issuance, admission expansion or enforcement change here.

Desktop mutations **BLOCKED**. Reboot persistence **BLOCKED**.
Physical writable readiness **BLOCKED**. Production writable readiness **BLOCKED**.
