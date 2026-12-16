# HW-USB-11C-4B — Desktop removable-volume access (2026-12-14)

**Architecture review only.** Adopt the direction of [4A](hw-usb-11c-4a-qualification.md)
with one refinement: the session establishes who can consent; the beneficiary
is one authenticated application instance, never every process in the session.
Storage manager (SM) admission sets a ceiling. VFS decides each filesystem
operation. No new authority exists as a result of this review.

**Desktop mutations, reboot persistence, physical writable readiness and
production writable readiness: BLOCKED.** No native replay, formatting,
admission change or new runtime evidence. [11C through 11C-4](hw-usb-11c-qualification.md)
and 4A retain all attempts, failures, retired fixtures and outstanding gates.

## Existing behavior and reuse (candidate source review)

* **Session.** In `services/sunlight-sessiond/src/main.rs`,
  `sync_account_session_authority` uses Account session ID and generation.
  Starting required components, running and degraded request activation;
  stopping, stopped and failed request revocation; other states request
  suspension. Account rechecks authority. Reuse this lifecycle, but an
  activation notification alone neither proves interactive consent nor
  authenticates a particular filesystem request.
* **Caller.** `ipc/src/vfs_rpc/lifecycle.rs` distinguishes PID, process
  incarnation and address-space generation from service endpoint, owner
  lifetime and mount epoch. `services/vfs_server/src/runtime.rs` separates
  descriptor owner checks, shared tables, re-keying and retirement. These
  provide lifetime checks; Caller alone contains neither Account session
  nor removable attachment identity. A service epoch cannot name a disk.
* **Capabilities.** `ipc/src/vfs_grants.rs` and
  `services/sunlight-uac/src/delegation.rs` provide a precedent for one-use
  read/execute delegation with kernel mint checks. The separate
  `sunlight-fs/src/policy.rs` broker_mint_fs_capability restricts subjects to
  services owning their state; validation checks issuer, subject, rights and
  path scope. Neither is a renewable desktop write permission. Reuse
  identity, bounded issuance and cancellation patterns, not those tokens
  or a trusted service name supplied by a client.
* **Desktop and control.** `sunlight-files/src/removable.rs` uses public
  StorageCtl discovery. The current single-candidate /mnt presentation
  does not convey effective access. See `ipc/src/storage.rs` and
  `kernel/src/arch/x86_64/syscall.rs`: has_storage_admin requires UID zero
  and StorageAdmin. Administrative control and privileged forwarding are
  distinct from ordinary open and namespace requests. The storagectl child
  transfers no rights to Files; its exit cannot prove mount state.
* **Filesystem.** In `services/vfs_server/src/directory.rs`, authorize_write
  passes a user actor, no scoped capability and no UAC approval to can_write.
  The separate runtime exception requires storage administration. The UAC
  runtime rule concerns /run. For a missing leaf the anchored create guard
  (`sunlight-fs/src/vfs/anchored.rs`) runs before creation. Ordinary home,
  private data and temporary directory rules do not cover /mnt, even for
  root. Existing non-truncating write opens can take mode checks without
  the create guard. This limits the evidence; it is neither consent nor
  proof that all mutations are denied.
* **Media.** `services/sunlight-sm/src/block.rs` binds grants to provider,
  generation, lease and device identity. In `services/vfs_server/src/usb_volume.rs`
  writable operation requires the writable profile, matching binding and
  checked scopes. Read admission cannot upgrade itself. VFS owns FAT
  validation and publication; see `services/vfs_server/src/directory/attachment/native.rs`
  and `sunlight-fs/src/vfs/attachment.rs` for disconnect and withdrawal.
  Retained roots and live descriptions matter independently of UI state.
  The [USB owner](../architecture/ownership-boundaries.md) retains transport,
  DMA and outcome responsibilities.

**Historical observation, not a new test:** both 11C-4 attempt 4 desktops
had writable admission but folder creation, inbound paste and text creation
hit DeniedImmutableRoot → ReadOnlyFilesystem → EROFS (30). This is correct
policy, not a production defect or evidence of a read-only remount. Attempt 5
verified outbound copy and editor reopen after the independent libc correction:
optional preallocation EBADF after exclusive creation is tolerated; real I/O
and destination close failures still count. Preserve that correction and its
cleanup tests. Clean unchanged images do not establish write persistence.

## Proposed contract (not implemented)

### Decision and ownership

1. The kernel authenticates the actual caller, credentials, image lifetime
   and trusted IPC peers. Account and sessiond establish live membership
   and interactive eligibility. A trusted user-space consent broker obtains
   the user's decision. The kernel does not choose desktop policy.
2. VFS resolves a requested target to a published, explicitly eligible
   removable attachment. SM remains the sole media admission authority.
   Reuse the live lease and provider binding; never send raw grants, device
   handles, WRITE/FLUSH scopes or StorageAdmin to an application or prompt.
   No new media, profiles, mount privileges or fallback paths qualify.
3. The broker binds a single-use decision to a pending request. VFS accepts
   it only over an authenticated channel after rechecking all identities.
   Keep a bounded, revocable VFS record keyed by Account ID/generation and
   UID, caller incarnation/image, VFS owner epoch, mount incarnation and
   its live source/connection/lease generation, resolved scope, operation
   mask and grant generation. Reject replay, ambiguity, exhausted capacity
   and stale replies. No durable grants or transferable bearer strings.
4. VFS allows a mutation only if **all** hold: live principal and matching
   consent; eligible, healthy, writable binding; supported operation;
   resolved target within scope; normal traversal, object, parent, mode,
   descriptor and protection checks satisfied. The new positive rule would
   cover only the ordinary immutable-root exclusion for this verified
   attachment. Never OR consent into a general denial. Protected paths,
   system/boot volumes, private state, nested foreign mounts and read-only
   flags remain hard boundaries. Unknown classification denies delegation.

Existing reads, listing and outbound copy retain their existing checks.
Consent grants no additional read, execute, ownership or administrative
rights. A missing grant cannot be inferred from a UID, app name, path,
device serial, login, successful mount, previous open or user gesture.

### Operation and lifetime rules

* Distinguish create file, mkdir, modify/append, truncate, rename, replace,
  unlink and rmdir. Resolve relative paths and aliases through VFS. Check
  the anchored parent and missing leaf or existing object at commit under
  namespace serialization. Reject stale resolution or scope escape. Check
  both rename parents, source and displaced destination; preserve cross-device
  refusal. A copy needs independent source read and destination permissions;
  a move by copy needs separate source deletion after confirmed copy.
* Check write intent even without create/truncate, then revalidate the
  actual caller, original grant generation, attachment and open rights on
  every mutating descriptor operation, including positional writes and
  size changes. A new grant cannot upgrade an old description. Deny any
  unmediated mutation route, including writable shared mappings, until it
  has equivalent checks and revocation. Duplicate/shared descriptors retain
  normal offsets and references but confer no new authority. Fork, transfer,
  exec re-keying, PID reuse and app restart cannot carry consent forward.
* Serialize revocation against admission of each mutation. Cancel pending
  prompts and prevent new work on user revoke, loss of active session,
  logout, principal retirement, broker or VFS authority loss, media downgrade,
  withdrawal or disconnect. Require fresh consent after suspension or
  replacement. Never wait for a dialog while holding filesystem locks.
  Drain already admitted work to an authoritative outcome; revocation
  cannot undo submitted I/O. Distinguish revocation requested from drained.
* Permission records do not pin mounts. Revocation leaves close, reference
  release and owner-required writeback/settlement possible. Preserve busy
  refusal for live holders; a refused unmount is not withdrawal. Once
  withdrawal starts, fence new use. Removal invalidates old handles for
  access even if cleanup must wait. Never retarget them to a replacement.
  Preserve synchronization, authenticated receipt, withdrawal and lease
  release checks. Unknown outcomes stay fenced; no forced release, automatic
  replay, repair or writable remount. Unmount is not hardware eject.

### Application and permission interface

Propose a versioned VFS query for the authenticated caller and resolved
target or parent. Return attachment incarnation, media mode, supported,
requestable and effective operations, and reason for limitations. Keep
public inventory separate. Results are advisory snapshots: invalidate on
identity or policy changes, refresh on focus/restart and after failures,
and recheck on use. Never probe permissions by creating a file.

| State | Required behavior |
|---|---|
| Absent, unmounted or replaced | Clear stale selections and prompts; rediscover. Mount remains separate. |
| Unknown, old service or unsupported operation | Show unavailable or unknown; disable affected actions. Do not infer writable. |
| Read-only media or mount | Allow permitted reads; explain read-only, no permission prompt. |
| Writable, policy denied | Explain restriction; no elevation or repeated prompts. |
| Writable, consent available or pending | Offer explicit request; show pending and allow cancellation. |
| Granted subset | Enable only effective operations; show scope and revocation control. |
| Busy, revoked or removed | Identify the condition, retain unsaved local work and refresh. Never claim safe removal from a click. |
| Outcome uncertain | Report unconfirmed changes separately from denial; stop retries and await reconciliation. |

Only a deliberate foreground request opens trusted UI showing verified app,
user, distinguishable volume, scope, exact effects (including overwrite or
delete) and duration. Treat media labels as untrusted text. Default to deny;
Cancel, Escape, timeout, stale identity and prompt failure grant nothing.
No prompt on insertion, background scan or ordinary syscall. After approval
require a fresh intentional operation; never replay a failed mutation.
Report actual errors, partial copies and close failures. Separate operation
success from durable synchronization. Offer Save As to permitted storage.

Files uses the same interface as every client. An editor's temporary save
and replacement need more than modify permission; a player needs no mutation
for playback, and recording/export needs destination rights. Opening from
Files does not delegate to another app. Independently trusted extensions
need separate authenticated processes; in-process code shares host authority
and cannot be isolated by this scheme.

Keep existing syscall ABI, inventory layouts, one-use grants and current
EROFS behavior for the documented refusals. Old clients get no implicit
grant or prompt. Complete mediation may restrict previously mode-only
existing-file opens; review that compatibility change explicitly across
native libc, Rust and Helios paths before enabling any grant. Preserve local
filesystem behavior and ordinary builds without the writable profile.

## Dependencies and decisions required before implementation

| Missing integration | Review question (conservative default above) |
|---|---|
| Authenticated join of VFS caller to live Account session, image and trusted display identity | Which existing authority proves membership at commit, including lock, switch, degraded startup and broker restart? |
| Trusted consent endpoint, cancellation and revocation ordering | Which service owns prompts and how does VFS observe invalidation synchronously if a notification is lost? |
| Authoritative removable classification and stable scoped object identity | Which metadata excludes system media and survives aliases safely? Can FAT support selected-object or subtree scope across rename, or must those requests fail? |
| Operation mapping and FAT credential semantics | Which rights bundles cover atomic save and cleanup without granting unrelated deletion? How do synthetic owner/mode checks constrain non-root users? |
| Versioned query, bounded grant storage and failure reporting | Which IPC extension, quotas, expiry, stale/denied errno mapping and drain acknowledgement preserve existing callers? |
| Coverage of asynchronous work, mappings and shared descriptions | Where is the last cancellable point for each route, and how is unresolved work accounted for after owner death? |

## Incremental milestones and required evidence (future work)

1. **Review and specify.** Resolve the questions above. Inventory all mutation
   routes and build profiles, define wire compatibility and lifecycle ordering.
   Model spoofed identity, reused generations, replay, capacity and owner loss.
2. **Observation only.** Add caller-effective queries and ordinary client UI
   with no new allows. Test old peers, stale snapshots, denial, localization
   (English/Persian, RTL), light/dark, keyboard cancellation and responsiveness.
3. **Enforcement before issuance.** Verify negative cases for existing opens,
   aliases, both rename ends, descriptors, mappings, protected volumes,
   read-only bindings, same-UID peers, other sessions, fork/exec and extensions.
   Exercise simultaneous revoke/use, disconnect and busy last-close with
   observed live holders. Prove no raw authority and no changed denied media.
4. **Scoped consent in isolation.** After review, exercise trusted approval,
   cancellation, expiry and restart on disposable fixtures. Test Files,
   editor save/replace and another independent client. Verify exact content,
   listing, partial failures and no replay. Run hosted session, policy, VFS,
   SM, Files, UI and libc copy regressions, ownership audits and ordinary
   kernel build. Track 4A's VFS boot-order failure and incomplete libc suite
   separately; hosted results cannot qualify native behavior.
5. **Separately authorized native qualification.** Start focused SeaBIOS and
   OVMF Q35 two-vCPU runs with fresh images and verified contender binding
   and rejection. Require real GUI operations, root and non-root isolation,
   live removal/reinsertion, busy refusal and release, sync receipt, absent
   mount, released lease, zero descriptions/refs, vacant parent, no unresolved
   work, S5 and host exit 0. Preserve every attempt. Independently compare
   pristine hashes for negatives, expected changed files and untouched data
   for positives, and offline fsck.fat -vn. Retire uncertain fixtures.
   Only then verify exact persisted bytes and namespace after a fresh boot
   with a read-only copy of a clean changed image and no inherited consent.
   Wider matrix, physical and production decisions require separate gates.
