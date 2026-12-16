# HW-USB-11B-2B-3B-1 Qualification: shared descriptor ownership and cross-thread close

Status: QEMU and hosted qualification only. HW-USB-11C stays BLOCKED.
Production and physical writable readiness stay BLOCKED. Nothing is committed.

## Gate summary

| Gate | Status |
| --- | --- |
| SHARED-DESCRIPTOR-OWNERSHIP-CONTRACT | PASS |
| CROSS-THREAD-CLOSE-ROOT-CAUSE | PASS |
| AUTHENTICATED-DESCRIPTOR-LIFETIME | PASS |
| CROSS-THREAD-CLOSE | PASS (QEMU native, one probe per firmware path: SeaBIOS) |
| ORIGINAL-OPERATION-TOKEN-PRESERVATION | PASS |
| DESCRIPTOR-REUSE-SAFETY | PARTIAL |
| EXACTLY-ONCE-DESCRIPTOR-RELEASE | PARTIAL |
| NATIVE-DELAYED-WRITE | PASS (SeaBIOS) |
| NATIVE-DELAYED-SYNC | PASS (SeaBIOS) |
| CLEAN-UNMOUNT | PASS |
| FREE-SUMMARY-HINT-ASSESSMENT | PARTIAL |
| INDEPENDENT-IMAGE-AUDIT | PASS |
| VFS-OWNERSHIP-GUARDS | PASS |
| NATIVE-MATRIX-REGRESSION | PASS (stress, 2 vCPU, SeaBIOS and OVMF) |
| HW-USB-11C-ADMISSION | BLOCKED |

## SHARED-DESCRIPTOR-OWNERSHIP-CONTRACT: PASS

* Authenticated requester: the exact issuing task. The kernel stamps
  `request.caller` from `shared_descriptor_caller`, which returns the issuer's
  process identity unless the issuer is exiting. It is never replaced by the
  table owner and no global task-to-process identity change was made.
* Descriptor owner: the kernel descriptor table (shared by threads that share
  an address space) holds the number-to-description mapping. The VFS service
  holds the row `(accepted owner, opaque token)` created by OPEN.
* Accepted-operation identity: a parked WRITE or SYNC keeps its original
  request id, token and accepted owner. `parked_owner` returns that owner so a
  CLOSE meets the operation in the same row.
* Shared tables: threads with the same address-space generation. Independent
  tables always differ in generation, so they remain isolated. VFS retirement
  stays process-level.
* Authority is never a numeric fd. The kernel table resolves the number for the
  issuer, and the service requires the opaque token plus the identity relation.

## CROSS-THREAD-CLOSE-ROOT-CAUSE: PASS

The kernel stamped OPEN with the opening task and the service matched
`(owner, token)` exactly. A close issued by a sibling thread named a different
caller, the service returned BadHandle (9), and the kernel mapped it to EBUSY
(16). The row stayed live and unmount failed. Historical evidence:
`sea2-clean-last-retry` (WRITE token 121, SYNC token 124, 41 bytes once,
unmount EBUSY). In that run the main thread closed, so the probe was extended
with a real sibling-thread close.

Reproduction on the pre-fix service: `sea2-close` (service snapshot with the
old exact-match `index` and `transfer_owner_relation` private) closed the
sibling descriptor and then failed with `[USB-FAT] failed errno=-16`, token 119
never closed. A second failure, `sea3-close`, used the corrected service but the
old kernel, and showed the same EBUSY: the worker thread exited immediately
after close(2) and `retire_file_publications` dropped its queued CLOSE.

## AUTHENTICATED-DESCRIPTOR-LIFETIME: PASS

Fixes, all in existing mechanisms:

1. `services/vfs_server/src/open.rs`: `Table::index` stays exact-owner for every
   operation. A new `close_index` is used only by CLOSE. It prefers the exact
   owner, otherwise a unique row with the same token whose owner satisfies
   `transfer_owner_relation` (same pid and incarnation, or same address-space
   generation). Ambiguity and unrelated callers return BadHandle.
2. `kernel/src/ipc/vfs_registration.rs` and `file.rs`: the close names the
   authenticated issuer. If a WRITE/SYNC is parked on the token,
   `parked_owner` names the accepted owner. A queued CLOSE of an exited worker
   is retained (undelivered, not yet replied, no waiter) so it is delivered
   exactly once; whole-process exit is still settled by the file-owner
   retirement barrier.
3. `syscall.rs`: close, dup2 and dup3 use the shared close helpers.

Read, write, seek, stat, truncate and duplicate still require the exact owner.

## CROSS-THREAD-CLOSE: PASS

`sea5-close` (stem fresh, 2 vCPU, SeaBIOS): `[3B1] sibling close ok`, the main
thread then reopened the freed number (`reuse fd=3`), a second close failed,
token 119 replied `op=6` (ERROR/close ack) once, and unmount succeeded.

## ORIGINAL-OPERATION-TOKEN-PRESERVATION: PASS

`sea5-close`: WRITE dispatched id 1297 token 119 at 24560 ms, accepted at
completion (elapsed 6430 ms); SYNC dispatched id 1307 op 26 token 119 at
30990 ms and accepted (elapsed 6210 ms). Each accepted exactly once with its
original id and token. Hosted tests cover the same property.

## DESCRIPTOR-REUSE-SAFETY: PARTIAL

Native: reuse of fd 3 after a sibling close verified; a double close is
refused. Hosted: service tests for sibling close, ambiguity and unrelated
generation. Not covered: a dedicated kernel-level test that an accepted parked
operation survives number reuse beyond what the native probe shows.

## EXACTLY-ONCE-DESCRIPTOR-RELEASE: PARTIAL

Native: no token left unclosed (`comm` of replied tokens against `op=6` tokens
is empty for `sea5-close`). Service test shows exactly one release and
BadHandle on repeats. Not covered by a new kernel test: concurrent closure on
two CPUs, opener exit with a participant remaining, final owner exit and
unmount with unresolved accepted operations. Existing retirement tests pass
(151 of 151), and the retention rule above was written to keep
`retirement_clears_caller_and_registration_publications` valid.

## NATIVE-DELAYED-WRITE: PASS (SeaBIOS)

41 bytes written once at offset 0, parked 6430 ms (beyond five seconds),
original token. HELLO.TXT verified on the guest after reopen and after reboot.

## NATIVE-DELAYED-SYNC: PASS (SeaBIOS)

SYNC parked 6210 ms with the original token and accepted once, offsets 41 and 3
as expected. Not repeated on OVMF with the delay probe.

## CLEAN-UNMOUNT: PASS

`sea5-close` serial: `[USB-FAT] unmounted`; `shutdown.json` status 0 (guest
controlled shutdown); readback reboot passed
(`reopened and verified /mnt/HELLO.TXT bytes=41`, STRIDE 3073).

## FREE-SUMMARY-HINT-ASSESSMENT: PARTIAL

The FSInfo sector (sector 1) has valid lead signature. In the seed image the
free count was 0x1f7ec (128 996) and the next-free hint 0x13. After the run
both fields are 0xFFFFFFFF, which the FAT32 specification defines as
"unknown, recompute". `fsck.fat -vn` reports "uninitialized (should be
128996)" and mdir computes the correct free space. FAT, directory entries and
data are consistent. Assessment: permitted FAT metadata state, not a missing
data or FAT synchronization obligation. It is a lost optimization hint. It
was not repaired. Whether the driver should write the hint (or the seed
should have been left as is) is a separate design question and is not decided
here, so the gate is PARTIAL.

## INDEPENDENT-IMAGE-AUDIT: PASS

`python3 tools/audit_usb_fat_clean.py target/hw-usb-11b-2b-3b/sea5-close 0`
PASS (requests 536, 59 mutations and flushes). `fsck.fat -vn` clean apart from
the hint above. Image `sea5-close.img` SHA-256
`d2e6a8f3c1f469bd69eaffea50db16b13958dfacd85196c43c22243806f630ec`.

## VFS-OWNERSHIP-GUARDS: PASS

`tools/audit_vfs_cutover.py --check`: 0 references remain.
`--no-growth`: 0 new references.

## NATIVE-MATRIX-REGRESSION: PASS

Normal (non-delay) profile `write3b1`, ISO SHA-256
`a9fe70d0a5ba7c332eb5f56a79a324b4f8f3c04f7556c263a7fea6160e40a0eb` (see `write3b1.build`), fresh images:
`sea2-stress-3b1` and `ovmf2-stress-3b1`, 2 vCPU, stress matrix. Both: status
0, audit PASS (1985 requests, 287 mutations/flushes), unmounted, readback
reboot passed. Historical matrix results are not used. Only the stress matrix
at 2 vCPU was replayed: 1 vCPU, 4 vCPU and the read, fault and detach profiles
were not rerun, so the full matrix is not claimed.

## Hosted results

* `tools/test_vfs_registration_host.py`: 151 passed, 0 failed.
* fat 26, fs 144, sm 6, usb-mouse 82: passed.
* `sunlight-vfs-server`: 104 passed, 1 failed. The failure is the historical
  `boot_root_seed_precedes_registration_and_writable_service_publication`,
  preserved as before (see `hosted.log`) and not caused by this change.
* Kernel `cargo check` (host target, `mm2a_test_injection`) clean.

New tests: kernel `descriptor_owner_tests`; service tests
`shared_table_sibling_closes_exactly_once_and_unrelated_tables_stay_isolated`
and `ambiguous_shared_rows_are_refused_and_exact_owner_wins`; the
`rights_and_identity_are_checked_on_every_descriptor_call` test now accepts a
same-address-space sibling for CLOSE only.

## Limitations

* The probe and delay hooks live in `target/hw-usb-11b-2b-3b/race/` and are not
  in the ordinary build. The probe snapshot's service `open.rs` was refreshed
  and `open.rs.pre-3b1` retains the prior copy.
* Native delayed WRITE/SYNC with cross-thread close ran on SeaBIOS only.
* Retained-close policy: an exited worker's queued CLOSE is kept only while
  undelivered with no waiter. A close already dispatched (mutation pending) is
  detached as before.
* Preserved failed attempts: `sea2-close` (old service), `sea3-close` (old
  kernel retirement), `sea4-close` (build interrupted, no result) and all
  earlier directories.

## Build restoration

Ordinary `cargo build --offline -p sunlight-kernel` restored; no `[3B]` probe
strings. ELF SHA-256
`436ab4abbd657b03ca41962056cde5c7b3d20d96d2259ee617edf863bee6efcf`
(source changed, so it differs from the prior `ordinary.sha`).

HW-USB-11C-ADMISSION: BLOCKED until the PARTIAL gates above, the free-summary
decision and the unreplayed matrix configurations are resolved.
