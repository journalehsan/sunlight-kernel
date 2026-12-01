# HELIOS-GIT-11: Persistent Git and storage grant qualification

**PARTIAL. Defer Git.sunapp packaging.** The [GIT-10 initial commit
qualification](helios-git-authorized-user-storage.md) still stands. The full
workflow and guest authorization matrix are open. The accompanying
[ledger](helios-git-persistent-qualification-results.json) distinguishes fresh
evidence from historical evidence. Logs and disposable images are under
`target/helios-git-11/`; the original GIT-10 evidence was preserved.

| Regression | Verdict | Classification and evidence |
| --- | --- | --- |
| Protected boot | PASS | Outdated runner expectations. The ordinary consumer window contained 18 matching open/close acknowledgements. The wider window also counted a `touch` description retired on process exit and the deliberate busy descriptor. The old raw comparison also excluded the written file's FAT modification timestamp. The corrected busy runner passed protected-write denial, the busy rejection, final settlement and ACPI S5, exact files, and both closed FAT checks. The boot image still must be byte-identical; the other image allows only the intended payload and the matching root entry's four valid write timestamp bytes. See `protected-busy-retry.log`. |
| Service loss | FAIL | Reproduced guest runtime/probe mismatch. Native pathname and stale reads were rejected and Native descriptions closed. The Helios probe exited 74 at its new `openat` check, which expects `-EBADF`. The actual result was not captured, so neither a fixture correction nor a runtime fix is justified yet. Final fault settlement was not confirmed. See `service-loss/serial.log`. |
| Fresh tmpfs Git | PARTIAL | The fresh retry reproduced GIT-10's rapid probe exit 4 at step 25: it did not observe both timing cases. This does not identify whether a same-tick or later-tick sample was missing. GIT-10's shorter attempt hit a separate runtime settlement panic, “write did not settle; DMA remains pinned”; its missing observer socket then masked the original failure in the runner traceback. Neither is a proven fixture defect. |
| Storage grant controls | PARTIAL | GIT-10's remount attempt lacked a matching foreground exit. Successful withdrawal and a mismatched target rejection alone do not prove stale-grant rejection. The incomplete execution does not establish why remount did not report completion. |

The private attachment is Ring 3 owned. The assigned UID in the dedicated
boot fixture is UID 0. A fresh ordinary authenticated session ran both
the Native and Helios storage probes against that attachment. Those probes
cover successful authorized operations, permission projection, chmod,
and completion of file synchronization. They do not exercise a second
authenticated UID. The guest fixture and automated login cover only the
seeded root account; a second authenticated session plus a denial probe
still need to be exercised. The shell has account management and logout,
so this is an unfinished scenario, not a claim that the system lacks
support. Host stale-incarnation and foreign-UID tests remain host evidence.
The mismatched device guest test was not run. Withdrawal settled on the
GIT-10 guest; private-mount service-loss settlement remains unqualified.
The fresh protected boot test and historical trusted-state chmod denial
cover separate policy checks.

| vCPUs | Verdict | Scope |
| --- | --- | --- |
| 1 | PARTIAL | Fresh private FAT repository, unchanged SHA-256 verified Git 2.56.1, author configuration, three successful commit commands across main and feature, and repeated branch switching with exact file readback and clean status. The first attempt hit a missing pager; with `--no-pager`, the staged and unstaged patches both matched the expected full diff for the different-size edit. See `cpu1-retry/boot1/commands.json`. |
| 2 | NOT_RUN | The full one-vCPU workflow is the prerequisite. |
| 4 | NOT_RUN | The full one-vCPU workflow is the prerequisite. |

Independent rechecks of both closed GIT-10 FAT extents passed
`fsck.fat -n`. Both previously extracted repositories passed
`git fsck --full --strict` and still resolve HEAD to
`cbb1a19870d8751b66afb7bc76668b9057610a85` (see
`historical-integrity.log`). This is the initial commit evidence. The
three-commit workflow, reboot follow-up commit, and time-boundary coverage
must be assessed separately. FAT modification times retain the previously
measured two-second granularity. No same-size Git detection guarantee or
crash durability claim follows from orderly shutdown.

Both unchanged ownership guards passed before and after this work. Only
test tooling and documentation changed, so the runtime-change rebuild
matrix was not triggered. GIT-10 records persistent KV, Btop, executable
acquisition, chmod, writev, pread64, FAT timestamps and sync evidence with
their original scopes. Service-owned readv remains separate.
