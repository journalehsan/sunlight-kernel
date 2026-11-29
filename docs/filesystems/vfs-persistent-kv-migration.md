# VFS-C2K2B2: persistent KV daemon

**Native two-boot acceptance: PASS.** The actual daemon recovered one
general record and both 1 KiB and 4 KiB broker records from the same disk.
Both boots denied direct broker backing-file access and reached ACPI S5
with zero service descriptions and references. Independent FAT checks
and record decoding passed after each shutdown. The milestone remains
**PARTIAL** because the unchanged ownership guards still fail.

The opt-in candidate builds the actual `sunlight-kv` with persistent storage.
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
