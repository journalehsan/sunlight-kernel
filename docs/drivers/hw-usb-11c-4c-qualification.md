# HW-USB-11C-4C — Desktop access contract foundation

**Milestone 1 addendum:** [4C-1 decisions](hw-usb-11c-4c-1-architecture-decisions.md)
proposes answers to the approval points below. Owner approval remains pending.
Require verified application, live interactive epoch and provider in the binding;
drain only on original-operation terminal evidence and resource settlement.
The original qualification results below remain historical.

2026-12-15, existing candidate at 4645bf4c8 plus working changes.
[4B](hw-usb-11c-4b-access-architecture.md) milestone 1, **review and specify**.
Hosted model PASS; architecture sign-off BLOCKED. Stop before runtime
integration: no authenticated join of a VFS request to live interactive
Account membership and trusted display identity was established.

## Contract and explicit approval points

* Identity: kernel Caller (PID, incarnation, image generation) plus credentials,
  Account session ID and generation, VFS Service lifetime and distinct attachment
  identity must all match. sessiond's sync_account_session_authority can activate
  during startup or degradation; activation alone is insufficient. Approve a
  synchronous Account membership and foreground check including lock, switch,
  restart and degraded states. Missing proof denies.
* Consent: only an existing trusted system component may prompt on deliberate
  foreground request. Approve the endpoint and ordered invalidation mechanism;
  UAC delegation and vfs_grants are one-use precedents, not write tokens.
  Never trust a payload identity, Files dialog, UID (including zero), inherited
  descriptor or storagectl exit. No raw grants, administration or new reads.
* Scope: SM block admission bounds VFS use. Require live provider, connection,
  lease generation, published mount incarnation and resolved object/parent.
  Approve authoritative non-system removable classification and stable FAT
  identity across aliases/rename. Until then exclude unknown, protected, boot,
  private, foreign nested and read-only targets. No path-prefix delegation.
* Compatibility: keep current RPC version, StorageCtl layout, syscall ABI
  and existing immutable-root EROFS. Proposed separate versioned observation
  request takes target or parent; derive caller from transport. Reply carries
  incarnation, mode, supported/requestable/effective masks and limitation reason.
  Unknown version, malformed masks, stale snapshot or old peer means unavailable;
  never infer rights or retry a mutation. Approve message allocation, encoding,
  quotas, expiry, stale/denied errors and drain acknowledgement before use.

## Mutation inventory and ordering

Apply to native libc, Rust and Helios callers, including relative paths and
descriptor aliases. These are required checks, not claims of complete mediation.

| Route | Required boundary |
|---|---|
| directory.rs open_file / anchored creation | Check create and parent before insertion; existing write intent, append and truncate separately before side effects. Review mode-only open compatibility. |
| Directory mutate / anchored namespace | Separate mkdir, unlink and rmdir. Rename checks both parents, source and replacement victim; retain cross-device refusal. No chmod, ownership, links or other metadata authority. |
| runtime.rs write_file / truncate_file and RPC handles | Recheck actual caller, original open rights and grant generation on sequential, positional, append and size changes. Dup, transfer, shared tables, fork and exec cannot upgrade rights. |
| Copy, move, editor save | Independent source read, create, modify, truncate, rename, replace and cleanup as applicable. Delete source only after confirmed copy. Approve effect bundles and FAT non-root mode semantics separately. |
| Allocation, mapped writes, deferred or alternate I/O | No delegation for uncovered paths. Approve last cancellable point and owner-death accounting per route before enabling. Preserve close, sync and settlement. |

Ordinary kernel default vfs_c2k2b2_candidate gains no authority. Hosted tests
do not exercise native usb_volume. SUNLIGHT_USB_VFS_WRITABLE_FAT=1 is a
build ceiling; USB storage additionally requires PREFLIGHT and usb_write_test.
SM binding, VFS writable mode, checked scopes and healthy owner remain necessary.
Read admission cannot upgrade. No profile changes Files' ordinary client role.

Serialize invalidation against final admission. Cancel pending decisions on
timeout, denial, logout, suspension, retirement, broker loss, downgrade or
withdrawal. Require fresh consent after recovery. Never hold filesystem locks
across prompts. Fence new use before draining submitted work; unknown outcomes
stay fenced. Busy refusal is not withdrawal. Preserve references, authenticated
receipt, withdrawal and lease release; no forced cleanup or automatic replay.

## Hosted qualification

ipc/src/vfs_rpc/desktop_contract_tests.rs is test-only. One slot, one mkdir
and one outstanding operation model capacity and ordering, not production
quotas. Reuses Caller, Service and RequestIds. Synthetic identities exercise
wrong peer, same-UID sibling, reused PID, exec, stale session, broker and mount
generations, replacement, replay, cancellation, parent denial, protected and
read-only media, revoke before/after admission and mismatched settlement.
No real authentication, concurrent execution or native media proof.

Offline x86_64-unknown-linux-gnu logs: target/hw-usb-11c-4c-FeBRDg/.
IPC 182 PASS including three model tests; FS 144 PASS including private FAT
UID and protected boot checks; sessiond 27, UAC 18, SM 6, UI 278 PASS.
Files native-svg 34 PASS, one ignored. libc file_ops 9 PASS; retain [4A](hw-usb-11c-4a-qualification.md)
copy correction, incomplete full libc run and all historical native evidence.
VFS 105 PASS including unrelated descriptor table isolation; historical
boot_root_seed_precedes_registration_and_writable_service_publication FAIL.
Initial package spelling and native binary harness failures retained in
services/core/session; corrected package and hosted library runs above.
Both audit_vfs_cutover.py --check and --no-growth PASS.
Ordinary cargo build --offline -p sunlight-kernel PASS (ordinary, 2m 14s).

Next: milestone 2 observation only after review; no query or UI implemented.
Desktop mutations, reboot persistence, physical writable readiness and
production writable readiness **BLOCKED**. No formatting or native replay.
