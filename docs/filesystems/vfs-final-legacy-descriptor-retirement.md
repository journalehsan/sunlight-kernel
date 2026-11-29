# VFS-C2K6C final legacy regular-file descriptor retirement

**PARTIAL** overall. Both legacy regular-file producers have been removed
from source. Strict ownership reports **FAIL**, down from 39 to 16
references. No-growth remains **PASS**, with zero additions. Normal guarded
boot remains **BLOCKED**.

Protected staging now uses the same authenticated private OPEN and
descriptor-bound publication in both configurations. The kernel checks
HostKeyAdmin, grants a write-only CLOEXEC description with FSTAT rights,
and passes the original epoch and token at publication. VFS owns the 0600
stage, validates the parent and inode, and compensates rejected publication
or abandoned staging through the existing close and retirement path.
An unavailable VFS returns an error without creating a kernel filesystem.

The Native C fixture previously opened kernel VFS files for fd 0, 1, and
2. The Ring-3 runner now creates these through ordinary authenticated VFS
OPEN and passes the descriptions through the existing spawn stdio interface.
It reads back the exact captured bytes and checks namespace, descriptor
and frame accounting. The kernel fixture retains boot, TTY setup and
resource observation.

Removed the packed kernel VFS descriptor tag, native and Helios legacy
regular-file READ, WRITE, positional I/O, SEEK, FSTAT and CLOSE dispatch,
and final backend close from displacement, CLOEXEC and scheduler reaping.
Service descriptions retain their existing explicit close and caller
retirement machinery. The other descriptor classes remain in place.

The [results ledger](vfs-final-legacy-descriptor-retirement-results.json)
records both exact inventories. The remaining sites are namespace
fallbacks, the empty legacy namespace slot, early FAT access and isolated
filesystem fixtures. No ownership guard was changed.

Native and Helios shared namespace I/O passed at 1, 2 and 4 vCPUs.
Inherited stdio, mixed descriptors, failed child publication, and the
Native and Helios binding-loss regression passed at 2 vCPUs with exact
settlement. All 21 hosted descriptor tests passed in parallel.
Feature-off protected staging has not been qualified in a guest.

Native C capture qualification **FAILS**. The 2-vCPU runner starts and
opens service files, but child spawn fails before producing any capture.
Capture at 1 and 4 vCPUs is **NOT_RUN**. The hosted protected staging
transaction passes; the isolated protected boot publication failure
also compensates successfully and settles storage ownership.

Historical C2K6B results remain unchanged. Initial C2K6C build and fixture
failures are retained in their original evidence directories.
