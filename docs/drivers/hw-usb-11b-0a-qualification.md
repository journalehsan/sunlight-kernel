# HW-USB-11B-0A — FAT mutation containment

The original directory publication bug reproduced on the unchanged FAT driver.
The hosted backend copied the complete parent directory sector, then returned
an error. The parent short entry pointed to cluster 3 while the driver issued
two more writes, clearing its allocation. The same test now stops at the
parent sector and retains cluster 3 in both FAT copies.

## Production path

VFS mkdir calls FAT mkdir_path. allocate_cluster scans the FAT, writes EOC
to the mirrors and clears the child. mkdir initializes dot and dot-dot.
create_link finds slots, constructs the short entry (and preceding LFNs when
needed), and write_slot reads and rewrites the containing sector. Previously
write_block errors became FatError::Io; create_link also performed a fallible
lookup *after* writing the short entry. Either error reached mkdir's unconditional
free_chain before FatFs::mutation could set poisoned. A failed compensation
was ignored.

There is now no fallible lookup inside create_link after publication. FAT's
mount-local I/O gate records the first ambiguous failure before returning to
the caller. Successful writes are tracked within the exclusive mutation
borrow; partial compound operations fence the mount even when their last
write was definitely rejected. mkdir can release its private child only before
possible publication and without intervening changes to the parent. Rollback
uses the same gate. Successful private cleanup does not restore FSInfo hints.

File creation starts without a data cluster but can extend the parent chain
or leave partial LFN slots. File extension allocates and links clusters before
publishing the new size. Truncate and unlink change the reference, flush, and
only then reclaim. Rename publishes its destination, flushes, deletes the
source, flushes, then frees any replaced chain. None has mkdir's unconditional
release; all go through the mutation gate. No operation promises atomicity.

Unknown providers default to possible media effects. A provider can establish
pre-submission rejection explicitly. Completion is success; Failed and
Uncertain remain distinct terminal errors inside the I/O gate, and neither
authorizes cleanup. No USB status, request outcome, DMA or lease transition
was changed. Reads also go through the gate because a cache miss can evict a
dirty slot. Standalone barriers can retry only with provider evidence that
sector writeback did not fail; barriers inside compound mutations cannot.

VFS retains the failed writable mount, cache, and identity; close still
discharges the handle. Withdrawal cannot move the uncertain writable backend
into a clean settlement. While it is retained, new FAT publication in that
namespace is refused even under another path/source: the namespace cannot
establish that a new connection is different media. This is an in-memory
quarantine, not a persistent on-disk dirty marker. Losing the namespace
(restart/reboot) or constructing an independent raw FAT instance bypasses
that memory. Filesystem verification is required before reuse; no recovery
or repair is implemented.

## Evidence

Wn denotes a write to LBA n, F a flush. The controlled disk logs every
mutation attempt; full per-test traces are in
`target/hw-usb-11b-0a/verified.log`. Replay with
`cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-fat -p sunlight-fs --lib -- --test-threads=1 --nocapture`.

| Hosted case | Result |
|---|---|
| Directory write rejected without modification | Safe rollback writes both FAT copies; independent comparison preserves the parent and original allocation map. |
| Full write then device failure | Old trace: W1 W7 F W8 W9 W11 W11 W10(error) **W8 W9**. Fixed trace ends at W10. |
| Partial write then device failure | First 12 bytes applied: name and attributes changed but cluster field unchanged; both copies retain the allocation. |
| INDETERMINATE directory write | First 28 bytes applied, including cluster pointer; fixed trace ends at W10. All three failure images match their expected full byte arrays. |
| INDETERMINATE allocation | W1 W7 F W8(error); second mirror untouched. |
| Rollback failure | W1 W7 F W8 W9 W11 W11 W10(rejected) W8(uncertain); no second mirror or replay. |
| Queued writer / attempted reuse | Two threads share the mount lock; second mkdir fails without a new block event. |
| Extension | F W8 W9 W12 W8 W9 W12 W10(error); no release after updating size. |
| Truncate / delete | Each fails at W10; no subsequent reclamation. |
| Dirty eviction / later flush | Single-slot writeback fails at W10; subsequent lookup, allocation and sync produce zero backend events. |
| Close / withdrawal / reconnection | Close succeeds; writable attachment remains retained, clean withdrawal fails, alternate source/path cannot publish. |
| Ordinary mutations | Creation, allocation, long names, rename, truncate, delete, flush and clean remount tests pass. |

## Qualification gates

| Gate | Status | Scope |
|---|---|---|
| FAT-ROLLBACK-ROOT-CAUSE | PASS | Red before production edits, green afterward. |
| BLOCK-MUTATION-EFFECT-PROPAGATION | PASS | Hosted rejection, completion, device failure and indeterminate; legacy unknowns conservative. |
| UNCERTAIN-DIRECTORY-ENTRY-WRITE | PASS | Production FAT, hosted provider. |
| DEVICE-ERROR-AFTER-MEDIA-MODIFICATION | PASS | Hosted full-sector failure; native precedent remains 11B-0. |
| PARTIAL-METADATA-WRITE | PASS | Hosted torn sector. |
| SAFE-CLUSTER-RETENTION | PASS | Both FAT copies inspected. |
| UNSAFE-ROLLBACK-PREVENTION | PASS | No post-failure release, including failure during valid rollback. |
| MOUNT-FAILURE-CONTAINMENT | PASS | Live namespace and its ordinary remount/reconnect paths; no crash-persistent quarantine claimed. |
| CONCURRENT-MUTATION-REJECTION | PASS | Shared locked mount. |
| DIRTY-CACHE-SAFETY | PASS | Failed writeback not retried through reads, writes or sync. |
| NO-AUTOMATIC-REPLAY | PASS | Backend event assertions. |
| FLUSH-AFTER-UNCERTAINTY | PASS | First terminal error preserved; no backend flush. |
| SAFE-WITHDRAWAL | PASS | Hosted writable quarantine; established read-only disconnected release retested separately. |
| SUCCESSFUL-FAT-MUTATION-REGRESSION | PASS | 21 FAT and 141 filesystem tests. |
| PROTECTED-FAT-REGRESSION | PASS | Hosted current code; archived protected guest reached S5 and passed both closed-image checks. |
| READ-ONLY-USB-VFS-REGRESSION | PASS | Archived SeaBIOS/1 guest, mount and replacement audits. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict and no-growth audits: zero references. |
| WRITABLE-VFS-ADMISSION | BLOCKED | No writable USB mounting, trusted writable grants or exclusive writable leases. |

Additional regression logs are under `target/hw-usb-11b-0a/`. 79 block and
50 USB service tests passed. Authenticated attachment tests passed; full
hosted VFS qualification is PARTIAL: the historical boot_root_seed test
still fails (0 vs 2), including the candidate suite (101 passed, 1 FAIL).
The first development run also failed four filesystem regressions; its
host.log was retained. Standalone barrier classification restored retry for
known barrier-only failures; the rename test now verifies both names on an
independent image copy and asserts denial on the failed mount.

Archived native guests were rerun, not rebuilt with this patch. Read-only
audits observed 64 and 82 sectors, no mutation opcodes, one release of lease
1 on mount and one each of leases 1 and 2 on replacement. Original and
replacement image hashes were unchanged. The 11B-0 reconnect guest passed
WRITE/FLUSH and both closed-image comparisons. Held WRITE and FLUSH guests
passed independently; these are block-contract regressions, not native FAT
fault injection. Original six-cell baseline and all historical harness
failures remain in the 11B-0, 11A-3 and 10C-1 reports, including the
unexplained stress cycle-14 failure. Native short bulk-OUT, invalid CSW,
native torn FAT sectors, physical storage writes, and crash recovery: NOT_RUN.
HW-USB-11B-1 remains BLOCKED.

Changed files for this milestone:

- `sunlight-block/src/lib.rs`
- `sunlight-fat/src/fat.rs`, `sunlight-fat/src/fat/write.rs`, `sunlight-fat/src/tests/fsinfo.rs`
- `sunlight-fs/src/vfs.rs`, `sunlight-fs/src/vfs/attachment.rs`, `sunlight-fs/src/vfs/storage_tests.rs`
- `services/vfs_server/src/directory/attachment/device.rs`, `services/vfs_server/src/directory/attachment/native.rs`
- `docs/drivers/hw-usb-11b-0a-qualification.md`
