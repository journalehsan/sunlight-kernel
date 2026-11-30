# HELIOS-GIT-08: persistent storage semantics

**PARTIAL.** The ordinary UID-scoped FAT workspace supports generic I/O,
timestamp updates and file synchronization. Unchanged Git 2.56.1 reaches
its configuration lock on FAT and exits 128 at the protected-state chmod
check. See the [results ledger](helios-git-persistent-storage-semantics-results.json).
The earlier [/mnt failure](helios-git-persistent-repository.md) and
[tmpfs qualification](helios-git-working-tree-consistency.md) remain separate.

## Workspace authorization

HELIOS-GIT-07 observed Linux `mkdir("/mnt/git-repo", 0777) == -EROFS`.
Both syscall personalities route namespace mutations through the authenticated
Ring-3 request path. [`mkdir_beneath`](../../sunlight-fs/src/vfs/anchored.rs#L131)
checks the resolved parent and calls [`authorize_write`](../../services/vfs_server/src/directory.rs#L500)
before invoking the backend. [`user_decision`](../../sunlight-fs/src/policy.rs#L173)
classifies `/mnt` as outside ordinary write scopes and returns
`DeniedImmutableRoot / ReadOnlyFilesystem`. The service maps this to Linux
errno 30. The writable block lease and existing FAT mkdir implementation
are downstream of this decision. The StorageAdmin exception is limited to
runtime attachments and is granted to embedded StorageCtl, not to an
ordinary authenticated shell or its Git child. The separate mode checks
on an existing nontruncating open explain why HELIOS-GIT-07 could edit an
existing fixture even though it could not create a path or truncate it.

The existing authorized workspace is `/state/users/<uid>` on the protected
state attachment, using `/state/users/0` for the ordinary authenticated root
session on a disposable trusted-state fixture. The service checks the
canonical numeric UID and synthesizes private 0700 directories and 0600
files below the UID directory. It continues to protect the shared state,
KV paths, mount root and boot. No mount permission, administrative bypass,
migration gate, executable limit, or application privilege changed.

## Guest qualification and remaining blocker

On one vCPU with TCG, the authenticated Native and Helios probes each
created a directory and an exclusive lock file, rejected a second exclusive
open, wrote, truncated, synced, compared pathname and descriptor times, and
renamed the file. The rename preserved the file's time; lock creation and
removal updated the parent. Native listing observed both final names. The
Helios probe returned success for both file sync calls and checked EBADF
on invalid descriptors. The ordinary protected state and auxiliary
withdrawal checks, KV, shared namespace and Btop also passed. Protected
`/state` was settled during shutdown; live withdrawal of that mount
was not attempted.

The reboot used a byte-for-byte copy of the first closed state image.
Both final files still read exactly `new\n`. Independent extraction
from each closed image measured the same mtimes before and after reboot:
1796076048000000000 ns for the Native file and 1796076058000000000 ns
for the Helios file. Read-only `fsck.fat` passed on both volumes after
each shutdown. Both shutdown inventories reported zero descriptions,
references or unresolved device obligations before ACPI S5, with
40960 bytes of DMA retained and zero reclaimed. The replay wrapper's
single-record KV assertion failed because it had appended a second
identical put. Independent closed-image parsing confirmed both records
and the empty broker log. The harness now reads the existing record on
replay; that harness adjustment has not been rerun.

The Git executable matched the expected SHA-256 in the guest. Init
created the repository directory, `.git` and the initial config, then
exited 128: `chmod on /state/users/0/g8/.git/config.lock failed: Permission denied`.
Git 2.56.1 rewrites an existing config through a lock and tries to copy
the prior file's mode to that lock before publishing it. The Ring-3
[`CHMOD` policy](../../services/vfs_server/src/directory.rs#L258)
rejects every trusted-state path before the backend receives the request.
The closed FAT image has the initial config with only
`repositoryformatversion = 0`. The Git settings, index, commits, same-size
Git comparisons, branch switching, Git recovery and host strict fsck were
not reached. No Git configuration was applied.

The existing [runtime mount policy](../../sunlight-fs/src/vfs.rs#L1334)
limits unprotected mount targets to `/mnt` and its descendants, where
ordinary callers still lack namespace mutation authorization. The next
policy decision is whether to authorize a specific disposable mounted
workspace to a caller UID with defined fixed-mode chmod semantics, or to
permit appropriately scoped mode operations on another user-owned
persistent backend. Neither the trusted-state chmod denial nor the
auxiliary mount rules were relaxed here.

## FAT metadata and synchronization

The FAT short entry holds the last-write date and time in bytes 22–25.
Previously the create path left them zero, the write/truncate path only
updated the start cluster and size, and the stat adapter supplied zero
even for externally populated entries. The Ring-3 FAT attachment now
supplies the existing UTC realtime clock. FAT encodes the last-write
field at two-second resolution, decodes that field for both pathname stat
and authenticated descriptor stat, touches the containing directory on
supported namespace mutations, and preserves the moved object's last-write
field on rename. The volume root has no short entry. FAT has no POSIX
status-change timestamp; ctime remains zero. Invalid or absent clock
samples leave previous timestamps intact where available. Existing disk
barriers and the rename publication sequence remain in use.

Equal-size writes in one FAT bucket can have equal size and mtime. Across
buckets the real mtime changes. The host FAT test verifies both cases as
well as truncation, parent updates, rename preservation and remount.
This does not establish that Git will rehash every same-bucket edit.
The guest workload uses no stat relaxation. The planned local settings
are `core.filemode=false` for synthetic mode bits and
`core.ignorecase=true` for FAT case folding.

Linux `fsync` and `fdatasync` share the authenticated Native FileSync
operation. They use the open description's token, service authority and
write right. The Ring-3 service validates the description again and
acknowledges after the selected FAT backend confirms its device barrier.
`fdatasync` uses the same full barrier; no weaker data-only backend
primitive exists. The supported contract is a writable file description.
A read-only or invalid descriptor is rejected. `syncfs` remains unavailable:
FileSync does not authorize a filesystem sync from any descriptor on that
mount, and the privileged withdrawal/shutdown settlement contract does not
provide that ordinary operation. No unconditional success is returned.
Orderly settlement would not establish crash durability.

## Reproduction

```sh
SUNLIGHT_TRUST_LEGACY_STATE=1 cargo build --offline --locked --release \
  -p sunlight-kernel --features helios-git,native_document_viewer
python3 tools/test_helios_persistent_storage.py \
  target/x86_64-unknown-none/release/sunlight-kernel \
  target/helios-git-08/fresh target/helios-git-02/native-hash
```

The harness tests Native and Helios file operations before Git. It records
the executable SHA-256 and version, shell exits, commit IDs, closed FAT
checks and host strict Git fsck when reached. Add `--tcg` to reproduce
the passing generic runs. A second boot uses a byte
copy of the first closed state image so the original evidence remains
intact. Use `--replay-state-from FIRST_BOOT_DIR` to replay generic data
when Git init failed. Guest full Git fsck is separately blocked on Linux
fork. SMP, network Git and a fresh tmpfs Git run were not attempted.

The evidence is under `target/helios-git-08`. The untrusted build
(`attempt1`) did not admit persistent KV. Attempts 2 and 4 hit the
historically observed storage settlement panic before login; attempt 3
hit the same panic during the shared workload. `attempt5-tcg` qualified
Native and orderly shutdown but its first Helios probe exhausted the
clock wait; the bounded polling probe in `attempt6-tcg` passed.
Both ownership guards returned zero before and after. All 21 descriptor
tests, three release variants, the no-default-features check, focused FAT,
filesystem, ABI, IPC, configured VFS and registration/lifecycle suites
passed. The initial VFS host runs omitted fixture features and had one
boot-root fixture failure; the configured service suite passed all 104.
