# VFS-C2K2B2: persistent KV daemon

**Native two-boot acceptance: PASS.** The actual daemon recovered one
general record and both 1 KiB and 4 KiB broker records from the same disk.
Both boots denied direct broker backing-file access and reached ACPI S5
with zero service descriptions and references. Independent FAT checks
and record decoding passed after each shutdown. The milestone remains
**PARTIAL** because the unchanged ownership guards still fail.

At C2K2B2, the opt-in candidate built the actual `sunlight-kv` with persistent storage.
It replays `/state/sunlight-kv/kv.store` and `broker.store` independently,
retains their existing record format, and appends and synchronizes a record
before acknowledging a mutation. Each operation closes its description.
Sunlightd drops the candidate unit's storage-manager dependency. Production
continues to use the existing live-session logs.

The existing trusted publication path prepares the private directory. The
candidate Ring 3 root starts with an empty `/state` mountpoint so the ordinary
attachment guard can reject occupied targets. The kernel attaches embedded
daemon identity to copied OPEN; VFS checks that the path belongs to the
protected FAT attachment and denies ordinary opens of the private logs.
Persistence startup fails if an existing legacy log has data. Export and
import such logs offline, preserving both files separately, before cutover.
The candidate does not move, truncate, or overwrite legacy logs.

Run the isolated fixture with a new evidence directory:

```sh
SUNLIGHT_TRUST_LEGACY_STATE=1 cargo build --offline -p sunlight-kernel \
  --release --features vfs_c2k2b2_native_test
python3 tools/test_vfs_persistent_kv.py \
  target/x86_64-unknown-none/release/sunlight-kernel target/vfs-c2k2b2/reproduction
```

See [results](vfs-persistent-kv-migration-results.json) for acceptance status
and evidence, including the preserved failed attempts. Existing
[C2K2B1 evidence](vfs-service-owned-file-sync-results.json) remains separate.

## Ordinary desktop boot

The default kernel now includes the migrated daemon. After init publishes the
namespace and applies fstab, KV queries the committed mount inventory through
the read-only `INVENTORY_MOUNTS` operation. A protected `/state` selects the
two FAT logs. A boot without a `/state` attachment uses the original
`/var/lib/sunlight/kv.store` and `/var/lib/sunlight-kv/broker.store` paths on the
VFS-owned root tmpfs. The session logs support reopening until shutdown.
A mount inventory error, an unprotected `/state`, or a failure opening or
replaying the selected logs ends initialization before IPC registration.

Both backends use the native VFS descriptor route and the existing
kernel-attested `OPEN_TRUSTED_KV` flag. VFS checks the storage backend and
protects the two log paths. The original framing, CRC, ACL encoding, and
general versus broker replay filters apply. The service completes the append
and closes its descriptor before acknowledging a mutation. The FAT path
continues to require file sync, and tmpfs completion is scoped to the current
boot. An uncertain append blocks later writes to that log in the current
daemon. A damaged record on reopen prevents registration so the original
bytes can be recovered offline.

See the [SUNLIGHT-KV-01 qualification](sunlight-kv-01-qualification.md)
for the ordinary desktop regression and current results.
