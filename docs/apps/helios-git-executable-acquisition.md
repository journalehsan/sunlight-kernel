# HELIOS-GIT-02: executable acquisition and Git startup

The authenticated root TTY at one vCPU launched the unchanged Git 2.56.1 ELF. The Native guest digest of `/bin/git` was `1df52e733ac5a90d5040f053644c94a5b0d45991455c7368460aabf4a6e9bf6d`. See the [command and validation ledger](helios-git-executable-acquisition-results.json) and the [previous pre-publication failure](helios-git-post-vfs-baseline.md).

## Acquisition contract

The coordinated kernel already sends mutable executable OPEN to the namespace service. VFS used to apply the Downloads migration gate based on two build features even for a caller with an ordinary authenticated root. Removing that condition leaves confinement for retained Downloads directories and descriptor anchors in place. The service still checks the receipt, resolved path, protected stores, caller credentials, read permission, executable mode and execute permission on the opened handle. It copies that handle once under the namespace lock and retains the resulting snapshot through the copied PREAD channel. The existing kernel loader revalidates the caller before publication. Immutable bootstrap selection, the five-second per-request deadline, cancellation, and the kernel region ledger have not changed.

## Measured working set

For the actual 4,429,976-byte executable, guest serial recorded a successful VFS mmap of 0x439898 bytes and a loader capacity of exactly 4,429,976 bytes. One service mapping takes 1,082 pages (4,431,872 bytes); it is separate from the fixed 256 KiB VFS heap. The two measured payloads overlap by design: 8,859,952 bytes of payload, or 8,861,848 bytes counting service page rounding and the requested loader capacity. The shared limit is 1,082 pages per copy, the smallest page ceiling that admits this ELF. One snapshot slot and one loader slot bound aggregate payload to 8,863,744 bytes. These figures exclude transport frames, allocator overhead, the original file, and the loaded process image. Whole-system peak RSS and allocator fragmentation were not measured.

The first size above the ceiling (4,431,873 bytes) produced an authenticated OPEN reply with errno 12 and no process publication. Subsequent acquisition of the unchanged Git bytes from FAT succeeded. The service mmap, loader reserve and authenticated description retain their existing fallible allocation and cleanup paths. Larger executables would need a separate proposal for streaming or page sharing, with its own consistency, revocation, accounting and loader evidence.

## Runtime evidence

All runs used disposable filesystems at one vCPU. The first release reached Git and returned a real exit 128 for all four commands: Git's startup read-access probe for `/etc/gitconfig` received EIO. Helios formerly returned EIO for every ordinary path in this shim. The service now evaluates existence, read and execute probes through authenticated retained-path resolution; the replay compares both mode and pathname. Write-access probes and broader POSIX compatibility are outside this change. No Git configuration or environment overrides suppress the probe.

The initial access replay lost the read flag in its restart record; its evidence is retained separately. On the corrected replay, version and help exited zero. Init's first chdir returned ENOENT; it created the work-tree directory and the next authenticated chdir committed with errno 0. Native ls could see the empty directory. The historical split between mkdir and chdir did not recur. The next failure was Git's executable/search-access check on that work tree, identified from its exit 128 diagnostic and the pinned init-db source. The final replay includes the service-side execute check.

Raw logs, guest ISO provenance, executable probes, guest serial, closed FAT images and independent readbacks are under `target/helios-git-02/`. The original HELIOS-GIT-01 and VFS-C2K7F/C2K8C5 evidence is unchanged. UP retirement, broader storage performance, fork and network Git are separate gates.

**Final verdict: PARTIAL.** After the search-access check passed, Git reported EAGAIN opening the new repository configuration. Service OPEN already returned Linux errno; the Linux wrapper translated ENOENT a second time as Native EAGAIN. With that conversion removed, the unchanged Git created the work tree and its `.git` directory, read configuration data and reached Linux syscall 90. Serial recorded the unsupported syscall and Git identified the fatal operation: chmod of `/tmp/gbase/.git/config.lock` to 0666, ENOSYS. The legacy VFS message is not an authenticated pathname mutation for this caller. No mode change was simulated.

| Command | Exit | Final evidence |
| --- | ---: | --- |
| `git --version` | 0 | PASS: git version 2.56.1 |
| `git --no-pager help -a` | 0 | PASS: captured command list starts with Main Porcelain Commands; TTY preview is truncated. |
| `git init /tmp/gbase` | 128 | FAIL: cannot chmod config.lock; cannot set core.filemode. |
| `git --no-pager -C /tmp/gbase status --porcelain` | 128 | FAIL: not a Git repository. |

Native ls and stat confirmed `.git/`; Native cat could not open HEAD. An independent Linux mkdir/chdir probe exited zero and Native stat saw its directory. Complete repository creation is BLOCKED. The release and ownership checks, including all 21 parallel descriptor tests, passed. The extra all-libc run was stopped after two unrelated secret-store tests stalled; the focused allocator/directory suite passed.
