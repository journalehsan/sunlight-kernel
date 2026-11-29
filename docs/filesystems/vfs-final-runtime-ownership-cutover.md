# VFS-C2K5: Default runtime ownership cutover

**PARTIAL. Normal guarded boot is BLOCKED.** The kernel Cargo default selects
the existing coordinated Ring-3 VFS and persistent KV configuration. The
ordinary build script retains those defaults when document support is disabled.
This transition is for cold boot; no live descriptions are reopened or revoked.

The kernel no longer constructs the mutable startup tmpfs or attaches its
persistent boot FAT to that namespace. StorageCtl no longer has a kernel FAT
mount or unmount backend. Native and Helios generic OPEN share the authenticated
service path; synthetic procfs, null and the privileged shared-page descriptor
remain kernel objects. Private file population uses the service transaction;
the legacy kernel VFS reader was deleted. The early boot FAT discovery and
bootstrap payload reader are still present.

The unchanged no-growth guard **PASS** (two findings to zero). The unchanged
strict guard **FAIL** (69 entries to 59). The remaining references include
legacy syscall fallbacks, descriptor cleanup, protected staging, early boot
FAT, and fixtures. The old namespace declaration is still present but is no
longer populated at startup. Removing the constructors did not retire every
obsolete consumer; the default route is not release qualified.

| Gate | Result |
| --- | --- |
| Fresh ordinary, isolated I/O and compressed release builds | PASS |
| Isolated common Native/Helios workload, 1, 2 and 4 vCPUs | PASS |
| Isolated orderly shutdown and both closed FAT images, exact payloads | PASS |
| Integrated startup through shutdown with required fstab, base services and persistent KV | PARTIAL |
| Parallel descriptor tests (21), registration tests (122), scheduler suite | PASS |
| Fresh C1E12, mmap exit/exec matrix, outstanding mount observation and authenticated Btop | NOT_RUN |
| Normal guarded boot | BLOCKED |

The isolated runner confirms namespace and descriptor operations, private
mapping, storage withdrawal and orderly S5. It does not prove required fstab
admission, base service startup and real KV settlement in the same guest.
See the [exact inventories and results](vfs-final-runtime-ownership-cutover-results.json).
The raw guard, build and guest logs are in `target/vfs-c2k5/`. Earlier
qualification artifacts and the failed first ordinary build are preserved.
