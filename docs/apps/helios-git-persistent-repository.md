# HELIOS-GIT-07: persistent Git repository qualification

**BLOCKED.** Unchanged Git 2.56.1 could read the auxiliary FAT attachment
and execute from the ordinary authenticated session, but could not create
`/mnt/git-repo`. The failure is at the existing namespace authorization
boundary. No repository, lock file, index, ref, or commit was created.
The [results ledger](helios-git-persistent-repository-results.json) separates
the admission failure, FAT observations, and unrun repository gates.

## Where Git stops

On one vCPU, `/bin/git init -b main /mnt/git-repo` exited **128** with
`fatal: cannot mkdir /mnt/git-repo: Read-only file system`. The preceding
authenticated service chdir returned `ENOENT` for the missing path.
An independent Helios probe issued Linux syscall 83, `mkdir("/mnt/git-repo",
0777)`, and observed **−30 (`EROFS`)**. Exclusive creation of
`/mnt/check.lock` also returned −30. The original filesystem error on
this authorization path is `FsError::ReadOnlyFilesystem`, from
[`user_decision`](../../sunlight-fs/src/policy.rs#L157), which classifies
the path as outside the ordinary user's write scopes. The
[`mkdir_beneath`](../../sunlight-fs/src/vfs/anchored.rs#L131) authorization
callback runs before calling the FAT backend. The error reaches Helios
through the [service errno mapping](../../services/vfs_server/src/runtime.rs#L992).

The physical VirtIO image admits writes and the Ring-3 service owns the
unprotected mount. Mount publication and namespace write authorization
are separate. The [Ring-3 authorization path](../../services/vfs_server/src/directory.rs#L500)
allows the mounted runtime exception with explicit StorageAdmin.
The [kernel spawn policy](../../kernel/src/arch/x86_64/syscall.rs#L4769)
grants it to embedded `storagectl` for root; the authenticated root
shell and its Git child do not receive it. Unmounting and remounting via
StorageCtl does not grant it to Git. Existing writable, nontruncating file
opens follow a [separate mode check](../../sunlight-fs/src/vfs/anchored.rs#L418);
the probe successfully opened an existing file with `O_RDWR`, but creation
and `O_TRUNC` were denied. This is not a physically read-only volume.

## Compatibility matrix

| Operation | Result | Evidence and limit |
| --- | --- | --- |
| Ordinary mount, authentication, Git identity | PASS | Ordinary trusted-state release on 1 vCPU; verified embedded VFS and Git bytes, plus guest Git SHA-256 and version. |
| Git init | FAIL | Exit 128, `mkdir` −30 at the existing authorization boundary. No repository on the independently read image. |
| Git configuration, staging, status, diffs, commits, log, show, ref and index checks, branch switching | BLOCKED | No repository. No config was applied. For a future authorized run, `core.filemode=false` would ignore synthetic execute bits and `core.ignorecase=true` would reflect FAT lookup. No stat relaxation or sync override was used. |
| File and directory permissions | PASS (observed contract) | Native and Helios reported regular file `0100755` and directory `0040755`. FAT uses synthetic UID/GID 0, 0755 and link counts 1/2 by type. It ignores create modes; the trusted `/state` private subtree has a separate synthesized 0600/0700 policy. |
| chmod and ownership changes | BLOCKED | Linux pathname chmod on the auxiliary fixture returned −30 before backend dispatch. FAT itself returns `Unsupported` from chmod/chown; no mode or ownership bits persisted. Helios fchmod has separate descriptor behavior and was not requalified. |
| Exclusive locks and removal | BLOCKED | `O_CREAT|O_EXCL` and unlink returned −30. FAT backend supports exclusive create (`AlreadyExists` on collision) and removal subject to authorization and lifetime checks; no successful Git lock lifecycle was observed. |
| Atomic rename | BLOCKED for this caller | Helios rename returned −30. After authorization, the Ring-3 namespace lock serializes FAT rename; publication flushes the new entry before retiring the old one. The multi-write disk sequence is not a crash-atomic transaction. Open destinations can return `Busy`; directory moves and cross-mount renames have additional restrictions. |
| Persistent timestamps | PARTIAL | FAT last-write time has two-second granularity. The closed entries preserve distinct seeded times. Both Native and Helios stat/fstat report zero mtime and ctime. Three same-size in-place writes spanned two consecutive FAT time buckets; the final bytes persisted and the on-disk last-write field did not advance. |
| Inode identity | PARTIAL | FAT attachment IDs are interned from the directory entry locator for the lifetime of the mount, with retirement on removal or replacement. They are not persistent inode numbers. Helios pathname stat reports the service object ID while fstat reports a description token; they differed for the same file. Native timed stat has no inode field. |
| Same-size and different-size Git change detection on FAT | BLOCKED | No repository or index. The scratch-file edit verifies FAT stat and write behavior independently of Git. |
| Native/Helios sync | PARTIAL | Native FileSync supports authenticated write-capable service FDs and delegates to the FAT device barrier; on the probe's read-only FD it returned Native −5 (`ERR_EBADF`). Native DirSync on `/mnt` returned −9 (`ERR_EIO`); the syscall does not dispatch to the backend. Helios fsync, fdatasync and syncfs each returned Linux −38 (`ENOSYS`). |
| Orderly FAT shutdown and closed-image integrity | PASS (fixture only) | Guarded boot, authenticated shell, zero outstanding VFS descriptions/references and confirmed settlement before S5. Both closed volumes passed read-only `fsck.fat`. |
| Repository recovery, fourth commit, host strict Git fsck | BLOCKED | There was no guest repository to recover or verify. Closed FAT integrity is a separate gate. |
| Guest full Git fsck | BLOCKED | HELIOS-GIT-06 established that full guest fsck needs Linux fork. It was not repeated on FAT. |
| Crash durability, 2/4 vCPU repository replay, network Git | NOT_RUN | Repository admission failed on 1 vCPU. Orderly storage settlement does not qualify crash durability. |

The [FAT stat adapter](../../sunlight-fs/src/vfs.rs#L665) supplies zero times
directly; Native and Helios are passing those values through. The
[`create_link` and write path](../../sunlight-fat/src/fat/write.rs#L348)
do not maintain the FAT last-write fields. Disk granularity therefore does
not explain why two different on-disk times both read as zero. Likewise,
the [pathname stat record](../../kernel/src/ipc/vfs_registration/stat.rs#L487)
and [fstat adapter](../../kernel/src/arch/x86_64/syscall.rs#L12650) explain
the observed inode mismatch without implying any difference in data.

The edit probe wrote three distinct 14-byte payloads in place. The first
two completed 30 ms apart in the same two-second bucket. The third
completed in the next bucket. Helios fstat still returned zero for mtime
and ctime after each write. The host recovered the exact final payload
`edit3 version\n` with the original FAT last-write date and time.

## Reproduction and evidence

Use the ordinary trusted-state release from HELIOS-GIT-06 and its Native
hash utility:

```sh
python3 tools/test_helios_git_persistent.py \
    target/helios-git-06/release-fixed.elf target/git-fat-fresh \
    target/helios-git-02/native-hash
```

The diagnostic harness preserves the first closed auxiliary image and
boots its byte-for-byte copy on the second run. Each boot uses an independent
`/state` fixture for its ordinary persistent KV and shared filesystem checks.
The auxiliary image contains only the diagnostic fixtures. No source runtime
code, storage policy, scheduler, or ABI was changed. The two historical
pre-login failures in HELIOS-GIT-04 remain recorded separately.
Both unchanged ownership guards reported zero findings before and after.
Persistent KV, the shared namespace workload, and Btop before and after
auxiliary withdrawal passed in both qualifying diagnostic boots. The
runtime-change regression matrix was not required; the existing tmpfs
qualification was not reopened.
Use `--edit-probe` for a separate boot with in-place writes to a disposable
fixture. Its first attempt failed before login with “write did not settle;
DMA remains pinned.” The next attempt exhausted the probe's clock wait
before any writes. Both attempts remain in the evidence directory.

The next prerequisite is a supported way to authorize creation and
namespace mutations for an ordinary caller on the disposable FAT mount.
That choice affects the existing FAT authorization contract. Separately,
the FAT last-write fields need to be exposed and maintained before testing
same-size Git edits with truthful timestamp semantics.
