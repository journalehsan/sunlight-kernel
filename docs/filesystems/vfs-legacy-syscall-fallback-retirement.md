# VFS-C2K6A legacy syscall fallback retirement

**PARTIAL.** Nine syscall branches no longer access the mutable kernel
namespace. The unchanged strict guard reports 42 references, down from the
exact 51 carried forward from C2K6. The unchanged no-growth guard reports
zero additions. Normal guarded boot remains **BLOCKED**.

| Entry points | Authenticated route retained |
| --- | --- |
| Native ReadDir and ReadDirFrom | The copied directory request retains the pathname, entry offset, and 80-byte record ABI. |
| Native StatPath | The retained metadata transaction still validates caller identity before copying the 24-byte result. |
| Native Mkdir, Unlink, Rename and RenameNoReplace | The copied namespace mutation uses retained caller authority and preserves the no-replace flag. |
| Helios mkdir/mkdirat, unlink/unlinkat and rename/renameat | The Linux dispatcher uses the existing mutation transaction. Relative directory-FD operations submit the service token and epoch. |
| Helios stat/lstat/newfstatat | The Linux dispatcher retains the Linux stat layout, authenticated pathname and directory-relative stat routes, and synthetic procfs and null handling. |

Callers without an authorized route receive a syscall error after the
existing argument validation. Selected callers continue through the existing
IPC publication, completion, and retirement paths. The shared namespace
workload checks successful mutations and metadata reads through a retained
Helios directory descriptor, Native directory enumeration and pagination,
and atomic no-replace behavior. The isolated service-loss workload checks
Native pathname rejection, stale file I/O rejection, descriptor close,
and final storage lease settlement.

| Qualification | Status |
| --- | --- |
| Ordinary, isolated I/O and compressed release builds | PASS |
| Isolated Native and Helios workload on 1, 2 and 4 vCPUs | PASS |
| Native service loss on 2 vCPUs, descriptor retirement and closed FAT images | PASS |
| Filesystem, IPC, VFS service, registration, 21 parallel descriptor tests and scheduler suite | PASS |
| No-default-features check | FAIL due to unused bindings in the existing StorageCtl and bootstrap code |
| Helios binding-loss workload and integrated startup through shutdown | NOT_RUN |
| Normal guarded boot | BLOCKED |

The remaining inventory includes legacy cwd and canonical resolution,
descriptor I/O and teardown, Helios positional I/O, directory enumeration
and access/readlink checks, and file reserve, directory sync, and ownership
or mode operations. Some have service equivalents and still share a legacy
path with old descriptor consumers. Other operations need a service
implementation before their kernel branch can be retired. Protected staging,
early FAT bootstrap and feature-gated fixtures remain outside this slice.

The [results ledger](vfs-legacy-syscall-fallback-retirement-results.json)
records exact before and after inventories, qualification statuses, and
raw build and guest log paths. Prior milestone logs and this slice's
intermediate attempts remain under `target/`.
