# HELIOS-GIT-09: Ordinary persistent user workspace

**BLOCKED.** No current mount policy assigns an unprotected persistent
workspace to an ordinary user. Ordinary Git init under `/mnt` fails before
creating a directory; the existing user area on `/state` retains its trusted
metadata policy. See the [results ledger](helios-git-user-workspace-results.json).

## Workspace authorization

[`fstab`](../../sunlight-fs/src/fstab.rs) admits GPT FAT mounts under `/mnt`
with `defaults` or `rw` and optional `nofail`.
[`storagectl`](../../sunlight-utils/src/bin/storagectl.rs) resolves the
configured PARTUUID and uses the authenticated mount transaction. The Ring-3
service owns the committed namespace. Neither fstab nor that transaction assigns
access to a user. A writable device lease authorizes the filesystem service to
write the volume. It does not grant ordinary callers namespace mutations.
[`authorize_write`](../../services/vfs_server/src/directory.rs) consults the
ordinary path policy and has a separate StorageAdmin exception for unprotected
runtime mounts. The login shell and Git child do not receive StorageAdmin.
Native and Helios use the same authenticated service path.

The same mount already permits some writes to existing files through mode
checks: the ordinary UID 0 diagnostic can open an existing file with
`O_RDWR`, while creation, truncation, rename, unlink, and pathname chmod are
denied. This is not a coherent exclusive user grant. Extending only the
mkdir or create policy would leave write admission inconsistent. The existing
`/state/users/<uid>` scope is specific to trusted state and does not transfer
to another mount. Its chmod denial remains in force even for a request that
matches the effective mode.

The required decision is to define an **opt-in, single-UID grant for a dedicated
unprotected FAT mount**, using the existing authenticated administrative mount
path. A narrow design is to allow the trusted boot configuration to bind the
device PARTUUID, existing mount target and numeric UID, then publish the grant
with that mount incarnation in Ring 3. A path name or on-disk label cannot
confer it; an ordinary mount at the same path receives no grant. Withdraw the
grant with the mount and fail closed on an invalid grant or device mismatch.
Keep mount management administrative and leave protected mounts unchanged.

For a private workspace, use the assigned UID and fixed file/directory modes
(for example 0600/0700), and require matching authenticated ownership below
the mount root. The explicit grant must also cover nontruncating writable
opens and resist UID 0's generic mode-check bypass for an ordinary session
outside the assigned scope. Review lookup, directory traversal, rename on both
sides, and write-capable descriptions before publishing this policy. Native and
Helios should see the same effective metadata and receive the same decisions.
The grant needs a nonzero UID and neighboring UID test as well as the ordinary
UID 0 regression. This design is a prerequisite, not a policy enabled by this
milestone.

## FAT permissions

The Native and Helios probes agreed on pathname stat and descriptor stat for
the auxiliary FAT file: regular file mode `0100755`; the mount root reported
directory mode `040755`. The modes and UID/GID 0 are synthesized by
[`FatFs`](../../sunlight-fs/src/vfs.rs); create mode is ignored on the
auxiliary mount. The separate trusted-state projection yields 0600/0700
below a canonical numeric UID. No POSIX permission bits, ownership, or
set-ID bits are stored in FAT. The short entry has a coarse read-only
attribute (`0x01`), which the current SunlightOS FAT adapter does not expose
as effective mode or modify via chmod.

| Request | Existing behavior and proposed contract |
| --- | --- |
| Unauthorized metadata change | Resolve and authorize first. On trusted state even a mode match returns `EACCES`; ordinary `/mnt` mutation currently returns `EROFS`. Preserve both denials. |
| Authorized supported permission change | There is no FAT chmod transition today. For a future read-only attribute mapping, success requires updating the real attribute and making Native/Helios stat and writable open agree. Until that mapping and enforcement exist, the transition is unsupported. |
| Authorized request matching effective mode | On an opted-in fixed-mode mount, compare all permission and special bits (`07777`) after authorization. Exact equality can return success without writing anything. The current FAT backend returns `Unsupported` even for a match; this proposal does not change trusted state. |
| Authorized request FAT cannot represent | Return `Unsupported` (`EOPNOTSUPP` through Helios), preserving effective mode and on-disk attributes. Examples include a request to toggle only the owner execute bit or to set a set-ID bit. |

Git's source first toggles the owner execute bit on the existing
`.git/config` to probe filemode support. Failure of that probe is expected on a
fixed-mode mount. Git then copies the existing config's mode, masked with
`07777`, to `.git/config.lock` before writing the new config. Failure of this
second chmod is fatal. The guest trace caught both Linux syscall 90 requests
in the unchanged executable and recorded the signed returns:

```text
chmod("/state/users/0/g9/.git/config",      0100700) = -13
chmod("/state/users/0/g9/.git/config.lock",    0600) = -13
```

The first request includes the file type in the raw syscall argument;
the kernel forwards only `07777`. The second already matches the trusted
file's effective permission mode, but fails at the trusted-state policy
before FAT is consulted. Git exits 128 and reports that it could not set
`core.filemode` to `false`.

`core.filemode=false` ignores executable-bit
differences in the worktree. It does not bypass the config-lock chmod and
does not improve timestamp resolution. The unchanged binary confirmed the
setting's effect in a disposable host repo: an execute-only edit appeared
with `true` and disappeared with `false`; a same-size content edit still
appeared with `false`. That host observation does not qualify Git's FAT
same-bucket detection. `core.ignorecase` helps Git reconcile case-insensitive
lookup and is separate from chmod; no persistent Git config was published.

## Scope of qualification

The ordinary workspace workflow, same-bucket and cross-bucket Git edit
detection, staging, commits, branch switching, object verification, and
reboot recovery require the workspace grant and remain blocked. There was
no persistent Git repository on the ordinary volume for host
`git fsck --full --strict`. FAT integrity and orderly settlement for a
diagnostic guest are separate from repository recovery and crash durability.

The successful diagnostic run (`attempt3`) passed authenticated login,
persistent KV and exact closed-image KV readback, the shared Native and
Helios namespace workload, and actual Btop execution before and after
auxiliary withdrawal. It observed `/state` as protected and reproduced its
chmod denial. The independent protected boot write gate was not rerun.
Shutdown confirmed zero VFS descriptions, references, and unresolved
device obligations before ACPI S5; 40960 DMA bytes were retained, zero
reclaimed. Both closed images passed read-only `fsck.fat`; the state
check reported an uninitialized free-cluster summary. Independent
inspection found no `/mnt/g9` on the auxiliary image, and the trusted
state image held only the initial `repositoryformatversion = 0`
configuration in the partial repository.

Both unchanged ownership guards returned zero findings before and after
the run. The completed timestamp and file synchronization work from
[HELIOS-GIT-08](helios-git-persistent-storage-semantics.md) and the
[tmpfs Git qualification](helios-git-working-tree-consistency.md) were
carried forward. There were no runtime changes, so the conditional
focused, descriptor, release build and no-default-features matrix was
not rerun.

Run the diagnostic against the recorded trusted-state release:

```sh
python3 tools/test_helios_git_user_workspace.py \
  target/helios-git-08/release-trusted.elf \
  target/helios-git-09/fresh \
  target/helios-git-02/native-hash
```

The harness uses a fresh single-vCPU TCG guest, checks the Git hash and
version in the authenticated session, and uses read-only breakpoint
observations at the unchanged executable's chmod wrapper. The breakpoint
addresses are specific to the recorded SHA-256. The attempt logs and closed
image evidence live under `target/helios-git-09/`.
