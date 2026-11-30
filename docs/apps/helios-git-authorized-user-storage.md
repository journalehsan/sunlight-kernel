# HELIOS-GIT-10: Authorized persistent user data

This milestone adds a private FAT mount to the ordinary Ring-3 namespace.
It continues the [GIT-09 qualification](helios-git-user-workspace.md).
See the [results ledger](helios-git-authorized-user-storage-results.json)
for separate implementation, guest, and regression verdicts.

## Grant contract

The trusted boot RAMFS configuration can opt in with a line such as:

```fstab
PARTUUID=6b2415af-29be-4cc1-82f1-1429296fb041 /mnt/work fat32 rw,user-data=1001
```

Provision an empty, root-owned, non-writable-by-group-or-other directory
in the boot seed for the target. Use a dedicated GPT FAT partition; the
policy covers all data on that extent. The example is not a default
production mount. The private option requires explicit read/write access
and one canonical numeric UID; it is limited to children of `/mnt`.
Ordinary applications cannot edit the boot snapshot, supply a UID to
StorageCtl, or request mount management without the existing StorageAdmin
capability and root identity.

The kernel verifies the unique live PARTUUID against the selected
registry extent and exact target. A configured private source at another
target or another source at the configured target is rejected. The
authenticated prepare carries the UID separately from the manager's
credentials. The kernel rechecks the tuple when granting the device
lease, and the existing lease, caller incarnation, service epoch,
reservation revision, and target identity checks cover publication.
Ring 3 installs the owner together with the backend in one publication.
Withdrawal and shutdown use the existing close, flush and settlement
protocol. There is no separate grant to retain or replay. A new
attachment must pass admission again.

Both personalities use the same credential checks in the VFS service.
The assigned UID is required for lookup, traversal, and file or directory
admission; UID 0 and StorageAdmin do not override the private filesystem
check. A description admitted for that UID retains the existing
descriptor rights and lifetime rules. Non-granted mounts and protected
boot and trusted state retain their own policies.

## Permission semantics

| Object | Normal effective mode | With FAT read-only attribute |
| --- | --- | --- |
| Regular file | `0600` | `0400` |
| Directory | `0700` | `0500` |

The VFS reports the assigned UID as owner and uses the same numeric value
for the synthesized GID. The GID conveys no rights. Create modes cannot
change the projection. Files on a private mount have no execute bit.
Writable open, truncate, and backend mutations respect the FAT read-only
attribute; read-only directories reject namespace changes within them.

After lookup and write-policy authorization, pathname chmod compares all
the requested permission and special bits against the effective mode.
An exact match succeeds without writing the image. Other requests fail
with `EOPNOTSUPP` through Helios. There is no supported FAT chmod transition
in this adapter, including transitions that would set or clear the FAT
read-only attribute. Ownership changes and descriptor chmod retain their
existing contracts. This is a mount policy: the UID, GID and POSIX mode
bits are not persisted in FAT. The FAT read-only flag and FAT timestamps
are actual on-disk metadata.

## Qualification results

**PASS — private storage and initial Git commit, one vCPU.** Ordinary
Native and Helios programs created directories and files, enumerated the
results, read and wrote data, renamed and unlinked files, and checked
pathname or descriptor modes. The probes checked matched and unsupported
chmod, the FAT read-only attribute, Native fsync and Helios fsync and
fdatasync, and timestamps. The settled FAT images preserved file contents
and two-second modification timestamps. GPT validation and hashes of
sectors outside the extent were unchanged.

The authenticated Helios session verified the unchanged Git 2.56.1
SHA-256, then ran init, local author configuration, add, staged status
and diff, and created commit `cbb1a19870d8751b66afb7bc76668b9057610a85`
on `main`. The staged image was closed and copied for the commit phase
after the first staged diff exceeded the TTY capture limit. The replay
used `--no-color` to capture the complete patch. No local override of
`core.filemode` was needed: Git detected the mount behavior and set it
to `false` itself. Automatic post-commit maintenance reported that
fork is unavailable; the commit returned zero and the ref resolved.

| Observed Git pathname chmod | Requested mode | Effective permissions | Result |
| --- | --- | --- | --- |
| `.git/config` execute-bit probe | `0100700` raw, `0700` permissions | `0600` | `EOPNOTSUPP` |
| `.git/config.lock` during init and local config | `0600` (seven observed calls) | `0600` | Success |

The trace observed no additional pathname chmod during staging or the
commit. Rebooting a byte copy of the committed image gave the same HEAD,
`refs/heads/main`, author, index, working file and clean status. Host
`git fsck --full --strict` passed on the independently extracted
repository from both closed images. Before ACPI S5, each boot reached zero
VFS descriptions, references, active leases and unresolved obligations.
The two device parents retained 40,960 DMA bytes and reclaimed zero.
Persistent branch switching and same-size edits were deferred.

**PARTIAL — full regression and authorization matrix.** The host VFS
test rejected a neighboring UID and UID 0 on a mount granted to UID
1001. A second authenticated guest UID was not exercised. The guest
management tool rejected substituting `/mnt` for the configured target
and withdrew the exact live mount. The remount command had no matching
TTY completion; stale-incarnation rejection was verified at the host VFS
layer. Both ownership
guards, the coordinated host suites, all 21 descriptor tests, the three
release builds and the no-default-features check passed. A separate
ordinary boot passed authenticated login, persistent KV and closed KV
readback, shared Native and Helios I/O, Btop and orderly shutdown.
The protected boot fixture denied the write and left its closed image
byte-identical; its full runner rejected shutdown or descriptor census
expectations. The service-loss guest failed its Helios `openat` result
assertion after withdrawal. The full tmpfs Git rerun reached the rapid
timestamp probe, which exited before demonstrating both timing cases.
The shorter retry hit the storage settlement panic that reports DMA
as still pinned. Those results do not supersede the historical evidence.

## Reproduction

```sh
SUNLIGHT_TRUST_LEGACY_STATE=1 cargo build --offline --locked --release \
  -p sunlight-kernel --features helios-git,native_document_viewer,vfs_user_data_fixture
python3 tools/test_helios_git_authorized_storage.py \
  target/x86_64-unknown-none/release/sunlight-kernel \
  target/helios-git-10/fresh target/helios-git-02/native-hash
```

The fixture adds a dedicated target and GPT partition to the guarded
build. It uses an ordinary authenticated root session without
StorageAdmin for application I/O; the nonzero owner and the ordinary
UID 0 rejection are tested separately in the host VFS suite.
Evidence is stored under `target/helios-git-10/`. Orderly shutdown and
closed-image readback do not establish crash durability.
