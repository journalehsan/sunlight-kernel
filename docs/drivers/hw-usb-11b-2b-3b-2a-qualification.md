# HW-USB-11B-2B-3B-2A: shared descriptor survival

**PARTIAL.** Both 2-vCPU guests passed the opener-exit reproduction.
Both failed clean unmount. No guest-controlled shutdown was established.

## Cause and change

Scheduler::shared_process_index selects the owning Process.fd_table.
The worker borrows that table; reap drains its own placeholder with
take_all_handles. Scheduler termination calls retire_vfs_process for the
exact worker. Runtime::retire_process sets file_retired, next_control
delivers FileOwnerRetired and VFS control calls retire_file_owner.
Table::retire_caller previously dropped the row keyed to the opener even
though the owning table still held the service token. The invariant is
that retiring a borrower cannot end the installed description's lifetime.

The candidate file channel marks ordinary shared OPEN from scheduler
table selection. VFS uses the authenticated worker derivation source
to bind the existing row to the table owner, retaining the exact opener
until retirement. No extra backend handle. The issuer, receipt and reply
remain task-specific. Explicit CLOSE consumes the row; owner retirement
removes remaining rows. Local aliases use the existing service description
reference count. Dispatched mutations keep their publication, original
caller, request ID and token; the retirement barrier waits for that
issuer's mutation reply. This does not prove arbitrary sibling access
or all cross-issuer teardown orderings.

| Gate | Status | Evidence |
| --- | --- | --- |
| OPENER-EXIT-ROOT-CAUSE | PASS | Exact worker retirement previously destroyed a table-owned row. |
| SHARED-DESCRIPTOR-LIFETIME | PASS | Both guests retained both tested rows across worker reap. |
| SURVIVING-PARTICIPANT-ACCESS | PASS | Table owner sought to 0 and read Sun on fd 3 twice per guest. |
| OPENING-TASK-EXIT | PASS | Workers 45 and 46 reaped; owner 44 remained. |
| FINAL-PARTICIPANT-EXIT | PARTIAL | Hosted counts balanced; OVMF exit token 131 recorded, SeaBIOS token 133 exit unconfirmed. |
| PARKED-OPERATION-LIFETIME | PARTIAL | Hosted WRITE/SYNC survive a distinct caller retirement; final issuer SYNC blocks retirement until reply. The distinct caller fixture does not itself open the row. |
| CONCURRENT-CLOSE-AND-EXIT | PARTIAL | Both serialized service orderings tested; no simultaneous native race in this probe. |
| EXACTLY-ONCE-RELEASE | PARTIAL | Hosted repeated retirement and duplicate CLOSE tests pass; incomplete native final accounting. |
| OWNERSHIP-ISOLATION | PASS | Hosted foreign reads, unrelated tables and ambiguous CLOSE regressions pass. |
| HOSTED-REGRESSIONS | PARTIAL | Registration 155, focused candidate 1, FAT 26, filesystem 144, storage manager 6, USB 82 passed. VFS 105 passed; historical boot_root_seed_precedes_registration_and_writable_service_publication FAIL retained. |
| NATIVE-SEABIOS | PARTIAL | sea2-life1: explicit CLOSE 132, deliberately live 133. |
| NATIVE-OVMF | PARTIAL | ovmf2-life1: explicit CLOSE 130, deliberately live 131. |
| CLEAN-UNMOUNT | FAIL | Both returned -16 with README still open. Harness timed out waiting for unmount. |
| INDEPENDENT-IMAGE-AUDIT | PARTIAL | Both fsck.fat -vn exit 0, 26 allocated clusters, unknown free summary. Post-shutdown clean audit BLOCKED. |
| VFS-OWNERSHIP-GUARDS | PASS | Both --check and --no-growth exit 0. |
| Six-cell matrix | NOT_RUN | Outside scope. |
| HW-USB-11C admission, production and physical writable readiness | BLOCKED | Complete qualification outstanding. |

## Evidence and remaining work

Under target/hw-usb-11b-2b-3b/: life1.build, life/ probe sources,
life-reg2, life-focused, life-suite, life-check, life-no-growth and
life-ordinary. ISO SHA-256 ed68b12769c632ce6b2b21bae8e9e4dc478306fbd7729f8e25e9d2cfc154afff.
Both fresh images, seed copies, serial logs, .out and .fsck retained;
prior sea2-b2a and ovmf2-b2a failures preserved. No repair or remount.
Both guests verified HELLO and STRIDE. The probe itself held README
through the same process's unmount attempt. A separate mount controller
must wait for the descriptor-owning process to exit before unmounting
to demonstrate both gates together. No bypass of busy-file checks.
Ordinary offline kernel build passed and its ELF lacks the LIFE marker.
No commit or push.
