# HW-USB-11B-2B-3B-2: shared descriptor lifecycle

**FAIL: opening-task exit.** Both two-vCPU guests lost the service row
while fd 3 remained installed in the shared table. The storage workflow
completed because the diagnostic recorded the failed seek and continued.
Guest status zero does not override this failure.

| Gate | Status | Evidence |
| --- | --- | --- |
| PARKED-WRITE-CLOSE | PASS | Both guests closed the last reference between dispatch and reply. |
| PARKED-SYNC-CLOSE | PASS | Same sequence on a fresh description. |
| DESCRIPTOR-REUSE-SAFETY | PASS | Both reused fd 3 before each reply; README offset stayed 3. |
| OPENING-TASK-EXIT | FAIL | After worker reap, service SEEK and CLOSE returned 9 on both guests. |
| FINAL-TABLE-PARTICIPANT-EXIT | PARTIAL | Hosted table drain and owner retirement pass; native exit with a deliberately live row NOT_RUN. |
| CONCURRENT-CLOSE | PASS | Barrier start, one winner, both workers reaped; hosted one final release. |
| EXACTLY-ONCE-DESCRIPTOR-RELEASE | PARTIAL | Single delivery fixed; premature retirement prevents proving correct final release across exit. |
| QUEUED-CLOSE-RETIREMENT | PASS | Hosted retirement twice before pull, one delivery and ack, duplicate rejected, slot empty. |
| ORIGINAL-OPERATION-RESULT | PASS | WRITE 41, SYNC success; exact replies consumed once. |
| OWNERSHIP-ISOLATION | PASS | Existing unrelated and ambiguous row tests pass; exact-owner checks unchanged. |
| FAT32-FSINFO-POLICY | PASS | Unknown hints explicitly supported. |
| NATIVE-LIFECYCLE-QUALIFICATION | FAIL | Reproducible opener-exit failure on both firmware paths. |
| CLEAN-UNMOUNT | PASS | Both withdrew the USB lease, unmounted and shut down from guest, status 0. |
| INDEPENDENT-IMAGE-AUDIT | PASS | Both clean audits and read-only fsck passed. |
| VFS-OWNERSHIP-GUARDS | PASS | Zero remaining and zero new references. |
| Six-cell matrix | NOT_RUN | Separate milestone. |
| HW-USB-11C admission, production and physical writable readiness | BLOCKED | Resolve lifecycle gaps and complete native matrix first. |

## Hosted evidence and correction

Artifacts under `target/hw-usb-11b-2b-3b/`. The first run
(`b2-registration.log`) exposed two distinct results. A parked mutation
correctly prevented a nested pull from overtaking it; the test now waits
for its reply before pulling CLOSE. Separately, NEXT returned the same
unacknowledged ordinary CLOSE twice. In the kernel file channel,
`Publication::single_delivery` now includes fire-and-forget CLOSE and
excludes compensation retries. No global identity or USB changes.

`b2-registration2.log`: 153 passed, including the parked-owner lookup,
reply correlation, stale replies and queued retirement. `b2-fd.log`: 22
passed using production FdTable with synchronized competing takes, reuse and
drain. These are separate hosted tests; the combined interleaving was native.
`b2-suite.log`: FAT 26, filesystem 144, storage manager 6, USB 82 passed.
VFS 105 passed, one historical failure preserved:
`boot_root_seed_precedes_registration_and_writable_service_publication`
at file_channel.rs:111. Both audit_vfs_cutover.py modes passed
(`b2-final-check`, `b2-final-no-growth`).

The hosted service test explicitly calls transfer_file before old-owner
retirement and checks backend counts through final retirement. It proves
the mechanism, not automatic transfer on worker exit. The native scheduler
retires the exact worker; the service removes rows keyed to that owner.
The exec transfer path does not establish a worker-exit handoff. A sibling
SEEK alone is not decisive because it requires exact ownership. The later
shared CLOSE also failed, despite local close returning success. The
opener-exit defect remains unresolved. Preserve issuer authentication and
verify a surviving table's ownership before retiring the opener.

## Native evidence

Fresh disposable images, isolated `b2-race` probe, `b2a.build`, ISO SHA-256
`493771de5fd5b3c7b4de5e496e4931df3591ff5afa736a85919f0587bbd93e38`.
Both failed lifecycle attempts, seed copies, serial logs, shutdown JSON,
audits and fsck logs remain under these stems. Pairs are request ID/token.

| Stem | WRITE | SYNC | Post-reap SEEK / CLOSE |
| --- | --- | --- | --- |
| sea2-b2a | 1276/113 | 1285/118 | 1298/121, 1299/121 |
| ovmf2-b2a | 1296/117 | 1306/122 | 1318/125, 1319/125 |

The worker used a timed delay; evidence of overlap is the serial order
dispatch → final close and reuse → accepted reply, not elapsed time.
Both runs verified HELLO and STRIDE contents. Each clean audit counted
541 requests and 59 mutations/flushes. Unmount and lease withdrawal show
storage settlement; they cannot prove all descriptor references balanced.

Historical `sea5-close/serial.log`: WRITE 1297 and SYNC 1307 used token
119 because an alias preserved the original description and dup2 restored
it between operations. Each distinct request received one accepted reply;
CLOSE 1316 followed both. Token 119 identifies the description within its
registration and owner context, not a unique request.

## FSInfo decision and restoration

Keep both free-count and next-free hints unknown (0xFFFFFFFF).
The FAT is authoritative. In sunlight-fat/src/fat/write.rs, invalidate_fsinfo
checks signatures and flushes invalidation before FAT mutation. No summary
rewrite on unmount is required. Both fsck runs computed 128996 free clusters
and reported only the uninitialized summary. This permits unknown hints,
not divergent FAT copies, lost chains or incorrect directory/data contents.
No repair or extra metadata write was performed.

`cargo build --offline -p sunlight-kernel` passed (`b2-ordinary.log`);
the ordinary ELF no longer contains the probe's competing-close or dispatch
markers. No commit or push.
