# HELIOS-GIT-05: local Git history and branches

**PARTIAL.** The unchanged Git produced three real commits. The exported
history passes independent object, parent, ref, HEAD, index, worktree and
host `git fsck --full --strict` checks. Complete in-guest branch and
repository integrity qualification remains open.

| Branch at publication | Commit | Subject |
| --- | --- | --- |
| `main` | `7732dab45c876a95c69d13eaefc6d6e6ad8919ed` | Initial commit |
| `main` | `503e3fb93eeb7fc3741e9dbec006bd68c830d48f` | Second commit |
| `feature` | `79b247306a805e676ea678c93eb1f163af8b716a` | Feature commit |

Staging, both diff paths for the size-changing edit, commit inspection,
clean porcelain after each commit, branch listing, and `switch -c feature`
passed. Native stat could not find the checked HEAD, config, index or
current branch lock at any of the three commit checkpoints.

The interactive three-commit run's `git switch main` exited zero. The next
`git status --porcelain` launched as PID 127 and timed out without output or
an exit code. Serial shows successful file-backed mappings of 137, 153 and
51 bytes and completed VFS stat replies, including ENOENT probes. It does
not identify a failed syscall caused by the hang. Follow-up commands did
not settle. This run ended via harness termination, so its exports establish
the earlier snapshots and no clean shutdown or post-switch verification is
inferred from them.

The qualification uses the ordinary guarded release image from
[HELIOS-GIT-04](helios-git-vectored-io.md) and the unchanged Git 2.56.1
executable. The repository lives at `/tmp/ghistory` in a fresh authenticated
guest. `main` is selected by `git init -b main`. The fixture uses only
repository-local author and committer identity (`Tester <tester@localhost>`),
`commit.gpgsign=false`, `core.editor=false`, `--no-pager`, and explicit
`-m` messages.

The ELF extracted from the booted ISO matches the release kernel. The complete
VFS server ELF occurs at kernel offset 36,577,848; Git occurs 44,674,250 bytes
into that server ELF. A Native program reads `/bin/git` through the live
filesystem and reports SHA-256
`1df52e733ac5a90d5040f053644c94a5b0d45991455c7368460aabf4a6e9bf6d`.
Executable acquisition and loader capacity both remain 4,429,976 bytes.

Each guest snapshot uses Native `cp` to export the exact loose objects, HEAD,
branch ref, index, and worktree sample. The export files on the scratch state
volume are evidence from the tmpfs repository. After shutdown, the host reads
those files with `mtype`, inflates the objects, checks type and size, recomputes
the SHA-1 over each Git header and payload, verifies the parent chain and tree
entries, and checks the Native copies of HEAD, refs, and index. Git command
output in the [results ledger](helios-git-local-history-results.json) is the
ordinary TTY preview and can be truncated at the serial log boundary.

The first attempt used a shorter second fixture. Native `cp` opens existing
files with `O_WRONLY | O_CREAT` and leaves their existing tail in place.
Native cat read `SunlightOS Git second fixture\nure\n` and stat confirmed
34 bytes. Git reported an empty diff, clean porcelain, and an empty cached
diff after add. Its index still showed ctime and mtime as `0:0`, with the
original size. A separate ordinary Linux ABI probe overwrote four bytes in
place and read back the new contents. Both calls to
`newfstatat(AT_FDCWD, "/tmp/git05-stat", buf, AT_SYMLINK_NOFOLLOW)`
returned zero with the same inode and size and with ctime and mtime still
zero. The [service stat adapter](../../kernel/src/ipc/vfs_registration/stat.rs)
leaves both timestamps zero. This is a same-size change detection limitation
even when the write succeeds. The qualification uses successively longer
replacements and checks the exact bytes before staging.

Git's automatic maintenance reports “cannot fork() for maintenance” after
publishing the commit, which still exits zero. A separate release diagnostic
replays with the same Git binary and traces Linux syscall 57, `fork(void)`,
returning `-38` (`ENOSYS`). No child reaches exec. The capture logs all six
registers even though `fork` takes no arguments.

In the diagnostic, `git fsck --full --no-progress` exits 25 and names three
failed subprocesses, in order: `refs verify`, `multi-pack-index verify`, and
`commit-graph verify`. Each failed at the same syscall. The exit bits are
`ERROR_REFS` (8), `ERROR_OBJECT` (1; packed source verification), and
`ERROR_COMMIT_GRAPH` (16). Each verifier can be invoked directly; the
diagnostic also passes the remaining object and connectivity checks with
`-c core.commitGraph=false -c core.multiPackIndex=false fsck --full
--no-references --no-progress`. The full combined command remains a distinct
gate.

The historical pre-login failures in
`target/helios-git-04/{before,unlink-trace}/serial.log` remain **FAIL**:
both stopped with “write did not settle; DMA remains pinned.” The earlier
shell diagnostic remains **BLOCKED**. Later successful boots do not explain
those failures.

Both unchanged ownership guards passed before and after the work. Separate
ordinary runs passed authoritative chmod, bounded service `writev`, page-backed
tmpfs quota, shared Native/Helios access, persistent KV, Btop, and authenticated
shutdown. Those runs reached zero descriptions and references before ACPI S5;
each of the two parents retained 20,480 DMA bytes and reclaimed zero, with no
unresolved work. Independent closed-image FAT checks and payload verification
passed. The three-commit run has a separate settlement verdict.

The ordinary release kernel, VFS service, Git and their limits did not change.
The host matrix and the service-owned `readv` gap are **NOT_RUN** in this
milestone. Network Git, persistent FAT repositories and crash durability are
also **NOT_RUN**. The diagnostic kernel added temporary trace logging only;
the trace patch and raw captures live under `target/helios-git-05/`.

Reproduce the ordinary test with
`python3 tools/test_helios_git_history.py KERNEL FRESH_OUTPUT NATIVE_HASH`
using the ordinary HELIOS-GIT-04 release kernel and the Native hash utility
from HELIOS-GIT-02. The reconstructed host repository is under
`target/helios-git-05/final-history/verified-repo/`.
