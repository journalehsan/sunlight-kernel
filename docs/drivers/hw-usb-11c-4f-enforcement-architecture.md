# HW-USB-11C-4F — Milestone 3 enforcement architecture

2026-12-16 · Project-owner decisions recorded · **M3 qualification blocked**

## ENFORCEMENT-ARCHITECTURE

Keep [5H observation closure](hw-usb-11c-4e-5h-architecture-closure.md)
closed. This review found no failure of its exit criteria. The
[4C-1 decisions](hw-usb-11c-4c-1-architecture-decisions.md) approved in
[4D](hw-usb-11c-4d-qualification.md) fix the owners and isolation model.
The protocol below is proposed. Under the [4B plan](hw-usb-11c-4b-access-architecture.md),
Milestone 3 (M3) proves refusal or unreachability **without issuing anything**.
There is no prompt, decision to consume, or new allow in M3.

For a later trial, limit VFS to one deliberate mkdir of one absent leaf
under one verified parent on one already admitted non-system
removable publication of explicitly provisioned disposable QEMU FAT media,
for one authenticated foreground application
instance in one interactive session. Propose consuming the decision once
at acceptance. No recursion, subtree, follow-up file creation, rollback
deletion, inheritance, persistence or automatic retry. Only the immutable-root
policy exclusion for that exact mkdir could ever be reconsidered. All other
checks stand. If the ordinary parent mode prevents creation, stop there.

On the coordinated path, native and Helios [syscall routing](../../kernel/src/arch/x86_64/syscall.rs)
reaches authenticated copied file dispatch in [VFS main](../../services/vfs_server/src/main.rs).
[Runtime](../../services/vfs_server/src/runtime.rs) validates the request
context and selects directory anchors. [Policy](../../services/vfs_server/src/policy.rs)
routes `mutate_namespace` to [DirectoryPair](../../services/vfs_server/src/directory.rs).
[Anchored mkdir](../../sunlight-fs/src/vfs/anchored.rs) calls `mutation_leaf`,
the authorization callback and then `mkdir`. Place the final decision here
under namespace serialization, before even the first FAT allocation. A
callback accepting a resolved string alone cannot prove parent continuity.
Keep VFS as the sole filesystem enforcement owner. Add no permission daemon,
kernel filesystem policy, fallback route or Files privilege.

### Required checks at the last reversible point

Apply the [4C inventory](hw-usb-11c-4c-qualification.md) to actual native
libc, Rust and Helios submitters, root and non-root. Each proposed delegated
effect requires all four proofs together.

* **Principal** binds the authenticated originating task, image, PID,
  incarnation, VM generation and current UID/GID to live Account membership.
* **Session** binds that membership to the same active, unlocked Running
  Desktop and interactive generation, including verified foreground initiation
  and confirmation for consent.
* **Attachment** joins live SM and VFS generations, health, mode and scopes
  to the resolved publication and exact target, including ordinary root,
  traversal, protected-boundary, parent and object checks.
* **Decision** matches the VFS-held, unexpired, unrevoked generation for
  exactly those bindings and effect. Always absent in M3.

Every row uses the closure order below. Invalidation before acceptance
cancels the indicated step. After acceptance track the original operation
through settlement. For effects excluded from the trial, unconditional
refusal within the experiment or proof of unreachability suffices. No
positive mechanism for those effects is needed.

| Route and actual caller | Additional proof and last reversible point | Invalidation and negative witness |
|---|---|---|
| mkdir or mkdirat by requesting task | Recheck pinned parent generation, relative anchor and missing leaf including FAT aliases before allocation or namespace change | Retire on parent change, collision or republication. Swap parent, reuse entry, introduce case alias or nested mount. No directory or allocation. |
| Open by opener, including create, exclusive create and truncate | Separate missing-leaf create from existing-object truncate. Check before insertion, size change or publishing any delegated rights | Invalidate changed target before each effect. Test existing and absent names with mixed flags. No new name, lost bytes or upgraded handle. |
| Existing mode-only open by opener, including append | Preserve ordinary access checks before description publication. Record no delegated rights. Require separate mediation of every later effect | Stale scope cannot upgrade a handle. Read via allowed RDWR, then test refused writes at zero and EOF and append. |
| Sequential, positional, vectored or append write and descriptor resize by current user of the description | At [open state](../../services/vfs_server/src/open.rs) or equivalent, check original access, pinned object and original decision generation before first dirty byte, size update or handoff, including EOF selection | Revoke before use via dup, transfer, shared table, fork, exec or re-key. No changed data, offset from a denied write, or size. Test path truncate separately. |
| Unlink and rmdir by namespace caller | Distinct effects on pinned victim and parent before entry removal or storage release | Replace victim or revoke while queued. Neither file nor directory disappears. |
| Rename and replace by mover | Both anchored parents, source and separate displaced-victim permission before first namespace change | Change either anchor or victim. Preserve both ends and cross-device refusal. |
| Copy, move and editor save by each participating process | Check source read independently and each destination create, modify, truncate, rename and replace at its own boundary. Only verified temporary cleanup could qualify separately | Interrupt copy or fail close. No source deletion before confirmed copy, unrelated unlink, implicit replace or authority for a launched editor. |
| Allocation, metadata, links, writable shared maps, deferred I/O by requester or worker | Refuse before allocation, metadata update, writable exposure, dirtying or irreversible queue transfer. Workers may only finish accepted work | Attempt protection upgrade, delayed submit after revoke and unsupported operations. No dirty pages or independent writeback authority. |
| Legacy messages, alternate syscall paths, direct IPC or device requests by actual peer | Prove separation from the publication or equivalent checks before dispatch, handle export or provider submit | Test unauthenticated legacy `VfsMsg`, alternate anchors and administrative paths. No client-supplied identity, raw grant or fallback mutation. |

## EXISTING-COMPONENT-REUSE

| Owner | Reusable evidence and trust limit |
|---|---|
| Account | [Broker membership](../../kernel/src/capability/lifecycle.rs) can check exact SessionRef ID and generation, active unexpired row, live issuer and sessiond participants and matching current credentials. Historical assignment, UID zero and a shared login confer no decision. |
| sessiond | Reuse [session transitions](../../services/sunlight-sessiond/src/main.rs). ACTIVATE also covers startup and degradation. Only committed Running Desktop with matching active routing and unlock qualifies. |
| Application identity | [Embedded loader binding](hw-usb-11c-4e-4-qualification.md) covers Files and Calculator only. Reuse scheduler liveness and authenticated Caller coordinates. Manifest, argv, copied ELF, window title, PID alone and descriptor owner cannot identify the submitter. In-process extensions share the host. Independent extensions require distinct processes. |
| Display and TTY | [Creator capture](hw-usb-11c-4e-5d-qualification.md) and [interactive join](hw-usb-11c-4e-5e-qualification.md) supply predicates for window ownership, activation, focus and lock. Opt-in samples cannot prove uninterrupted control. |
| UAC | Reuse [broker](../../services/sunlight-uac/src/bin/uac_service.rs), presenter patterns and one-use correlation. Password elevation, cached responses and read/execute grants are inapplicable. UAC reports choice only. |
| VFS | Reuse authenticated registration, receipts, retained roots, namespace generations, description rights, retirement and [publication binding](../../services/vfs_server/src/usb_volume.rs). VFS alone would retain a scoped decision. |
| Storage Manager (SM) | [Block authority](../../services/sunlight-sm/src/block.rs) bounds provider, device, connection, lease and scopes. VFS validates FAT and publishes it. The [original USB owner](../architecture/ownership-boundaries.md) retains transport, DMA and terminal outcome. Neither layer upgrades the other. |
| Files | Reuse [discovery and status](../../sunlight-files/src/removable.rs) as an ordinary client. UI state and storagectl exit cannot certify attachment, consent or safe removal. |

[5F epochs](hw-usb-11c-4e-5f-qualification.md) retire locally.
[5G](hw-usb-11c-4e-5g-qualification.md) accepts publication ages 0–24
scheduler ticks at lookup only. Renewal can break continuity without a
user transition. Neither a recent match nor silence establishes eligibility
at use. No grace period, polling increase, global observation stream or
new observation matrix is required. Partial restart and outage evidence
remains partial.

## OUTSTANDING-DEPENDENCIES

1. **Bind the real request.** Carry authenticated originating task and
   current credentials through dispatch independently of table ownership.
   Resolve shared-VM borrowers explicitly or refuse delegation. Join live
   process, Account, sessiond and display evidence at request, decision and
   acceptance. Reject missing, expired, mismatched or unreachable owners,
   including same-UID peers, reused PIDs and another login. Never promote
   debug selectors, sampled epochs or serial records to credentials.
2. **Prove the attachment.** Require authoritative non-system provenance,
   source, provider lifetime, device, connection and lease generations,
   checked scopes and health, VFS service lifetime, mount incarnation and
   writable flags. Exclude unknown, boot, private, protected, quarantined,
   read-only and foreign nested targets. Re-resolve under serialization.
   A canonical spelling, serial or FAT slot cannot exclude reuse. Refuse
   if parent continuity or absence cannot be proved. General stable file
   identity can wait while all existing-object effects remain excluded.
3. **Order admission and invalidation.** Require a loss-detecting live
   guard from each authority covering the final check through acceptance.
   Reserve bounded operation accounting first. Acquire guards in a fixed
   order before namespace locking, validate generations and scope under
   serialization, then record acceptance atomically with committing to
   the effect or handing it to its owner. Release guards on acceptance or
   cancellation. Never wait for remote UI or revocation while holding
   filesystem locks. A snapshot followed by an unguarded submit fails.
   Prove owner loss prevents new acceptance even with dropped events.
4. **Reconcile accepted work.** Correlate original owner lifetime,
   attachment, operation generation and resources across requester exit
   and owner loss. Join [descriptor settlement](hw-usb-11b-2b-3b-2b-qualification.md)
   to [provider outcome evidence](hw-usb-11c-4e-1-qualification.md).
   Neither establishes end-to-end reconciliation alone.

Close affected generations on expiry, explicit revoke, exit, exec, credential
change, lock, switch, suspension, degradation, logout, removal, downgrade,
withdrawal or dependent owner loss/restart. Reject new entrants first,
cancel pending replies and unaccepted work, then wait for earlier admission
sections to exit before acknowledging **fenced**. Without proof of closure,
block use and withhold acknowledgement. A winning acceptance survives
revocation for accounting only. **Drained** requires authoritative success
or confirmed failure plus operation resource release. A timeout, cancellation,
DMA release, replacement owner or clean hash cannot settle an unknown result.
Keep uncertainty fenced. No forced release, retry, repair or writable remount.

Decisions never pin mounts. Busy refusal leaves publication intact. Preserve
close, required writeback and exactly-once retirement through last holder.
Removed handles permit cleanup only. Separately verify applicable authenticated
sync receipt, withdrawal, absent mount, lease release, zero descriptions and
references, vacant parent and no unresolved work. Drain proves neither
durability nor hardware eject. Recovery, remount, reconnect and reboot
restore no consent.

### Later consent dependency only

Missing consent always prevents delegated admission. M3 needs no positive
endpoint. Before M4 issuance, require deliberate foreground initiation,
protected UAC presentation and input, verified user, application, distinct
volume with untrusted label rendered as text, exact parent and leaf, effect,
duration and revoke control. Detect intervening focus loss even after regain.
Only authenticated handoff to protected UAC is exempt. Verify foreground
confirmation. Bind one reply to UAC, presenter and VFS lifetimes, request
generation and full scope. Reject changed, forged, duplicate or late replies.
Default deny on Escape, cancellation, timeout, lost contact or changed
context. Never prompt on insertion, scan or syscall. Require fresh intentional
use after approval. Never replay the initiating operation.

## COMPATIBILITY-REQUIREMENTS

* Preserve [hosted measurements](hw-usb-11c-4e-2-qualification.md) and
  [mode-only semantics](hw-usb-11c-4e-3-qualification.md). On both FAT
  fixtures (0:0, 0755), root obtained existing O_WRONLY and O_RDWR handles
  and could read via O_RDWR. UID/GID 1001 failed mode checks. Read-only
  writes returned EROFS. Writable writes were untested. Preserve append,
  libc `r+`, error ordering and ordinary local saves. Never downgrade or
  categorically refuse mode-only opens. If later effects cannot be mediated,
  block the experiment. Keep immutable-root and read-only EROFS (30) and
  earlier parent or file permission errors. No synthetic owner rewriting.
* Keep syscall ABI, RPC v1, inventory, StorageCtl 11 and copied 34/35
  [observation codec](../../ipc/src/vfs_rpc/access.rs) unchanged. All three
  delegation masks (supported, requestable, effective) stay zero. Reject
  nonzero masks, malformed, old-peer, inaccessible or stale evidence as
  unavailable. Discard stale selections and refresh on focus, topology,
  identity, restart or failure. Missing evidence denies delegated use
  without implying logout, blanket denial or a known operation outcome.
* Preserve permitted reads, outbound copy and reopen, disabled cut, paste
  and creation including shortcuts, notification clearing, English/Persian
  shaped text, RTL paths and both themes. Preserve [libc copy handling](hw-usb-11c-4a-qualification.md)
  for optional preallocation EBADF after exclusive creation, real partial
  I/O, cleanup and close failures. Report uncertain effects separately,
  preserve edits and offer Save As elsewhere.
* Ordinary builds gain nothing. Trace the default `vfs_c2k2b2_candidate`
  and the `vfs-c1e2-test` and `vfs-c2e-candidate` namespace dispatch gates
  separately, including directory tokens. Keep `SUNLIGHT_USB_VFS_WRITABLE_FAT=1`,
  PREFLIGHT and `usb_write_test` as existing ceilings. No read upgrade, additional
  WRITE/FLUSH scope, StorageAdmin, mount privilege, raw access or formatting.

## OWNER-DECISIONS

The project owner approved rows 1–9 on 2026-12-16 and separately
authorized bounded M3 implementation and qualification only. The table
below retains the original alternatives and evidence requirements.

| Row | Choice | Owner decision |
|---|---|---|
| 1 | C | Preserve mode-only opens. Check each effect at use. |
| 2 | A | Preserve actual FAT credentials and ordinary mode checks. |
| 3 | B | Preserve error precedence. Use EACCES for new policy denial, ESTALE for invalid bindings and EBUSY for new capacity limits. |
| 4 | A | Authenticate the submitter independently of descriptor ownership. |
| 5 | A | Require live interactive owner evidence with bounded coordination complexity. |
| 6 | A | Require explicit disposable QEMU provisioning and exact live publication provenance. |
| 7 | A | Limit any later candidate to one pinned parent and absent leaf for one nonrecursive mkdir. |
| 8 | A | Order guards and fencing with bounded coordination complexity. |
| 9 | A | Reuse bounded original-owner operation receipts and require terminal outcome and resource release. |
| 10–12 | Deferred | Consent, messages and limits remain undecided until M4. |

M3 is enforcement-only. Implement demonstrated prerequisites within the
existing owners. Do not start M4, issue permissions, prompt, successfully
mutate USB media, format media or admit physical or production writable
storage. See the [bounded qualification record](hw-usb-11c-4f-qualification.md).

The [4D ownership split](hw-usb-11c-4d-qualification.md) stands. Ring 0
authenticates caller and lifetime facts. Ring 3 VFS owns namespace policy
and enforcement, SM bounds block access and the original Ring 3 USB driver
owns transport, DMA and provider outcomes. Files remains an ordinary client.
[5H](hw-usb-11c-4e-5h-architecture-closure.md) stays closed.

| # / decision | Alternatives | Recommendation and rationale | Security and compatibility | Performance and maintenance | Dependencies and qualification |
|---|---|---|---|---|---|
| 1 · M3 open semantics | Refuse or downgrade write-capable opens, or check each effect | Keep mode-only opens. Check create and truncate independently at open and every subsequent mutation at use so read-capable handles still work. | No delegated rights travel with a descriptor. Preserve RDWR reads, append and libc `r+`. | Per-use checks cost more than one open check. Share policy across descriptor paths. | Reproduce [4E-2](hw-usb-11c-4e-2-qualification.md) and [4E-3](hw-usb-11c-4e-3-qualification.md). Test shared handles, EOF, offsets, resize and local saves. Block on any uncovered effect. |
| 2 · M3 FAT credentials | Freeze measured mappings by profile or redesign ownership | Preserve actual synthetic UID/GID and modes. Require ordinary parent permissions even for a future approved mkdir. | No root bypass or caller remapping. An ineligible user stays ineligible. | Reuse mode checks. Maintain a fixture matrix per profile. | Measure parent and object separately for root and 1001 on read-only and gated profiles. Hosted file 0:0/0755 alone proves neither parent access nor writable admission. |
| 3 · M3 error precedence | Collapse failures or preserve existing errors and distinguish new cases | Keep current check order, including earlier mode failures and existing EROFS. Reserve EACCES for new policy denial, ESTALE for invalid bindings and EBUSY for new request capacity. | Preserve lookup privacy, partial I/O and close errors. Unknown outcomes remain distinct. No new M3 request API. | Constant error translation. Maintain native and Helios parity tests. | Compare direct errors before and after across libc, Rust and Helios, including mixed flags, inaccessible parents and read-only media. Test new cases only where applicable. |
| 4 · M3 principal | Authenticate each submitter or restrict eligibility to provably exclusive callers | Carry authenticated origin independently of table owner. Join live process, image, credentials and Account SessionRef to prevent identity reuse. Refuse ambiguous borrowers. | Shared descriptors retain ordinary rights. Same UID, fork and exec confer no consent. | Live lookups add latency. Reuse loader and broker identities without a second registry. | Require trusted launch binding and current membership. Test PID reuse, shared VM, transfer, credential changes and issuer loss. |
| 5 · M3 interactive eligibility | Guard live owner generations or coordinate transitions through a session broker | Join sessiond Running Desktop, active unlocked routing and display/TTY ownership directly to avoid a second session authority. | ACTIVATE, sampled focus and 5G freshness cannot authorize use. Missing proof blocks delegation only. | Extra owner coordination. Maintain transition checks with existing owners. | Require continuous interactive generation and verified foreground origin. Test focus loss/regain, lock, switch, startup, degradation and restart with missed events. |
| 6 · M3 publication | Explicit fixture provisioning or broader removable-device classification | Require a fresh, explicitly provisioned disposable QEMU FAT image bound to one already admitted non-system removable publication. Join trusted fixture provenance to live SM and VFS generations to exclude lookalikes. | No label, path or serial as authority. Preserve lease, health, mode and scope ceilings. No physical media or writable upgrade. | Per-use generation checks and per-run fixture records. No general device classifier needed. | Require authoritative provisioning evidence and attachment checks above. Reject unknown origin, identical replacements, reconnect, downgrade, quarantine and nested foreign mounts. |
| 7 · M3 effect and target | Pin one parent and absent leaf or require general stable FAT identities first | Limit any later experiment to one deliberate nonrecursive mkdir. Revalidate anchor, parent generation and absence under serialization. Consume once at acceptance to prevent reuse. | M3 always lacks a decision. Only a later exact immutable-root exception could be considered. No cleanup unlink, retry or other effects. | Extra lookup under lock. Avoid a persistent FAT identity index. | Prove continuity through rename, slot reuse, alias collision and mount change. Require zero allocation on refusal. Stop if continuity is unprovable. |
| 8 · M3 acceptance and fencing | Ordered owner guards or a distributed reservation protocol | Reserve accounting, then guard process, Account, sessiond, display/TTY and attachment owners in fixed order before VFS namespace locking. Use the route table's first irreversible boundary to order use against closure. | Loss blocks acceptance. Close entry, cancel pending work and wait for prior sections before fenced acknowledgement. Preserve ordinary I/O. | Guard acquisition adds latency. Bound sections and audit lock ordering. No remote waits under namespace locks. | Prove loss detection, atomic handoff, both race orders and dropped-event handling under steps 2–3 below. Require refusal or traced unreachability on every alternate path. |
| 9 · M3 settlement | Retain correlated owner receipts or add a recoverable operation journal | Start with bounded records keyed to original owner, attachment and operation generations. Require terminal result and resource release before drain to avoid false completion. | Unknown stays fenced across death. Preserve busy, close and writeback. No replacement certification or retry. | Unresolved slots consume capacity. Avoid journal I/O but retain evidence independently of requester lifetime. | Join descriptor and provider evidence. Prove owner loss, late result, last close, release and independent media audit under steps 3–4. Missing reconciliation blocks acceptance. |
| 10 · M4 consent | Protected UAC handoff or defer issuance | Require explicit foreground initiation and confirmation through protected UAC so VFS can bind a single verified choice to row 7. | No elevation, cached answer, automatic prompt or replay. Require fresh intentional use. | One human interaction per trial. Reuse presenter infrastructure with separate consent tests. | Require M3 acceptance and the protected display/input proofs above. Test spoofing, changed scope, focus interruption, Escape and presenter death. |
| 11 · M4 messages | Separate lifecycle messages or a single versioned state exchange | Use distinct authenticated decision, cancel, revoke and status messages with correlated fenced and drained replies so clients can distinguish closure from completion. | Bind lifetimes, generation and full scope. Reject stale or duplicate replies. Leave observation 34/35 and RPC v1 intact. | Extra message types and round trips. Maintain one VFS state machine. | Require rows 8–10, registry and peer-version checks, loss, reordering, restart and late-reply tests. |
| 12 · M4 limits | Single global slot or bounded per-instance concurrency | Adopt 4C-1 limits to isolate callers while bounding state. One pending or granted per instance, 64 total including drains, monotonic 60 seconds pending and five minutes granted, no renewal. | Fail closed on clock or ID exhaustion. Never evict unresolved work. Apply row 3 errors. | Fixed memory ceiling. Drains reduce availability and require expiry accounting. | Require reliable monotonic time and unique generations. Test exact deadlines, saturation, overflow, replay and restart. |

### Optional improvements and future extensions

* **Optional** — Automate fixture comparison and summarize guard latency
  from qualification traces. Manual review still needs the same evidence.
* **Future, separately scoped** — General FAT object identity, other effect
  bundles, temporary-object cleanup and recoverable journaling require new
  review. If the narrow design cannot prove safety, keep the gate closed.

## IMPLEMENTATION-READINESS

**Bounded M3 negative enforcement authorized. Acceptance remains blocked.**
The live positive trial remains outside scope. Advance only on recorded
evidence for the preceding step, retaining [4E gates](hw-usb-11c-4e-readiness.md).

1. **Characterize first.** Enter with the unchanged candidate. Record each
   route, caller, feature dispatch, profile, credentials, direct errno,
   handles, bytes and namespace before and after observation. Cover ordinary,
   read-only and already gated writable fixtures. Verify rows 1–3 against these
   measurements before integration. Stop on unexplained differences.
2. **Qualify negative enforcement.** With approved interfaces, exercise the
   route table and hosted spoof, replay, expiry, exhaustion and loss cases.
   Require refusal or traced unreachability for every excluded effect,
   unchanged compatibility, ordinary and gated builds, service and client
   regressions and `tools/audit_vfs_cutover.py` with both
   `--check` and `--no-growth`. Stop on any uncovered path,
   new regression, nonzero mask or unexpected effect.
3. **Prove live ordering separately.** Only on separately authorized fresh,
   explicitly provisioned disposable QEMU FAT fixtures, require an independently
   authorized mkdir crossing the same boundary for acceptance-first evidence.
   M3 supplies no such authority. If unavailable, keep that proof open.
   Correlate checkpoints before and after acceptance with closure,
   explicit revoke, lock, logout, session switch, dropped notifications,
   disconnect, downgrade, owner death, late receipts
   and identical replacement. Observe busy with a live holder through final
   close or exit. Require no post-fence acceptance, duplicate effect, stale
   reuse or leaks and complete settlement. For
   closure first, require zero submissions. For acceptance first, correlate
   one accepted operation with its original terminal result and release.
   Timing alone or a hosted model cannot qualify a race.
4. **Audit and stop.** Independently compare denied media with pristine
   hashes, namespace and offline `fsck.fat -vn` after clean shutdown.
   Preserve every attempt. Stop and retire uncertain fixtures on changed
   denied media, ambiguous outcome or missing settlement. Require independent
   coverage review before M4. Retain the historical VFS failure in
   `boot_root_seed_precedes_registration_and_writable_service_publication`,
   incomplete libc run and retired unsettled seaw attempt at original scope.

The original design review collected no runtime evidence. M4 isolated consent and M5 native
writable qualification require separate approval. Desktop mutations, reboot
persistence, physical and production writable readiness remain blocked.
