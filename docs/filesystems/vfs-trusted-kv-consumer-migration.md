# VFS-C2K2A: trusted KV consumer migration

The consumer migration and native persistence qualification are open.
The existing native daemon has two append logs, but neither has durable
backing in the stock configuration. The trusted FAT handoff mounts `/state`;
the [stock mount table](../../sunlight-fs/etc/fstab) leaves `/var/lib` on the
RAM root. This agrees with the [storage audit](../storage/storage-audit-fat32-block-vfs.md#L202)
and the [broker's documented restart guarantee](../security/kv-security.md#L238).
Routing the current paths to the service would still lose them on guest restart.

Sunlightd starts the embedded [KV unit](../../services/sunlightd/src/main.rs#L590).
The [native entry point](../../sunlight-kv/src/main.rs#L1393) registers the KV
endpoint, recovers the general log through direct native OPEN, and recovers the
broker log through a separate direct OPEN. General writes go through
[sunlight-sm](../../services/sunlight-sm/src/main.rs#L205), which opens the
general log and enforces mode 0600. Broker writes open the private log directly,
append, and close before acknowledgement. The general recovery path retains
its descriptor even after replay. Neither path is a service description today.

The cutover needs a durable location for the existing logs and equivalent
permission enforcement there. Ordinary runtime mounts cannot supply a
`/var/lib` mapping: their admissible targets are under `/mnt`. The existing
`/state` FAT permission projection is scoped to `/state/users/<uid>`.
Placing the logs elsewhere on that FAT volume without equivalent metadata
or access checks would not preserve confidentiality. The authenticated copied
OPEN also denies the resolved broker path unconditionally; carrying the
embedded KV identity requires an authenticated kernel-to-service assertion.
The copied file channel currently has neither append OPEN nor file sync.

Use the startup binding established by ordinary spawn before the child
becomes runnable. Once the log location and policy are established, migrate
both recovery and write paths together, including the storage-manager
dependency, and require explicit retirement and closed-image evidence. See
the [results](vfs-trusted-kv-consumer-migration-results.json) for the baseline
and [C2K2](vfs-authoritative-trusted-state-publication-results.json) for preserved
historical evidence.
