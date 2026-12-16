# HW-USB-11C-4E — Milestone 3 architecture and readiness

2026-12-15 · 4645bf4c8 plus the existing working candidate. Contract and
source review only. **Ready to prepare negative tests; full enforcement
integration is blocked.** No runtime changes or new qualification results.

## MILESTONE-2-PREREQUISITES

**PASS for observation.** [4D, including 4D-1 and 4D-2](hw-usb-11c-4d-qualification.md)
records owner approval of the design and final native observation pass.
4D-2 established read-only status and post-query mkdir EROFS (30) on both
firmwares. Retain 4D-1 writable/no-grant, SeaBIOS reconnect and Files restart
evidence at their original scope. Neither disabled actions nor read-only
refusals establish mediation of existing files on writable media.

Preserve the Files notification clear, cached SizedFont shaping with Inter
and Noto Naskh Arabic, RTL path direction, both themes and the libc tolerance
for optional preallocation EBADF after exclusive creation. Keep real I/O and
close errors. Retain all prior attempts, including the retired unsettled
seaw timeout despite its clean hash, earlier Persian failure, historical
VFS boot_root_seed_precedes_registration_and_writable_service_publication
failure and incomplete full libc run. No native matrix replay.

## MILESTONE-3-SCOPE

[4B milestone 3](hw-usb-11c-4b-access-architecture.md) is **enforcement
before issuance**. Apply the [4C inventory](hw-usb-11c-4c-qualification.md)
and [4C-1 decisions](hw-usb-11c-4c-1-architecture-decisions.md) to prove
that no ordinary client can mutate through an unchecked route. First
characterize mode-only existing opens; tightening them is a compatibility
decision. Preserve immutable-root and read-only EROFS, ordinary local
access, traversal, object and parent modes, private and protected boundaries.

UAC would record the user's choice in an authenticated reply; SM independently
limits media use; VFS alone retains and enforces any future scoped decision.
All conditions must hold together. No new allow, prompt, grant issuance,
Files exception, permission daemon, formatting, mount privilege, raw grant,
StorageAdmin, WRITE/FLUSH scope or wider admission. Isolated positive consent
is milestone 4; native writable application qualification is milestone 5.

## EXISTING-SERVICE-READINESS

| Owner and source | Reuse | Missing proof or integration |
|---|---|---|
| UAC: services/sunlight-uac/src/bin/uac_service.rs, bin/runas.rs and delegation.rs under the same source root | Existing broker, account prompt UI patterns and bounded one-use delegation | Separate removable decision, authenticated presenter, protected display/input, cancellation and correlated reply. Password elevation, prompt cache and read/execute tokens cannot authorize writes. |
| sessiond: services/sunlight-sessiond/src/main.rs, sync_account_session_authority | ACTIVATE, SUSPEND and REVOKE against Account SessionRef | ACTIVATE includes startup and degraded states. Require a live Running, active, unlocked graphical epoch and authenticated foreground handoff. |
| Account: ipc/src/account_session.rs and services/sunlight-uac/src/bin/account_service/mod.rs | Session ID/epoch, active identity and authority transitions | Bind actual submitting instance and current credentials to live membership through final admission. The feature-gated channel_authorize root check is no general app proof. |
| VFS: ipc/src/vfs_rpc/lifecycle.rs and services/vfs_server/src/{directory,runtime,usb_volume}.rs | Caller and service lifetimes, authorize_write, anchored lookup, descriptor ownership, publication and checked media binding | Caller lacks verified app label and interactive session. A create guard does not cover existing opens; write_file and truncate_file forward caller/token to file state. Require complete per-use mediation, stable target identity and ordered invalidation. |
| Storage Manager: services/sunlight-sm/src/block.rs | Provider, device, connection, generation and lease binding; read admission cannot upgrade | Join authoritative non-system provenance and live health/downgrade to the exact VFS publication at acceptance. A matching lease alone proves neither eligibility nor consent. |

Kernel-authenticated PID, incarnation, address-space generation and current
UID/GID need a trusted launch/image-to-display binding. The session shell
and Wayland identities in kernel/src/process/spawn.rs do not cover arbitrary
apps. Unknown identity fails closed. Keep desktop policy in user space.

## TRUSTED-CONSENT-CONTRACT

Future UI only: a deliberate foreground request and confirmation must belong
to the verified session. Show verified user and app, distinguishable volume
(label as untrusted text), exact target, effects including overwrite/delete,
duration and revocation control. Default deny. Cancel on Escape, timeout,
focus loss except trusted handoff, presenter failure or changed context.
Never prompt on insertion, scan or syscall; hold no filesystem lock across UI.
Bind a single reply to both service lifetimes, pending generation, principal,
publication, scope and effects. Recheck at request, decision and use. Reject
spoofed, duplicate, changed or late replies. Approval requires a fresh action;
never replay a failed operation.

Keep StorageCtl 11 and copied channel 34/35 advisory, RPC v1 and inventory
unchanged. Supported, requestable and effective delegation masks stay zero;
reject nonzero masks. Refresh on focus, restart, identity/topology changes
and failure. No mutation probes or disclosure beyond lookup rights.

| Application state | Presentation and action |
|---|---|
| Absent, unmounted, replaced or stale | Drop stale selections and decisions; rediscover. Mount separately. |
| Old peer, malformed, inaccessible, unknown or unsupported | Unavailable; disable affected actions. Do not infer blanket denial from missing evidence. |
| Read-only, protected, quarantined or writable without grant | Distinguish reasons; no prompt. Keep permitted reads and outbound copy; disable cut, paste and creation including shortcuts. |
| Busy, revoked or removed | Explain, refresh, preserve local edits and offer Save As elsewhere. No safe-removal claim. |
| Uncertain outcome | Report unconfirmed effects separately from denial, partial transfer and close errors; stop retries. |
| Future only: requestable, pending, granted subset | Explicit request, cancellable pending state, then only effective effects with scope and revoke control. Unreachable in milestone 3. |

## LIFECYCLE-CONTRACT

Bind one instance and interactive epoch to one VFS owner lifetime, mount
incarnation and live source/provider/device/connection/lease generations.
Require explicit non-system removable provenance, healthy writable profile,
checked scopes and mount flags. Exclude boot, system, private, protected,
unknown and nested foreign targets. No path, serial or UID shortcut.
Revalidate exact anchored parent plus missing leaf or pinned generation-checked
object under namespace serialization. Rename, replacement or unverifiable FAT
entry reuse invalidates scope. No subtree fallback.

Serialize final check through acceptance with invalidation. Close the epoch
to new admissions and wait for prior admission sections before acknowledging
**fenced**. Missing guard, lost contact or mismatch denies even with dropped
notifications. Cancel pending decisions and unaccepted work on revoke, expiry,
lock, switch, logout, suspension, degradation, exit, exec, credential change,
downgrade, disconnect, withdrawal or dependent authority restart/loss
(Account, sessiond, UAC/display, VFS, SM, provider). Recovery needs fresh
authority; reconnect, remount and reboot restore nothing.

Track accepted work by original owner, attachment and operation generation
past requester death. **Drained** requires authoritative success or confirmed
failure and operation resource release. Neither fencing nor drain proves
durability. Keep close, reference release and required writeback possible.
Permission records never pin mounts. Busy refusal leaves publication intact;
withdrawal fences use. Removed handles permit cleanup only. Require authenticated
sync receipt where applicable, withdrawal, absent mount, released lease,
zero descriptions/references, vacant parent and no unresolved work. Unmount
is not hardware eject. Fence unknown outcomes and retire affected fixtures;
no forced cleanup, automatic retry, repair or writable remount.

## QUALIFICATION-PLAN

**Milestone 3 passes only when all checks below have evidence.** Record
each route, profile, caller, final check, result and side effects. A route
must be mediated or demonstrably unreachable/denied. No positive desktop
grant is needed or permitted. These are future checks, not results.

1. Exercise native libc, Rust and Helios, root and non-root, ordinary,
   read-only and gated writable bindings. Verify direct errno and unchanged
   state before and after observation. Include existing write-only/read-write
   opens without create/truncate, append, create, mkdir and truncate before
   insertion, destructive effects or write-capable handle publication.
2. At namespace commit test relative paths, aliases, parent swaps, FAT entry
   reuse, protected classes, nested mounts, unlink, rmdir, both rename parents,
   source and displaced victim, independent replace and cross-device refusal.
   Check copy source read independently, no move deletion before confirmed
   copy, exact temporary save/modify/replace and no unrelated cleanup unlink.
3. Before irreversible update or handoff test sequential, positional, append
   and size changes against actual caller, original open rights and decision
   generation. No upgrade by later authority, dup, transfer, shared tables,
   fork, exec, PID reuse, restart, same-UID peer, other login or launched
   editor. In-process extensions share host identity; independent extensions
   need separate processes. Deny uncovered allocation, writable shared maps,
   metadata, deferred and alternate paths. Verify no raw authority escapes.
4. Model stale identities, forged decisions, replay and saturation without
   issuance. Separately observe live revoke/use and disconnect on both sides
   of acceptance using existing authorized work with correlated checkpoints,
   never timing alone. Include dropped notifications, owner death, late
   receipts, downgrade, identical replacement and observed busy holder through
   last close. Prove no post-fence acceptance, duplicate effect, stale handle
   reuse or leak. If the boundary cannot be exercised, leave it open.
5. Require unchanged denied media by independent pristine hash, namespace
   and offline fsck.fat -vn on fresh disposable fixtures; distinguish image
   integrity from settlement above. Preserve failures. Hosted models and UI
   cannot qualify live races; any necessary focused guest evidence requires
   separate authorization. No milestone 5 matrix as a substitute.
6. Regress IPC malformed/old peers and stale snapshots, Account/sessiond,
   UAC, SM, FS/VFS, Files keyboard and status, English/Persian shaping and
   RTL in both themes, notification clearing, outbound copy/reopen and libc
   failure cleanup. Check ordinary kernel and gated builds plus both VFS
   cutover audits. Require no new regressions; report historical exceptions
   separately. Before milestone 4 require independent review of coverage.

## OUTSTANDING-ARCHITECTURAL-DECISIONS

Keep the approved owners and isolation model. Obtain explicit owner decisions
on the following where the design does not settle implementation policy:

* Before changing enforcement: accept the measured compatibility impact of
  restricting mode-only opens and the per-profile synthetic FAT UID/GID and
  mode matrix. Specify new denial/stale errors without changing existing EROFS.
* Before relying on live authority: ratify the trusted launch, membership
  and display proof interfaces, provenance and FAT identity guarantees,
  admission guard, per-route handoff and owner-death reconciliation protocol.
  Unprovable cases remain ineligible.
* Before isolated issuance: approve exact effect bundles and temporary-object
  cleanup, decision/cancel/revoke and drain messages, and 4C-1 trial proposals
  (one pending or granted per instance, 64 total including drains, 60 seconds
  pending, five minutes granted, monotonic, no renewal; EACCES/ESTALE/EBUSY
  for new policy/stale/capacity cases). Fail closed on clock or ID exhaustion;
  never evict unresolved work. Require separate approval to start trials.

## MILESTONE-3-IMPLEMENTATION-READINESS

**PARTIAL — full integration and acceptance BLOCKED.** Begin with route
characterization and negative fixtures when authorized. The session join,
stable scope, compatibility decision, admission ordering and live settlement
proof remain open. Trusted positive UX is a later issuance dependency;
its absence must never enable a fallback.

Desktop mutations: **BLOCKED**. Reboot persistence: **BLOCKED**.
Physical writable readiness: **BLOCKED**. Production writable readiness:
**BLOCKED**. No expansion of writable admission.
