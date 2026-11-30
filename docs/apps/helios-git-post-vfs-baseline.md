# HELIOS-GIT-01: Git after the VFS migration

The ordinary release guest authenticated successfully and Native tools saw the original Git payload. **Git itself is blocked before ELF loading.** Its historical `mkdir`/`chdir` failure could not be retested. The independent Native control created and listed an empty directory under `/tmp`; this does not qualify Git or cross-personality repository visibility.

## Historical and current results

The [original Git report](../Helios_LinuxCompat/git.md) and [historical harness](../../tools/test_helios_git.py) record Git 2.56.1 passing `--version` after Helios gained a null device descriptor. Historically `git init /tmp/git-helios` ran and exited 128: kernel mkdir succeeded, but service-owned chdir could not see that directory. The current launch fails earlier, so there is no current Git exit 128 or evidence about the old chdir symptom. The [ownership audit](../architecture/ownership-boundaries.md) describes the routing transition.

## Build and evidence

The old executable and raw guest run directory were unavailable locally. The checked-in [recipe](../../tools/build_helios_git.sh) rebuilt the pinned artifact with its original options and no changes to Git or the recipe. The historical zlib fossil URL returned 404; the archive from the zlib site root passed the identical pinned SHA-256 check. Git and zlib archive hashes are in the recipe and the build log. The reproducible result is Git **2.56.1**, **4,429,976 bytes**, SHA-256 `1df52e733ac5a90d5040f053644c94a5b0d45991455c7368460aabf4a6e9bf6d`, matching the historical report. It is a stripped, static x86-64 ET_EXEC with the Helios stamp, built with musl-gcc and static zlib 1.4. It uses Git's bundled hash and regex implementations; curl, OpenSSL, Expat, gettext, iconv, PCRE2, scripting and fsmonitor were omitted. Packaging still seeds `/bin/git` via the `helios-git` feature.

Built the current working tree at HEAD `057ac15604b09bdc1e8780875e6b6fdf66665d1d` with `cargo build --locked --release -p sunlight-kernel --features helios-git`. The build script built the ordinary embedded VFS with the Git seed. Both IPC experiments were disabled. Byte comparison located the Git ELF inside the freshly built VFS and that exact VFS inside the kernel ELF. The extracted ISO kernel matched the built ELF. See the [ledger](helios-git-post-vfs-baseline-results.json) for hashes. The qualification used QEMU 11.1.3/KVM, two vCPUs, 4 GiB, no NIC or disk, and the ordinary authenticated root TTY.

Raw serial, screenshots, replay, and build logs are under `target/helios-git-post-vfs/`. Run 1 timed out waiting for a child-exit marker because spawn failed. Run 2 reproduced the failure and showed that Native `ls` on the file itself is an unsuitable file-presence probe. Run 3 verified the file with Native `stat` and exercised all four initial invocations. Runs 2 and 3 issued guest `shutdown` and logged the ACPI S5 write; the harness terminated QEMU afterward, so host-observed shutdown completion is PARTIAL.

## Qualification matrix

| Exact invocation | Verdict | Guest result |
| --- | --- | --- |
| `/bin/git --version` | FAIL | Spawn rejected; no Git child or child exit status. |
| `/bin/git --no-pager help -a` | FAIL | Spawn rejected; no Git child or child exit status. |
| `/bin/git -c init.defaultBranch=main init /tmp/gbase` | FAIL | Spawn rejected; no Git child or child exit status. |
| `/bin/git --no-pager -C /tmp/gbase status --porcelain` | FAIL | Spawn rejected; no Git child or child exit status. |
| `stat /bin/git` | PASS | Exit 0; regular file, 4,429,976 bytes, mode 0755, uid/gid 0. |
| `ls -a /tmp/gbase` | FAIL | Exit 1; Native ls reported it could not access the repository path. |
| `stat /tmp` | PASS | Exit 0; directory, mode 1777. |
| `mkdir /tmp/native-check` | PASS | Exit 0. |
| `ls -a /tmp/native-check` | PASS | Exit 0 and no entries on this newly created directory. |

The ledger enumerates each remaining command as NOT_RUN. Configuration, file creation and readback, index and working-tree diffs, both commits, log, show, branch, switch, HEAD and index identity checks, and fsck all depend on successful launch and initialization. Repository and object verification is BLOCKED: Git produced zero commits, tracked files, or verified object IDs. The FAT comparison, closed-image integrity check and timing baseline are NOT_RUN. There were zero completed Git commands to time.

## First blocker

For all four invocations, the serial log recorded `[EXEC] authenticated source acquisition failed: /bin/git`, and the screen showed `sshl: cannot execute /bin/git`. Git produced no stdout or stderr because no Git child started. The interactive path did not emit a numeric status for the shell diagnostic.

The first demonstrated failing OS operation is authenticated executable source acquisition. The kernel requests [`OPEN_EXECUTABLE`](../../kernel/src/ipc/vfs_registration/executable.rs#L103) and [collapses acquisition errors](../../kernel/src/arch/x86_64/syscall_executable.rs#L141) before returning the generic launch diagnostic. On the ordinary embedded service's source path, [the executable open checks Downloads scope](../../services/vfs_server/src/directory.rs#L370) before opening the file or allocating a snapshot. [That scope check rejects paths outside Downloads](../../sunlight-fs/src/vfs/anchored.rs#L234). This identifies the earliest source-level rejection for `/bin/git`; the exact reply errno was not separately captured in this release guest. Independently, the artifact exceeds the [3 MiB wire limit](../../ipc/src/vfs_rpc/file_transport.rs#L150) by 1,284,248 bytes. [Snapshot allocation](../../services/vfs_server/src/open/snapshot.rs#L31) would reject that size if reached. No path relocation or policy change was used.

This is a pre-execution VFS boundary, so the run establishes nothing new about Git configuration, locks, rename, permissions within the repository, timestamps, mmap, synchronization, or helper execution. The existing Linux fork limitation remains: fork routes to the fail-closed gate and vfork returns ENOSYS; thread clone and exec do not provide fork semantics. Network, SSH, credential helpers and remote operations were NOT_RUN. UP retirement, IPC accounting and general storage latency remain separate.

Both unchanged ownership guards passed before and after with zero findings: `python3 tools/audit_vfs_cutover.py --check` and `python3 tools/audit_vfs_cutover.py --no-growth`. Runtime source and ABI were unchanged. No SunlightOS commit or push was made.
