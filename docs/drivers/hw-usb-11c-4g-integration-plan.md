# HW-USB-11C-4G — Joint M3/M4 integration qualification plan

2026-12-16 · Proposal only · **M3 BLOCKED · M4 NO-GO**

## Decision needed

[4F decisions 1–9 and readiness steps](hw-usb-11c-4f-enforcement-architecture.md#implementation-readiness)
require evidence from an accepted mutation while M3 can only refuse.
Decision 10 requires M3 acceptance before M4 consent. Waiting for M4
issuance or M5 writable testing therefore cannot produce the first witness.

Combine **evidence collection**, keeping separate acceptance decisions.
Ask the project owner to approve a bounded pre-acceptance stage in which
M3 enforcement and *hypothetical* M4 inputs share a hosted test contract.
Allow a separate live proof only under the existing step 3 exception
described in [3C](hw-usb-11c-4f-3c-boundary-review.md). Neither milestone
needs to pass to design that contract. No production decision depends on
a test input. Decisions 10–12 remain deferred.

**The live prerequisite is currently unmet.** [3D](hw-usb-11c-4f-3d-qualification.md)
identifies no independent authority and the bound backend always denies.
Require the owner to identify and separately authorize a qualifying path
through the actual guards and acceptance point with unchanged runtime
policy. If none exists, end with a documented block and return sequencing
to the owner. Any change to that boundary requires a separate architecture
decision. Approval, model success and a test bypass cannot close the gates.

## Evidence carried forward

Use 3D's candidate (HEAD `4645bf4c8fcd4b4445be034b71e317370b944b89`
plus incoming changes), manifest scope of 1,869 checked inputs and profile
records. HEAD alone does not identify this tree. Retain the entire
[3B gate and attempt inventory](hw-usb-11c-4f-3b-qualification.md)
with the following qualifications.

| Evidence | Disposition and limit |
|---|---|
| [4F enforcement](hw-usb-11c-4f-qualification.md) | Bounded denial PASS. Mode-only opens preserve ordinary reads. Per-effect checks address the earlier gap. Restricted writable-capable hosted FAT returned EACCES with zero writes or flushes. Guest EROFS alone cannot distinguish device protection. |
| [3 native samples](hw-usb-11c-4f-3-qualification.md), [3A reconnect](hw-usb-11c-4f-3a-qualification.md), 3B and 3D | Native breadth and lifecycle PARTIAL. Ordinary build lacks this publication. Read guests sampled root, changed and fresh non-root credentials, lock, switch, service loss, removal and replacement. Gated builds supply source/build evidence only. Combined-outage commands lack completions. No continuous foreground or unlock proof. |
| 3D nine-route review | Bounded exclusions reviewed, including namespace, descriptors, composite operations, mappings, deferred and legacy entries. Mode-only opens preserved. Provisioned raw peers, principal continuity and full native coverage remain limited. Earlier dispatch errors prove only that exit. |
| 3B sea12/13 | Read settlement PASS for 82 terminal reads, 80 releases and two diagnostic reaps. Duplicate held unmount busy through original close, then exit allowed release and remount. No original mutation or guarantee of client delivery. |
| 3A/3B media | PASS for audited images including all eight 3B copies. Keep interrupted, failed and retired attempts excluded from settlement, including sea11 missing request 4 release and earlier seaw. |
| Supporting checks | 3B 27/27 focused checks and three further 3D VFS checks passed. Ordinary build restored. Both VFS ownership audits passed with zero growth. Hosted tmpfs and ordinary FAT medians changed −2.07% and −1.69% with overlapping ranges. Measured only. |
| Clients | MIXED, blocking. Retain Files discovery/restart, locale, RTL, theme and action checks, outbound copy, denied reverse copy, local Edit saves and sampled libc behavior at tested scope. No live USB save claim. |

Keep [5H observation closure](hw-usb-11c-4e-5h-architecture-closure.md)
closed. Preserve syscall ABI, RPC v1, inventory, StorageCtl 11, copied
34/35 and zero supported, requestable and effective masks. No new kernel
policy, runtime allow switch, permission issuance, consent implementation,
writable admission or formatting. No desktop mutation, persistence,
physical media or production qualification.

## Minimum remaining work and exit criteria

Use one evidence ledger for all three gates below. Before execution freeze
the candidate and baseline manifests, binaries, features, fixture provenance,
fault schedules and expected results. Map each missing claim to one case
or a cited existing result. Record every attempt, including failures and
missing checkpoints. Reuse unchanged evidence. A changed input requires
impact review and only the affected checks. No observation, firmware,
performance or broad boot matrix replay.

### 1. Application compatibility — OPEN

Preserve sea3 cat **read** failure after terminal request 202 and ovmf3
cat **open** failure after 195 following refused reverse copy. Later
successful segments ended short of the full repetitions. 3A traced the
persistent unhealthy state. 3D reproduced the read-error latch in both
baseline and current hosted adapters. The initial guest IPC failure remains
unknown. Neither the last provider success nor Vortex's timeout counter
identifies it. **No new enforcement regression has been demonstrated.**

Keep unrelated findings separate. The boot-root VFS failure predates
enforcement, the boot gate saw 31/32 markers (stat 72 versus 56), and
earlier build/probe failures, incomplete libc, ignored Files test and
corrected Persian case retain their own dispositions. None supplies a
clean client baseline or evidence of a policy bypass.

* First use retained traces. For each distinct unresolved failure lacking
  evidence, budget one matched pre-enforcement/current guest pair on the
  affected firmware with identical isolated image copies, workload through
  the failing tail and client-side tracing available on both sides. If the
  control or tracing is unavailable, record the gap and stop that branch.
* Correlate open/read, availability, READ, STATUS, each CHUNK offset and
  RELEASE or cancellation with client result, lease, connection, grant,
  request and terminal record. Compare bytes, offsets, errno precedence,
  namespace, close and resource release. Preserve the latch. A candidate-only
  difference needs causal isolation to the enforcement change before calling
  it an enforcement regression. A shared fault remains a compatibility issue.
* Require an evidenced explanation or verified resolution of both failures
  and unchanged expected client behavior against baseline. A clean replay,
  shared latch or unexplained transport loss leaves the gate open. Stop on
  divergence for diagnosis. Do not retry until green.

### 2. One hosted integration suite — prerequisite for live work

Use isolated in-memory fixtures, synthetic owner generations, a deterministic
clock and scripted provider receipts. Model M4 inputs as inert data with
no runtime endpoint, transferable token, real prompt or access to media.
Map each model transition to its actual owner and checkpoint. Mark missing
live mechanisms explicitly. Keep ordinary modes, parent access, RDWR,
append, libc r+, earlier errors, shared offsets and local saves intact.

| Case family | Required model result |
|---|---|
| Eligibility and proposed consent | Only an exact foreground instance, image, credentials, Account session, running unlocked desktop, display/TTY routing, publication, parent, absent leaf and effect can match. Reject spoof, borrower, replay, scope change, focus interruption, Escape, presenter loss, alias, mount change and generation reuse. |
| Proposed lifecycle and capacity | Correlate decision, cancel, revoke, status, fenced and drained across duplicate, reordered, lost and late messages and restart. Reject unknown peers. Exercise 4F's proposed one per instance, 64 including drains, 60 s pending and five minutes granted at either side and exactly at expiry. No renewal, eviction or acceptance on clock/ID failure. These are model assumptions pending owner decisions. |
| Ordering and settlement | Drive both orders and the receipt failures below. Assert zero submissions on refusal, single consumption on acceptance, bounded retained accounting on uncertainty and no false fence or drain. |

Run each distinct transition once with deterministic checkpoints. Stop on
a counterexample or unmapped critical guard. A pass establishes model
consistency only. It cannot certify protected input, live ordering or drain.

### 3. One shared live campaign — two separately blocking gates

Enter only after the above checks pass, applicable negative routes have
refusal or traced unreachability, and the separate authority and actual
instrumented path are documented. Require fresh disposable QEMU FAT copies
of a verified pristine fixture, already admitted non-system publication,
trusted provisioning joined to live SM/VFS attachment and lease, healthy
media and ordinary eligible credentials. Reject lookalikes, nested foreign
mounts and stale or downgraded bindings. No new admission, denial override,
mock allow or raw-device substitute.

Limit each positive trial to one independently authorized nonrecursive
mkdir by one foreground instance and session on one verified parent and
absent leaf. No retry or cleanup unlink. Reuse its trace for both gates.

**Acceptance ordering — OPEN.** Reserve bounded accounting first. Trace
loss-detecting guards in process, Account, sessiond, display/TTY and
attachment order before VFS namespace locking. Revalidate parent generation,
anchor and absence under serialization through atomic consumption at first
irreversible commitment or handoff. No remote waits under namespace locks.

Force one closure-first and one acceptance-first schedule per distinct
invalidation path covering revoke, lock, logout, switch, disconnect,
downgrade and owner death. Include missed notifications and identical
replacement. Overlay expiry, focus loss and restart where they share the
same checkpoint, otherwise retain a separate case. Document equivalence
before merging schedules. Timing samples cannot establish order.

* Closure first requires zero acceptance, allocation and submissions.
* Acceptance first requires exactly one accounted operation. Close entry,
  cancel unaccepted work and wait for earlier admission sections to exit
  before acknowledging fenced. Require zero post-fence acceptance, duplicate
  effects or stale reuse in both orders.

**Original mutation settlement — OPEN.** Distribute requester exit, last
close, provider loss and delayed or lost replies across those accepted
trials. Include a live holder keeping unmount busy until final close or
exit. Join original VFS operation generation and owner lifetimes to
attachment, lease, grant and every provider request. Require exactly one
authoritative success or confirmed failure for the original operation,
release or verified reap of all resources and reconciled final inventory
before drained. Fence alone, timeout, cancellation, DMA release, replacement
health and unchanged bytes cannot settle an unknown.

After clean shutdown independently compare whole-image and file hashes,
recursive namespace, command traces and offline `fsck.fat -vn` against
pristine evidence. Denied copies must be identical. Account for every
positive delta against the original outcome and permitted directory effect.
Stop immediately on scope drift, nonzero observation mask, uncovered effect,
unexpected change, regression, missing proof or ambiguous outcome. Keep
unknown work fenced and accounted, withhold drain, preserve evidence and
retire the uncertain fixture. Never certify it via replacement or retry.

## Independent review and final decision

**Additional independent review is required before final acceptance.**
3D completes 3C's bounded negative assessment with exceptions. Its author
performed a fresh technical review and claimed no second attestation.
Reuse those nine dispositions. Obtain one independent closing record for
residual exceptions, changed routes and new positive and compatibility
evidence. Record reviewer, date, exact candidate, profiles, per-route
findings, trace references and unresolved exceptions. Independent media
checks alone cannot provide this verdict.

Close the stage with a pass, failure or explicit evidence gap per claim.
Require all three open gates, applicable route and lifecycle coverage,
preserved ownership and compatibility checks and independent clearance
before considering M3 acceptance. Any remaining blocker keeps M3 blocked
and M4 no-go. Even a future M3 pass only permits a separate owner decision
on M4 decisions 10–12 and isolated consent qualification. M4 still needs
its own protected interaction, protocol and limits evidence. M5 requires
separate approval. This plan grants none of those approvals.
