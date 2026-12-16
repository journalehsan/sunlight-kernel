# HW-USB-11C-4F-3B — Milestone 3 qualification

2026-12-16 · 4645bf4c8 plus the incoming working tree

**Milestone 3 remains blocked. Milestone 4 is not ready.** The bounded
implementation refused the sampled effects. Read-only runs establish
ordinary I/O settlement and cannot supply the authorized acceptance-first
witness required by [4F steps 3–4](hw-usb-11c-4f-enforcement-architecture.md#implementation-readiness).
Independent coverage review remains outstanding.

## Blocker inventory and disposition

| Classification | Origin and disposition |
|---|---|
| Demonstrated implementation gap, addressed before 3B | [4F](hw-usb-11c-4f-qualification.md) traced an existing mode-only root open past the create/truncate callback. The bound FAT adapter now refuses subsequent effects before mutation. No successful bypass was demonstrated. Keep mode-only semantics. No new enforcement defect established here. |
| Missing evidence | 4F lacked guest routes, independent media checks, timing, lifecycle and joined settlement. [4F-3](hw-usb-11c-4f-3-qualification.md) supplied the root pair, desktop switch/lock, removal, hashes and hosted timing. [4F-3A](hw-usb-11c-4f-3a-qualification.md) added reconnection, clean unmount and replay. Remaining non-root, alternate-route, live outage, last-holder, request release, review and ordering questions are separated below. |
| Observed failure with unresolved trigger | The two extended 4F-3 failures count against compatibility. The fence predates enforcement. Neither the trigger nor a new regression was established. |
| Historical or independent failures | The VFS boot-root test failed before and after 4F. The 3A boot gate found 31/32 markers, with root stat 72 bytes versus expected 56. Neither was rerun or fixed. Retain the [partial libc run](hw-usb-11c-4a-qualification.md), earlier binary build failures, [initial Persian failure and later correction](hw-usb-11c-4d-qualification.md), ignored Files test and retired unsettled seaw. No blanket suite pass. |
| Later work | Decisions 10–12 concern protected consent, protocol messages and limits in M4. Positive desktop operations, persistence and wider native writable qualification belong to later separately authorized work. The missing live ordering proof remains an M3 blocker even though M3 cannot issue its own permission. |

## Targeted native evidence

Local evidence in `target/4f3b/` includes the guest commands, inputs, serial
logs, traces, fixture records and audits. Reused the 4F-3 Q35 two-vCPU TCG
SeaBIOS setup and FAT32 seed. Each new guest used a fresh mode-0444 copy,
read-only file and raw nodes, new serial, zero fixture assertions, authorization
and writable range, port 3 and reported write protection. No preflight,
write-test or writable FAT. No OVMF replay. Its existing results remain
limited to the earlier workloads.

Temporary diagnostic builds used the six 4F-3 read-profile switches in
`nativebuild`. The clients used the existing cat, static musl hello-linux
and StorageCtl slots. Only StorageCtl attempted administrative withdrawal.
Temporary USB owner logs observed successful RELEASE after slot clearance
and, in the corrected build, dead-client reap immediately before slot
removal. No change to enforcement, transport decisions or the FAT latch.

* **sea11** used the first 3B probe build in `revision/`. Root Helios
  reported shared writable mmap 13 and shared read mmap 95. Path truncate,
  link, symlink and rmdir returned 38, chmod 30. Replacement rename,
  exclusive existing open, truncating open and mkdir also failed per
  checked exit 0. TTY output truncates the later errno text. After TTY
  logout and a real UID/GID 1000 login, cat, outbound cp and local cat
  delivered `Rust is cool!` plus newline. mkdir and inbound cp failed,
  and source cat succeeded again. The harness ended with status 143
  after the second logout. No QEMU status or S5 proof. **Retired**.
* **sea12 and sea13** used ISO SHA-256
  `8c41eae624cc0dfa89b976db84e49486a360f8f14ef40e7d66b7c5a5373e651f`.
  In sea12 lines 1946–1986 a root RDWR holder changed GID then UID to
  1001. Write failed, cursor stayed zero, all 14 bytes read correctly
  and close succeeded. New write modes, creation, truncation and mkdir
  failed. Fresh read open also failed. The zero-mask assertion succeeded.
  [setgid and setuid](../../kernel/src/arch/x86_64/syscall.rs) explicitly
  [withdraw the retained root profile](../../kernel/src/ipc/vfs_registration.rs).
  This is a changed-credential case. It cannot certify fresh-login errno
  or a healthy fresh open for 1001.
* **sea13** lines 2876–3823 show root TTY exit and a fresh user login
  (1000:1000) after remount. Rust via sunlight-libc checked zero masks,
  denied WRONLY, RDWR, append, truncate, create, mkdir, replacement
  rename and unlink, then exact read and close. Helios returned 13 for
  RDWR, truncating WRONLY and mkdir and checked exact readback. Ordinary
  cat then succeeded. All three exited 0. Reuse 4F-3 for root dup, EOF,
  append, writev, pwrite, resize and shorter local overwrite. Native Rust
  uses the libc wrappers here. No separate native C ABI matrix is claimed.

## Route review and lifecycle limits

* [Native staging](../../services/vfs_server/src/directory/attachment/native.rs)
  matches connection, controller and extent, binds the lease and applies
  `deny_mutations` before publishing the USB backend. Ordinary non-USB
  mounts skip this restriction. The [adapter](../../sunlight-fs/src/vfs.rs)
  checks path writability before namespace effects and policy before
  descriptor write or truncate. Open mode, alias, transferred description
  or a new caller cannot clear that backend bit. The read-only device may
  reject earlier. Only the hosted writable-capable fixture distinguishes
  the policy denial from that ceiling. Retain 4F's default coordinated
  route, c1e2/c2e token variants, alias and victim checks and both gated
  build results at their recorded scope.
* [Helios mmap](../../kernel/src/arch/x86_64/syscall.rs) rejects shared
  write protection before AcquireBacking. A read mapping would require
  [retain_backing](../../services/vfs_server/src/open.rs) and
  [retain_sealed_file_range](../../sunlight-fs/src/vfs.rs#L1867), which
  explicitly returns Unsupported for FAT. No such backing exists to
  upgrade with mprotect or write back. The conditional mprotect probe
  therefore did not execute. The legacy [handle writer](../../services/vfs_server/src/main.rs#L1295)
  accepts only /etc/localtime.
* [SM](../../services/sunlight-sm/src/block.rs) restricts the VFS
  parent to INFORMATION and READ. Raw and attachment write scopes
  require a matching role and provisioned range absent here.
  [USB dispatch](../../services/sunlight-usb-mouse/src/storage_ipc.rs)
  checks the exclusive reservation, issued children, live device and
  issuer for filesystem writes. Payload staging cannot dispatch. No
  dirty FAT operation was produced for a deferred worker. This traces
  exclusion in this profile. It does not exercise every direct peer,
  legacy message, alternate worker, fork/exec, extension or shared-VM
  submitter live. Hosted owner and transfer tests cover only their
  respective boundaries.
* **Account loss** in sea12 lines 2330–2760. After broker PID 37 was
  reaped, mkdir failed with service errno 30 and exit 1. The duplicate
  still read the expected bytes after busy withdrawal. An empty TTY
  mounts response at 2920 cannot prove absence. Shutdown still found
  lease 1 active. After sessiond was also stopped (3219), poll misses
  appeared. Typed mkdir, cat and unmount lacked completion records.
  No denial, successful read or explicit withdrawal inferred from them.
* **sessiond loss** in sea14. Reused the original 4F-3 ISO (SHA-256
  prefix `7ae53a168102`) and ran `cat mhold | sunlightctl stop sunlight-sessiond`.
  The holder opened at 2238. PID 34 was reaped at 2249. Six subsequent
  mkdir calls returned VFS errno 30 and six read calls returned without
  error before close at 2512. The holder checks read success only.
  No new process launch after service loss is assumed.
* Reuse the 4F-3 lock/switch holder, Files restart and stale-handle
  removal pair, 3A replacement histories and hosted Account expiry,
  restart, stale delivery and registration withdrawal. These establish
  sampled refusal and cleanup. No unlock acknowledgement, continuous
  foreground proof, live loss-detecting cross-owner ordering or logout
  during pending delegation was observed. No pending decision exists.

## Resource settlement and media

In sea13 lines 2004–2369 StorageCtl duplicated an open read handle,
closed the original and got EBUSY (−16) for mount 9223372041149743107.
The duplicate read all 14 bytes. PID 43 exited holding it and was reaped
at 2035. The next unmount revoked and released lease 1 once and exited 0.
Inventory was empty and remount established lease 2 on grant 17.
Shutdown synchronized and released that lease. Sea12 retained lease 1
until shutdown. Both ended with zero descriptions and refs, vacant parent,
no active lease, pending blocks, transport, mappings, flush, retained data,
DMA or unresolved work before S5. Sea14 also settled its single lease.
All three QEMU exits were 0. QMP key release saw a broken pipe at exit.

The instrumented guests each had one controller and connection 3.
Within each guest the audit checked unique accepted IDs, exactly one
terminal outcome 0 per ID, then exactly one owner release or reap marker,
and matching READ(10) counts. Request 2 belonged to the boot block-probe
and was reaped after client death. Its pattern check still failed on
the FAT boot sector. Request 4 was the VFS diagnostic read. The rest
were attachment reads by VFS (3, 50). The [read client](../../services/vfs_server/src/usb_volume.rs#L188)
checks STATUS, copies chunks and requires RELEASE success. A provider
marker alone cannot certify delivery to an application.

| Guest | Attachment grant and reads | Explicit releases | Dead-client reaps | Total reads |
|---|---|---:|---:|---:|
| sea12 | 5 × 19 | 20 | 1 | 21 |
| sea13 | 5 × 11 and 17 × 48 | 60 | 1 | 61 |

This joins request, grant, lease and final inventory for ordinary reads.
Refused mutations had zero transport submissions. Neither a read receipt
nor a clean inventory proves original mutation outcome, late receipt
handling after provider death or a fenced/drained acknowledgement.

**Other attempts retained.** Incoming local sea9, sea9b and sea9c had
123, 126 and 126 reads and reached S5. Their credential-change probes
panicked (101) or failed fresh open (1 twice). Sea9c also failed local
creation. Sea10 had 15 reads and rebooted from login without S5.
In sea11 the first credential probe panicked after the mode checks.
The busy probe confused local publication 3 with the mount ID and
received −22. Sea12/13 used LIST_MOUNTS instead. Sea11 had 78 terminal
reads and 77 explicit releases, with no release witness for diagnostic
request 4. Sea10 and sea11 remain excluded from settlement. No copy
was reused. Retain the earlier harness, firmware, client and shutdown
failures from 4F-3 and 3A, including sea6–7 and ovmf6–7.

After QEMU closed, `audit.py` compared all eight local 3B copies above
(including sea14 with 28 reads) against the 4F-3 seed. All recorded
before hashes, final whole-image hashes, recursive mtools listings and
four file hashes matched. Seed and copies passed `fsck.fat -vn` with
9 files and 36/66,922 clusters. SHA-256 was
`fc4867fa2b1aa2e9e9c4bb60f3793a19a456cdf0b55af88fec6765f3d7e07faa`.
Traces contained only opcodes 00, 12, 1a, 25 and 28. See `audit-early`,
`audit12`, `audit13` and `audit14`. Media integrity does not settle
interrupted runs.

## Existing application compatibility

Preserve [the 3A investigation](hw-usb-11c-4f-3a-qualification.md#failure-root-cause)
unchanged. Sea3 line 7509 failed during read and ovmf3 line 7432 during
open after reverse copy was refused. Later accesses stayed fenced.
All submitted reads had successful transport outcomes. The incomplete
client-side sequence and pre-existing first-failure latch explain the
persistent loss of access. The failed IPC step and initiating cause
remain unknown. Concurrent host work was correlated only. No latch
change, retry or recovery experiment.

Sea4/ovmf4 passed the shorter repeat. Sea5/ovmf5 passed the decisive
post-refusal read and stopped before the trailing repetitions.
Sea8/ovmf8 each returned eight correct reads over three replacements
and clean remount. These are separate observations. Keep both original
FAIL results. No new instance of that late failure was observed here.

Reuse 4F-3 native Files discovery, close/restart and local save checks,
[4D](hw-usb-11c-4d-qualification.md) English/Persian, RTL, themes,
action restrictions and notification clearing, and 3A hosted Files
(35 passed, one ignored), Edit (4), libc file_ops (9) and volume_access
(1). The copy tests include partial failures and source preservation.
[Edit](../../sunlight-edit/src/main.rs#L738) marks the buffer saved
only after successful write. These results do not qualify a live USB
editor save or every GUI failure path. Retain the 4F-3 hosted tmpfs
and ordinary FAT timing comparison without a guest performance claim.

## Focused hosted checks and restoration

Offline x86_64-unknown-linux-gnu library filters in `target/4f3b/host`
and `host.log` passed **27/27**. No full matrix or boot-gate replay.

| Owner | Passed | Selected coverage |
|---|---:|---|
| VFS with c2e, c2i1 and persistent KV | 14 | Removable policy, directory tokens, owner barrier, ambiguity, transfer, shared close/exit, retirement, lease loss, late ack and replacement |
| FS | 2 | Refused effects on both simulated device modes, disconnected retirement |
| SM | 3 | Attested VFS role and binding, fixture geometry and scope, restart |
| USB | 5 | Owner exit, pre-submit cancellation, DMA busy, lost messages, late completion |
| Kernel | 3 | Participant exit, logout before commit, Account restart, stale delivery and expiry |

Both `python3 tools/audit_vfs_cutover.py --check` and
`python3 tools/audit_vfs_cutover.py --no-growth` exited 0 with zero
ring-0 VFS ownership references and zero growth.

Restored the original cat and StorageCtl sources, USB owner source and
hello-linux ELF and compared each with its saved copy. With no SUNLIGHT
overrides, `cargo build --offline -p sunlight-kernel` exited 0
(`ordinary.log`). The enclosing script returned 1 **after** Cargo
succeeded because it compared the generic release StorageCtl binary.
[The default candidate embeds OUT_DIR/storagectl](../../kernel/src/main.rs#L160).
The corrected check (`markers`, `markers.log`) found that actual binary,
cat, hello-linux and the USB owner embedded in the ordinary kernel.
The M3B probes, earlier holder and user markers, test path and USB
runtime endpoint marker were absent. The generic `[M3]` also occurs
in an [unrelated ping message](../../kernel/src/main.rs#L2004), so
the check used diagnostic-specific strings. No whole-ELF equality
criterion was applied.

The pre-run SHA-256 manifest verified all 554,719 hashable entries
from the tracked and non-ignored untracked tree. Fourteen icon links
pointed at directories or a missing target and were excluded from
content hashing. Git showed no icon changes. The incoming working
tree was already modified. This report is the only source-tree addition.

## Consolidated final M3 gates

| Gate | Result | Decision basis |
|---|---|---|
| Bounded negative enforcement | PASS for tested effects | Zero masks, preserved ordinary mode-only reads, no denied effect reached media. Hosted restricted writable-capable backend distinguishes the backstop. |
| Native route coverage | PARTIAL | Root, fresh non-root, changed credentials, description effects, shared-map exclusion and namespace samples. Alternate submitters and raw/deferred paths have limited source or hosted coverage. |
| Lifecycle consistency | PARTIAL | Live Account and sessiond loss, TTY user change, lock, switch, removal and replacement sampled. Combined outage commands unconfirmed. No global ordering proof. |
| End-to-end resource settlement | PASS for traced reads and holder exit | 82 accepted reads reconciled across sea12/13 including two diagnostic reaps. Busy to final exit to successful unmount observed. Interrupted attempts remain excluded. |
| Acceptance-first ordering and original mutation settlement | OPEN, blocking | No authorized positive witness. No joined evidence for both race orders, dropped events, late mutation outcome and release through owner death. |
| Existing application compatibility | MIXED, blocking | Two preserved extended failures. Later reads, local saves, outbound copy and sampled client checks succeeded. No new enforcement regression demonstrated. |
| Media integrity | PASS for audited bytes and traces | All eight local 3B copies matched. Reuse 3A earlier pair audits. |
| Ordinary filesystem performance | MEASURED | Reuse 4F-3 hosted measurements only. |
| Targeted hosted checks | PASS, 27/27 | Historical VFS failure, incomplete libc and boot expectation drift remain separate. |
| VFS ownership | PASS | Both guards zero. |
| Ordinary build restoration | PASS | Cargo success, restored tree and diagnostic-specific marker checks. |
| Independent coverage review | OPEN, blocking | This source review and independent media comparison do not constitute independent route sign-off. |
| **Milestone 3 qualification** | **BLOCKED** | The unresolved gates above prevent acceptance. |
| **Milestone 4 readiness** | **NO-GO** | No progression or automatic initiation. |

No permission was issued, no consent prompt was shown and no USB
mutation succeeded. No formatting, admission expansion, production
change, commit or push.
