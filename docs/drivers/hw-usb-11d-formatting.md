# HW-USB-11D removable formatting requirements

**Blocked pending storage-service qualification.** All
[HW-USB-11C gates and limitations](hw-usb-11c-qualification.md) remain in
force, including earlier evidence, failed attempts, excluded media and the
limited writable scope. This milestone grants no write permission.

Files exposes Format… on the USB identity row. StorageCtl INVENTORY and
INVENTORY_MOUNTS supply identity, capacity and mount observations.
MOUNT_FAT32 supplies no creation capability. Neither ordinary builds nor
the USB write fixture provide a qualified format protocol. Files therefore
offers no filesystem, allocation size, label edit, quick mode, defaults or
Start action. Cancel and Escape dismiss the warning. A changed inventory
invalidates the menu and dialog. No raw device, helper or format request
is involved.

## Required before enabling Start

1. Storage Manager must publish authenticated per-caller capabilities bound
   to the exact device, connection generation, extent, geometry and policy
   revision. Include valid filesystem and allocation-size combinations,
   label encoding, byte limits and forbidden values, quick/full support,
   and validated defaults. Empty, unknown or stale responses disable Start.
2. Reject system, boot, protected, mounted, busy, offline, quarantined,
   unauthorized and out-of-scope media. Require affirmative eligibility.
   Coordinate with VFS for live handles, mounts and pending attachments.
   Recheck under exclusive service ownership before any mutation. Never
   unmount automatically or treat an ordinary write grant as format authority.
3. Validate selections in Files and independently in the service. Require
   explicit destructive confirmation naming the device, capacity and chosen
   settings with Cancel as the default. Invalidate confirmation on change.
   Only the storage service may execute the job within its authorized extent.
4. Return a durable operation ID and authoritative stage, progress, cancellation
   eligibility and terminal result. Support reconnect and status queries.
   Require persistence and independent filesystem verification before success.
   Treat transport loss, removal and uncertain settlement as unconfirmed.
   Never retry automatically. Quarantine uncertain media pending recovery.
5. Repeat the full 11C matrix on both firmware paths. Add isolated disposable
   image tests for every refusal, invalid settings, cancellation before and
   during execution, device replacement, concurrent mount, service restart,
   interrupted writes and recovery. Independently audit image boundaries,
   hashes, filesystem consistency and metadata. Verify English and Persian
   in both themes. Physical and production admission require separate evidence.
