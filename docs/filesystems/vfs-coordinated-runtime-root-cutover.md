# VFS-C2I4: Coordinated runtime root cutover

**PARTIAL.** The existing candidate now checks persistent readiness at both
ordinary child staging and publication, and gates independently admitted
workers on the same mount condition. The runtime root ownership cutover
itself is incomplete. Production defaults are unchanged.

Cold boot loads immutable resources, selects the existing kernel boot
volumes, and starts embedded init, VFS and independent TTY. Init drains
nameserver traffic until authoritative root metadata is visible through the
authenticated VFS registration. Its exact native `storagectl fstab` invocation
is the bootstrap exception: it needs the retained root before it can publish
the required mount. Ordinary publication requires that root and a live
derived receipt, plus C2I1's committed storage lease. Worker publication
uses the shared owner's directory generation but a distinct caller receipt.

Capability spawn now resumes any pending retain before rejecting a new
request for missing mounts. This lets the transaction cancel and settle a
failed publication instead of returning early with a private child still
staged. Workers check readiness before staging and again at publication.
Registration withdrawal continues to invalidate retained publication through
the existing registration check. This does not remove legacy routes from
already running processes.

The candidate's early kernel FAT attachment now checks the whole-device
reservation and configured GPT fencing before considering a partition or
raw volume. Configured GPT ownership remains limited to one eligible leased
transport. The boot share is a temporary FAT reader that copies boot data and
drops its mount; the later kernel attachments at `/boot`, `/mnt`, and
`/state` are distinct persistent owners. Unreserved VirtIO and USB still
use StorageCtl and the legacy constructor. USB enumeration is not a service
lease. Moving these devices requires an authenticated transport covering
their actual devices and extents, exclusive reservation before kernel
attachment, and settlement of handles and transport on detach. No live
mount was transferred.

No new consumer class migrated and no legacy dependency was removed.
Remaining callers include native OPEN and Linux openat outside the selected
routes, legacy directory-relative operations and mutations, trusted KV,
account synthesis, native C capture, and non-embedded execution outside the
service route. Global routing would also hit the current rejection of
service-owned stdio inheritance. The existing 2 MiB execution snapshot
cannot replace larger ordinary sources; they need a provenance-preserving
source before removing their legacy path. These are source-level blockers
independent of the boot gate.

| Historical finding | Prerequisite for removal |
| --- | --- |
| `storage::mount` FAT constructor | Move StorageCtl raw and partitioned unreserved VirtIO and USB mount, unmount and flush to exclusive service transactions. Migrate the early writable crossings without losing the separate immutable boot share. |
| `linux_procfs::mountinfo_snapshot` | Publish every supported mount in the service graph and route ordinary procfs mountinfo readers to it, including callers currently reading the kernel root. |
| `sys_linux_statfs` | Resolve capacity against that graph for ordinary pathname callers, preserving legacy FAT and Linux virtual filesystem behavior until replacement is available. |
| `process::mmap::sys_mmap` | Replace readable legacy regular-file descriptions at creation and inheritance and settle existing descriptions before removing the positional-copy branch. Preserve anonymous and non-file mappings. |

The unchanged no-growth gate and ordinary boot gate **FAIL** before and
after: 71 references, four historical findings, zero retired producers.
Ordinary guest qualification is **BLOCKED**. The previously authorized
isolated qualification checkout and the C2C image/checksum manifest were
unavailable here. No alternate image was booted. The historical C2C checksum
and libc identity timeouts remain recorded in C2I3B; no Linux syscall test was
counted as native evidence.

| Case | Executed host evidence | Native |
| --- | --- | --- |
| Bootstrap access and independent TTY | Source trace only | NOT_RUN |
| Mount readiness and root activation | GPT selection and mount policy assertions; registration and private child publication regressions | NOT_RUN |
| Generic file ops, service descriptors, relative operations | Existing VFS service and transport suites | NOT_RUN |
| Independent worker admission and shared cwd | Existing retention, cancellation and cwd tests | NOT_RUN |
| Private file-backed mappings and executable acquisition | Existing positional-copy and bounded source regressions | NOT_RUN |
| Protected staging, atomic publication and reopen | Existing synthetic service regressions | NOT_RUN |
| Mountinfo and statfs | Source trace only for integrated Linux adapters | NOT_RUN |
| Withdrawal, no fallback, exit/exec and reference settlement | Existing host cancellation, retirement and parallel descriptor regressions; end-to-end fallback unverified | NOT_RUN |

See the [machine-readable results](vfs-coordinated-runtime-root-cutover-results.json)
for executed checks and log locations.
