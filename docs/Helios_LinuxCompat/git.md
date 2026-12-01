# Git through Helios

**Persistent qualification: PARTIAL.**
[HELIOS-GIT-11](../apps/helios-git-persistent-qualification.md) closes the
protected boot runner regression and reproduces the service-loss probe
failure. Full persistent workflow, SMP, and guest grant qualification
remain open. [Git.sunapp](../../Git.sunapp/README.md) packages the unchanged
executable separately from those storage qualification gates.

[HELIOS-GIT-10](../apps/helios-git-authorized-user-storage.md) adds an opt-in
private FAT attachment in the same Ring 3 VFS service used by Native
applications. The initial commit survived orderly shutdown and reboot on
one vCPU, with independent FAT and Git integrity checks. Persistent Git
on this private attachment does not change the protected storage policy
that blocked config-lock chmod in
[HELIOS-GIT-09](../apps/helios-git-user-workspace.md).

**Persistent FAT qualification:** [HELIOS-GIT-08](../apps/helios-git-persistent-storage-semantics.md)
uses the existing UID-scoped workspace under `/state/users` and adds real
FAT modification times plus Helios file synchronization for writable
descriptors. The [HELIOS-GIT-07](../apps/helios-git-persistent-repository.md)
`/mnt` authorization denial is unchanged. Generic FAT I/O passed;
persistent Git remains **BLOCKED** by the protected-state chmod denial
on `.git/config.lock` during init.

**Qualified local compatibility milestone:** [HELIOS-GIT-06](../apps/helios-git-working-tree-consistency.md).
The authoritative tmpfs carries mtime and ctime through Native and Helios
stat. Helios uses the existing VFS positioned read operation and no longer
deadlocks in status after switching. Unchanged Git detected same-size
edits and repeatedly switched between the expected clean branch states.
The reconstructed repository passed host strict fsck; guest full fsck
remains blocked on Linux fork.

**Local history milestone:** [HELIOS-GIT-05](../apps/helios-git-local-history.md).
Unchanged Git 2.56.1 created two commits on `main` and a third on
`feature` in ordinary authenticated tmpfs. Independent checks verified
the parent chain, objects, branch refs and index. Local qualification is
partial: the default full fsck subprocesses require Linux fork, and
the stat adapter's zero timestamps could hide edits that preserve file size.

**Previous milestone:** [HELIOS-GIT-04](../apps/helios-git-vectored-io.md).
Git 2.56.1 initializes a fresh tmpfs repository, reports a clean status,
accepts local author configuration, stages a deterministic file, and displays
its cached diff. Native filesystem observations confirm HEAD, config, refs,
objects, the index and lock cleanup. Network operations remain untested.

**Earlier milestone:** [HELIOS-GIT-03](../apps/helios-git-permissions-init.md)
qualifies pathname chmod on tmpfs. The unchanged Git publishes config with
`core.filemode = true` and creates `refs/`. Init exits 1 while flushing
`HEAD.lock`: Linux writev (20) on fd 3 returns EIO; cleanup unlink (87)
also returns EIO. Native utilities see the empty lock and no HEAD or objects.
Porcelain status exits 128; staging is blocked. See the
[earlier acquisition qualification](../apps/helios-git-executable-acquisition.md)
for version, help and executable memory bounds. The baseline below is historical.

This is an opt-in boot image port. The image exposes upstream Git as
`/bin/git` through the standard Linux ELF launch path. It adds no SunShell
dispatch rules or new grants. It is not yet a SunApp.

Build with `SUNLIGHT_HELIOS_GIT=1 bash tools/build.sh`. To build just the
payload, run `bash tools/build_helios_git.sh`. The script needs an x86-64
musl C toolchain, GNU make, binutils, curl and tar with xz support.

| Input | Upstream archive | SHA-256 |
| --- | --- | --- |
| Git 2.56.1 | https://www.kernel.org/pub/software/scm/git/git-2.56.1.tar.xz | `f0b0bf89264b9bd2e1c640363e7529643989da76281600473c50745cd34a607f` |
| zlib 1.4 | https://zlib.net/fossils/zlib-1.4.tar.xz | `4f11c512053d7bab8d9e9b89bde3575add3e4c50a383b42ef6cb837035fc5a7c` |

No upstream source patch is applied. The binary uses Git's C implementation,
bundled hash and regex code, musl and zlib. It omits curl, OpenSSL, Expat,
gettext, iconv, PCRE2, scripting tools and the built-in fsmonitor daemon.
The output is a stripped static x86-64 ELF executable (ET_EXEC), with no
interpreter or dynamic section. The build stamps it with the same HLNX01
marker used by Btop. The tested binary was built with musl 1.2.6 and had
SHA-256 `1df52e733ac5a90d5040f053644c94a5b0d45991455c7368460aabf4a6e9bf6d`.

Btop demonstrates both terminal bundle launch and native shell launch, but
does not exercise Git's worktree or child process lifecycle. Helios copies
argv and the exported environment into the Linux image. SunShell supplies
HOME and PATH; Git supports repository-local identity and normally uses
HOME/XDG_CONFIG_HOME for user configuration. The fixture uses repository-local
configuration, no pager, and paths under /tmp on a fresh diskless boot.
Git still expects a writable worktree, exclusive lockfile creation, rename
and unlink, same-directory temporary objects and usable metadata. Templates,
hooks, pagers, editors, filters and remote helpers can require separate files
or processes. This build ships only the executable; identity lookup without
explicit configuration and global config writes are unverified.

The first image with Git visible to the VFS server stopped at startup because
Git's standard descriptor sanitizer opens /dev/null read/write. The serial
trace recorded the immutable root denial. Helios now supplies a null device
descriptor with EOF reads and discarded writes, independent of filesystem
write policy. The next boot ran `git --version` with exit 0.

`git init /tmp/git-helios` still exits 128 after the directory creation step:
Git reports that it cannot change into the resulting directory. The Linux
mkdir shim mutates the kernel VFS; a caller with the inherited stat profile
uses the VFS service for chdir. The observed lookup failure is consistent
with that split. The service mounts a separate in-memory root from the same
boot seed. Its retained cwd and stat operations traverse that live mount;
they do not consult a cache of kernel directory entries. The successful
kernel mkdir therefore has nothing to invalidate in the service. The run4
trace shows an authenticated chdir completion with ENOENT; the later EAGAIN
cases instead failed request preparation.

`Vfs::mkdir_beneath` now provides a tested creation primitive for the
namespace owner: it resolves the parent under retained anchors, checks
search and write permission, checks write policy on the resolved path, and
inserts the directory before returning success. It is not wired to production
syscalls. Routing mkdir alone would strand subsequent open/create, rename,
unlink and directory enumeration on the kernel tree. Those operations need
to share the namespace owner before the routed profile can support this
workflow. The service's volatile root cannot reconstruct dynamic entries
from its boot seed after a restart.

Lock replacement, timestamps used for
index freshness, and durability on persistent filesystems remain unverified.
Git can fall back from hard links to rename or copy in some paths; that
fallback was not reached in the guest.

Run the test with
`python3 tools/test_helios_git.py target/sunlightos.iso target/git-helios/replay`.
Add `--accel kvm` where available. The harness uses the guest keyboard,
captures command output from the TTY serial trace, and attaches no writable
disk or NIC.

| Status | Guest coverage |
| --- | --- |
| PASS | Git version and normal process exit; shell fixture file creation and overwrite under /tmp/git-helios |
| FAIL | Init, repository identity configuration, add, commit, status, log, diff, branch and checkout exited 128; local clone could not find the source repository |
| BLOCKED | HTTPS requires a Git remote helper built with curl and a guest-visible CA bundle. SSH requires a compatible client and child launch. The current Linux fork/vfork policy rejects address space duplication; thread clone and exec of the current process do not replace it. |
| NOT_RUN | Fetch, pull, push, clone history, HTTPS handshake, SSH, credential prompting/helpers and persistent storage |

Helios provides socket, pipe, wait, signal and clock shims. The local run
verified normal TTY output and termination; it did not verify child pipe
behavior, interrupt cleanup, TCP or DNS. SunlightOS has native resolver and
TLS services, with trust roots managed through its certificate tooling.
There is no demonstrated bridge from Git's Linux TLS library to that trust
store, nor a validated Linux CA path for this image. Retain certificate
verification when adding HTTPS. Git's helper protocols and native credential
storage likewise have no integration in this port.
