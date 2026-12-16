# HW-USB-11C-4F-3C — Milestone 3 boundary review

2026-12-16 · Documentation review only · **M3 BLOCKED · M4 NO-GO**

Of the three open gates, only independent review of enforcement coverage
can be completed entirely within M3. A reviewer can identify gaps and
sign off demonstrated exclusions even while positive guarantees remain
open. Completing the negative work below does **not** qualify M3.

The [4F architecture, decisions 1–9 and steps 1–4](hw-usb-11c-4f-enforcement-architecture.md#implementation-readiness)
governs this assessment. Carry forward the entire
[3B gate table](hw-usb-11c-4f-3b-qualification.md#consolidated-final-m3-gates)
at its recorded scope. No new execution, independent attestation or
change to [5H observation closure](hw-usb-11c-4e-5h-architecture-closure.md).

## 1. Acceptance-first ordering — OPEN, blocking

**Evidence.** [4F](hw-usb-11c-4f-qualification.md) records the mode-only
open gap and the bound FAT backstop. The restricted writable-capable host
fixture isolates policy denial. [3](hw-usb-11c-4f-3-qualification.md),
[3A](hw-usb-11c-4f-3a-qualification.md) and
[3B](hw-usb-11c-4f-3b-qualification.md#route-review-and-lifecycle-limits)
sample lock, switch, withdrawal, removal, replacement and service loss.
Denied effects had zero submissions. An RDWR open accepts no mutation.
Continuous refusal on either side of an event cannot establish which
side won a race against a possible acceptance.

**M3 boundary.** Check exclusion through invalidation, including stale
generations and missed events wherever observable. Record any missing
guard or checkpoint as a gap. Even closure-first zero submissions alone
cannot establish live serialization. Full qualification is impossible
under unconditional denial.

**Minimum additional proof outside scope.** Under separate authorization
use the step 3 disposable fixture and one independently authorized mkdir
per positive trial at the actual VFS boundary. Bind one foreground instance
and session to one verified parent and absent leaf on an already admitted
non-system publication. Keep ordinary access, provenance and health checks.
Trace loss-detecting guards from final validation through atomic acceptance
at commitment or handoff. Force both orders around revoke, lock, logout,
switch, disconnect, downgrade and owner death, including lost notifications
and identical replacement. Closure first must yield zero submissions.
Acceptance first must yield one accounted operation with no duplicate or
stale reuse. Acknowledge fenced only after closing admission, cancelling
unaccepted work and exiting earlier admission sections. Require zero
post-fence acceptance. Timing, a mock allow or an unrelated raw write
cannot supply this witness.

## 2. Original mutation settlement — OPEN, blocking

**Evidence.** [3B resource settlement](hw-usb-11c-4f-3b-qualification.md#resource-settlement-and-media)
joins 82 reads in sea12/13 to terminal results, 80 releases and two
dead-client reaps. A duplicate kept unmount busy through original close,
then holder exit allowed release and remount. Hosted
[descriptor](hw-usb-11b-2b-3b-2b-qualification.md) and
[provider](hw-usb-11c-4e-1-qualification.md) checks cover separate parts
of loss and late completion. No refused mutation entered transport.
There is no original accepted mutation to reconcile in M3.

**Minimum additional proof outside scope.** Reuse the positive ordering
trial. Reserve bounded accounting before acceptance and join the VFS
operation generation, original owner lifetimes, attachment, lease, grant
and all provider request IDs to authoritative terminal success or confirmed
failure and release of every associated resource. Follow requester exit,
last close, provider loss, delayed or lost replies and replacement through
final inventory and independent media audit. Establish exactly one outcome
for the original operation and no leaks or retry. Withhold drained until
both outcome and release are proved. Fencing alone, timeout, cancellation,
DMA release, replacement health or unchanged bytes cannot resolve an
unknown. Keep unresolved work fenced and accounted, stop and retire the
uncertain fixture. M3 can audit the correlation scheme and existing read
records only for their demonstrated scope.

## 3. Independent coverage review — OPEN, blocking

**Evidence.** The 4F route table, 3B source traces, hosted checks, guest
records, independent image comparisons and zero-growth ownership checks
are review inputs. None records an independent route verdict. This
synthesis supplies no such sign-off.

**Feasibility and minimum work.** An independent reviewer can complete
the negative coverage assessment now without M4 consent or M5 writable
testing. Use items 1–4 below. Record reviewer, date, exact candidate and
build profiles, evidence references, per-route disposition and unresolved
exceptions. A completed review can return a blocking finding. Require
independent re-review of changed paths and any later positive evidence
before relying on it for full closure.

## Finite remaining work within enforcement-only M3

1. Map every 4F route row from authenticated submitter through ordinary
   and gated dispatch to the last reversible point. Cite an observed refusal
   or trace unreachability for each profile. Close gaps for alternate and
   legacy IPC, raw peers, deferred workers, shared mappings, fork/exec,
   transfer, shared VM and extensions. Distinguish device write protection
   from policy. Preserve mode-only reads, offsets, namespace and zero masks.
2. Reconcile negative lifecycle coverage against the invalidation list.
   Resolve missing combined-outage completions, foreground and unlock
   evidence with targeted negative checks or documented exclusion. Track
   missing live guards separately. Pending consent is unreachable here.
3. Investigate the first failed client IPC step in sea3 and ovmf3 and
   establish compatibility against the unchanged baseline. Keep compatibility
   MIXED and blocking while unexplained. Preserve the latch and both failures.
   For any new evidence retain all attempts, check settlement and compare
   denied images offline by hash, namespace and fsck after clean shutdown.
   Retain build, client, performance and ownership checks at their tested scope.
4. Obtain the independent record above. Resolve uncovered effects or leave
   them blocking. Publish the residual gaps alongside the verdict, including
   the two live proofs even if every exclusion is demonstrated.

## Dependency and readiness decision

The cycle arises **if M4 issuance is treated as the only source of the
witness**. M3 acceptance requires an accepted effect and its settlement.
M3 cannot issue permission. Decision 10 requires M3 acceptance before M4
consent, and decisions 11–12 cover later lifecycle messages and limits.
Waiting for M5 native writable qualification would inherit the same
dependency. Independent review has no such cycle.

Step 3 contemplates separate authority. No qualifying independent path is
established in the reviewed record. The project owner would need to
authorize a separate, narrowly bounded proof using the same guards,
acceptance point and receipts before progression. If that cannot be done
without later issuance, retain the block pending an explicit sequencing
decision. Neither deferral nor approval alone satisfies the evidence gates.

**M4 remains NO-GO.** Preserve all prior findings and restrictions,
including [3A's unresolved trigger](hw-usb-11c-4f-3a-qualification.md#failure-root-cause),
the 3B inventory of earlier build, boot, VFS, libc and application findings,
retired and interrupted runs and firmware limits. Later successes do not
erase them. No prompt, issuance, writable admission, formatting, desktop
mutation, persistence, physical or production writable readiness follows.
M4 and M5 each require separate approval. No matrix replay, runtime change,
commit or push was performed.
