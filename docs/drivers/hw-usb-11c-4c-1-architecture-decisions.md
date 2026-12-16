# HW-USB-11C-4C-1 — Desktop access decisions

2026-12-15 · 4645bf4c8 plus existing candidate. **Ready for project-owner
review and approval of the design and observation only.** No approval assumed.
Runtime issuance remains blocked by the dependencies below. This supplements
[4C](hw-usb-11c-4c-qualification.md) and retains [4B](hw-usb-11c-4b-access-architecture.md)
operation rules, build ceilings, evidence and later gates.

## 1. Authenticate the execution instance

Approve the kernel-authenticated VFS Caller (PID, process incarnation, address
space generation) plus current credentials, trusted launch/image identity,
Account SessionRef (ID and generation), and live interactive epoch. Bind to
the actual submitting process even for a shared description. In-process
extensions share its authority; independent extensions need separate processes.

The lifetime fields in ipc/src/vfs_rpc/lifecycle.rs do not identify a package.
kernel/src/process/spawn.rs session_image_identity identifies sessiond-launched
shell and Wayland, not arbitrary apps. The proof path in
kernel/src/arch/x86_64/syscall.rs checks trusted Wise Owl console/brain roles;
kernel/src/delegated_caller.rs supplies bounded one-shot retirement patterns.
Do not broaden those roles or accept client instance strings. Require a
trusted launch-to-image/display-name binding and authoritative process-to-Account
membership lookup; unknown images stay ineligible. Recheck at request, decision
and final admission. Test forged labels, same UID including root, another login,
PID reuse, fork, exec, credential change and launch of an editor from Files.
None may acquire or inherit approval.

## 2. Use UAC for consent; sessiond for eligibility

Approve a distinct consent operation at the existing sunlight-uac service.
services/sunlight-uac/src/bin/uac_service.rs delegates root-proof operations;
bin/runas.rs hosts the account_prompt UI. Neither that password flow nor
the mock prompt cache in session.rs proves removable consent. No elevation,
cached approval, Files-owned prompt or new permission daemon. VFS alone holds
the resulting scoped decision. sessiond/src/main.rs sync_account_session_authority
can activate Account during startup and degradation. Require Running, active,
unlocked graphical membership and verified foreground initiation and confirmation.
Background focus loss cancels a pending user decision except for the authenticated
handoff to trusted UI; focus alone cannot grant rights.

Missing: authenticated UAC presenter and protected input/display association,
live session/display checks and a reply bound to exact UAC and VFS lifetimes,
request generation and scope. Show verified user, app, distinguishable attachment,
untrusted label as text, effects and duration. Test spoofed presenter, wrong
peer, changed scope, duplicate/late reply, lock/switch, Escape, timeout and
presenter death. Deny by default. No locks across UI, automatic prompts or
replay of the initiating action; require fresh intentional use.

## 3. Limit scope to one publication

Approve only an explicitly classified non-system removable publication.
Join services/sunlight-sm/src/block.rs provider, device, connection and lease
generations to vfs_server/src/usb_volume.rs validated mode, VFS Service lifetime
and unique mount incarnation. SM admission is an independent ceiling; VFS
checks live health, scopes and read-only flags on use. Neither side upgrades
the other. No raw authority, saved preferences or restoration on reconnect.

Require authoritative provenance excluding boot, protected, private and unknown
media. Initially allow consideration only of an exact anchored parent and
leaf for creation or a pinned, generation-checked object for existing targets.
Revalidate under namespace serialization; invalidate on rename or replacement.
If FAT cannot prove identity against entry reuse, refuse that scope. No subtree
or path-prefix fallback. Test aliases, nested mounts, identical serials, reused
mount paths, lease downgrade and read-only profiles with unchanged media.

## 4. Authorize effects independently

Approve the 4C inventory as independent bits in order: create, mkdir, modify
(including append), truncate, rename, replace, unlink, rmdir. No blanket save
right. Atomic save needs exact temporary create/modify, both rename parents,
source and destination, plus replace for a victim; cleanup unlink only for
the verified temporary object. Preserve independent copy reads, confirmed
copy before source deletion and cross-device refusal. No metadata rights.

Keep directory.rs and sunlight-fs anchored traversal, synthetic FAT UID/GID,
mode and parent checks mandatory. No owner rewriting or root exception.
Only the eligible immutable-root exclusion could later change. Require a
per-profile FAT credential matrix before that change; deny ambiguous mappings.
Test root/non-root, unrelated cleanup, displaced victims and existing mode-only
write opens across libc, Rust and Helios. Restrict such opens only in the later
enforcement review. Existing reads and outbound copy retain ordinary checks.

## 5. Fence admission before reporting revocation

Approve one VFS admission order shared by use and invalidation. Require a
live authority guard spanning final check and acceptance: authority owners
close their epoch to new admissions before acknowledging invalidation and
wait for earlier admission sections to exit. A cached check followed by an
unprotected submit races logout. Missing guard, lost contact or epoch mismatch
denies even if a notification was lost. This inter-service ordering and
reconciliation after owner death are dependencies, not existing guarantees.

| Event | Fence |
|---|---|
| Logout, lock, switch, suspend, degradation or Account/sessiond loss | Retire interactive epoch and all dependent prompts and grants. |
| Exit, exec or credential loss | Retire instance; inherited, duplicated and re-keyed handles cannot carry permission. |
| Explicit withdrawal or expiry | Invalidate matching generation and cancel pending reply before acknowledging fenced. |
| Removal, downgrade or withdrawal | Fence attachment; retain old references for cleanup. Busy refusal alone is not withdrawal. |
| UAC/display, VFS, SM or provider restart | Invalidate dependent state; new lifetime cannot certify prior work merely by reusing an ID. |

Recovery always needs fresh consent. For anchored namespace changes fence
immediately before committing the change; for open before insertion, truncation
or write-capable publication; for runtime.rs writes, positional I/O and size
changes before first irreversible update or owner handoff. Recheck original
description rights and grant generation each time. Cancel unaccepted queued
work; account for accepted deferred work through completion. Deny allocation,
writable mappings and alternate routes lacking equivalent mediation.

Record accepted work by original owner, attachment and operation generation
independently of requester survival. Report **fenced** separately from
**drained**: require authoritative terminal outcome (including confirmed
failure) and release of operation resources. Preserve close, writeback,
live-holder busy checks, authenticated sync receipt, withdrawal and lease
release as separate lifecycle gates. Grants do not pin mounts. Unknown stays
fenced; no forced release, retry, repair or writable remount. Require observed
in-flight races on both sides of admission, dropped notifications, owner death,
late receipts, busy last-close and replacement; prove no duplicate effects
or leaked references. Hosted sequencing cannot qualify these races.

## 6. Version observation separately

Approve a new optional VFS message pair, not a change to vfs_rpc VERSION 1,
StorageCtl inventory or syscall layouts. Allocate unused request/reply numbers
in the shared registry with collision tests in milestone 2. Use the existing
authenticated transport and bounded transfer validation. Proposed v1 payload:
little-endian u64 words (version, nonzero request ID, target=1 or parent=2,
byte count), then exactly 1–4095 non-NUL path bytes. Reply words: version,
echoed ID, reason, VFS epoch, publication incarnation, mode (unknown=0,
read-only=1, writable=2), supported, requestable, effective. Bits 0–7 follow
section 4; last two masks are subsets of supported. Reasons 0–7: available,
unknown, absent, read-only, restricted, stale, busy, uncertain. Reject unknown
values, inconsistent lengths, contradictions and mismatched replies. Never
disclose an inaccessible target beyond normal lookup rights.

For later isolation trials propose one pending or granted record per instance,
64 total including drains, 60 seconds monotonic pending, five minutes granted,
no renewal. Reject overflow or exhausted IDs; never evict unresolved work.
Test boundaries, clock loss, saturation, restart and replay. Preserve EROFS
for existing immutable-root and read-only refusals; use EACCES for new policy
denials, ESTALE for invalidated bindings and EBUSY for capacity on new requests.
Preserve actual I/O, partial and close errors; uncertainty is not denial.

## Milestone 2 after approval

Implement only the optional observation codec, authenticated VFS lookup
using current policy and ordinary client wrapper plus Files status and
disabled-action UI. No new allows, consent endpoint, records, mutation probes
or enforcement changes. Requestable stays zero; report no effective delegated
bits. Where actual access cannot be established (including mode-only paths),
show unknown, never assert blanket denial. Missing proof or old peer means
unavailable. Refresh on focus, identity or attachment change, restart and
failure; discard stale responses. Require malformed/old-peer tests, ordinary
and gated build checks, no side effects, responsive cancellation, keyboard,
English/Persian RTL and both themes. Enforcement belongs to milestone 3;
issuance and native qualification remain separate reviews.

## Hosted evidence

Offline x86_64-unknown-linux-gnu logs: target/hw-usb-11c-4c-1-nW0UOu/.
IPC 183 passed including all four contract tests. Synthetic app, interactive
epoch and provider plus original binding, terminal and release checks extend
the one-slot model; they do not implement authentication or receipt validation.
FS 144, sessiond 27, UAC 18, SM 6, UI 292, libc file_ops 9 passed; Files
native-svg 34 passed, one ignored. VFS 105 passed; historical
boot_root_seed_precedes_registration_and_writable_service_publication failed
again. Both audit_vfs_cutover.py --check and --no-growth passed.
Retain 4C and 4A evidence including the libc optional preallocation correction,
incomplete full libc run and prior native attempts. No native replay or formatting.
Desktop mutations, reboot persistence, physical writable readiness and
production writable readiness remain **BLOCKED**.
