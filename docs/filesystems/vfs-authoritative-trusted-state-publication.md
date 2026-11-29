# VFS-C2K2: authoritative trusted state publication

**PARTIAL.** Ring-3 preparation now requires a valid `/state/users`
directory and synchronizes it if created. The trusted-state consumer cutover
and native qualification are open.

The existing first VirtIO selection recognizes a FAT superfloppy labelled
`SUNSTATE` when `SUNLIGHT_TRUST_LEGACY_STATE=1`. The selected volume takes the
`/state` target instead of `/boot`. Limine resources still supply immutable
bootstrap inputs; generic fstab and on-demand mounts do not select trusted
state. The production kernel constructs the persistent FAT mount and creates
`/state/users` in `init_kernel_vfs`. The protected candidate already excludes
that constructor and transfers the selected source via the protected handoff.

Init requests the handoff before fstab and service launch. The existing parent
authority binds the selected source and extent to the authenticated VFS lease.
N1D retains the reservation and backend until the exact publication receipt
is consumed. Admission checks committed live publication. The new preparation
check rejects a non-directory marker or backend error through the existing
abort path before returning a prepared receipt. The attached backend already
projects UID-scoped permissions under `/state/users`.

The voice recorder uses this marker to distinguish persistent user storage
from RAM fallback. Sunlightd reads its service enablement file under
`/state/sunlightd` at startup and updates it with a mode change and temp-file
rename. The FAT backend does not implement chmod or chown, and the state
attachment hides the seed's service directories. No new permission projection
or service-state directory creation is enabled by this change. The
`/var/lib/sunlight-kv/broker.store` provenance check is a separate legacy
dependency; the authenticated copied OPEN now denies the resolved broker path
as legacy VFS IPC already did. It does not yet carry the embedded KV identity
needed to allow the daemon itself.

This stage retires no additional kernel callers. Ordinary trusted-state
operations still need equivalent authenticated policy, metadata and update
operations and must fail closed on service loss. Root/cwd activation, executable
source coverage, ordinary StorageCtl, mount observation, private mappings and
retirement of the production FAT constructor remain cutover dependencies.

See the [results](vfs-authoritative-trusted-state-publication-results.json)
for current verification and the separate historical C1E10–C1E12 records.
