# HELIOS-GIT-03: tmpfs chmod and Git initialization

**PARTIAL.** Pathname chmod passes. Git now publishes its configuration, including
`filemode = true`. Init still exits 1 before publishing HEAD. The first fatal
operation in the instrumented replay is Linux **writev (20), fd 3, EIO (5)** while
flushing the HEAD lock stream. Git then attempts **unlink (87), EIO (5)** and
leaves an empty lock. The earlier symlink capability probe (88, ENOSYS) is
nonfatal: Git records `symlinks = false` and continues.

The [results ledger](helios-git-permissions-init-results.json) records the ordinary
commands, exits, tests and evidence locations. Both ordinary runs used a fresh
tmpfs, the authenticated root TTY, one vCPU, KVM, two disposable FAT volumes
and no NIC. The Native guest digest of the 4,429,976-byte Git 2.56.1 ELF was
`1df52e733ac5a90d5040f053644c94a5b0d45991455c7368460aabf4a6e9bf6d`.

| Ordinary command | Exit | Observation |
| --- | ---: | --- |
| `/bin/git --version` | 0 | PASS: git version 2.56.1 |
| `/bin/git init /tmp/gbase` | 1 | FAIL: “couldn't close 'HEAD.lock'”; cleanup warns it cannot unlink the lock (I/O error). |
| `/bin/git --no-pager -C /tmp/gbase status --porcelain` | 128 | FAIL: not a Git repository. |
| Native ls, cat and stat | mixed, as expected | PASS: config and refs exist; config.lock, HEAD and objects are absent; HEAD.lock is a zero-byte regular file, mode 0666. |

The TTY serial preview cuts off during Git's branch-name advice. The ordinary
failure screenshot shows the final diagnostic. In the separate direct trace,
PID 39 receives EIO from writev, then unlink, and exits 1. Git's files backend
uses a buffered stream for the symbolic-ref text and closes it before publication.
The trace identifies a failed write during that flush; it does not establish a
failed close(2) or a particular storage-device fault. Local author configuration,
working-tree creation, add and staged status were **BLOCKED / NOT_RUN**.

## Permission contract

Linux 90 and Native 67 use the same copied namespace mutation. The kernel supplies
the caller's identity, credentials, retained directory generation and registration
receipt. Replay matches the operation, path and mode. The VFS service resolves
the target under its retained root/cwd and holds the filesystem lock through
search, mutation policy, owner check and tmpfs metadata update. An owner may
change a mode even if the old file has no write bit. Root may act for another
owner subject to path policy. A non-root owner outside the file's group cannot
set its setgid bit. Type, uid, gid and open-file identity are preserved.
Protected boot, service-private paths and trusted state remain restricted.
There is no new descriptor or executable-acquisition state.

Hosted tests check root-relative and cwd-relative paths, traversal, a trailing
slash, missing files, owner denial, read-only boot, open-handle stat, and exact
completion consumption after success and failure. Guest probes check file and
directory modes, Linux stat/fstat, ENOENT, ENOTDIR and EROFS. A separate Native
process changes the file mode to 0644, drops uid and cannot change it again;
Native stat independently reads 0644. Tmpfs has no symbolic-link object type:
symlink returns ENOSYS, chmod of the absent link returns ENOENT. No successful
symlink traversal is claimed. Linux fchmod retains its existing descriptor
behavior (EBADF for absent, EINVAL for present); fchmodat remains untranslated.

FAT synthesizes modes on stat (normally 0755, with path-derived ownership and
private modes on trusted user storage). Its chmod backend returns Unsupported.
An ordinary guest chmod of the auxiliary fixture is denied earlier by namespace
policy with EROFS. No mode bits are written to FAT. The first probe expected
EOPNOTSUPP there and failed; the trace captured the policy result and the final
probe asserts that exact errno.

## Reproduction and regression evidence

Build the ordinary kernel with `SUNLIGHT_TRUST_LEGACY_STATE=1 cargo build
--release -p sunlight-kernel --features helios-git,native_document_viewer`.
Run `python3 tools/test_helios_git_permissions.py KERNEL FRESH_OUTPUT NATIVE_HASH`
using the Native SHA-256 utility from HELIOS-GIT-02. The harness records application
failures and continues independent regressions; inspect command exits to assess
Git. Logs, screenshots, kernels and closed volumes are in `target/helios-git-03/`.
The explanatory kernel trace is absent from the ordinary build and source patch.
The separate redirected diagnostic failed in the shell before init and supplies
no Git evidence. The historical HELIOS-GIT-02 evidence is unchanged.

Both ownership guards, three release builds, no-default-features, hosted
filesystem, ABI, registration/lifecycle and parallel descriptor checks passed.
The ordinary guest retained the existing 4,429,976-byte snapshot and matching
loader capacity. Persistent KV, the shared Native/Helios FAT workload, Btop and
ACPI S5 passed. Before shutdown VFS reported zero descriptions and references;
both parents had no outstanding work and retained 20,480 DMA bytes each, zero
reclaimed. Offline fsck and independent payload readbacks verify the closed FAT
images. The tmpfs repository evidence necessarily comes from the live guest.
