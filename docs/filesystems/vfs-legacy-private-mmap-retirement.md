# VFS-C2K4C: Legacy private file mapping retirement

**BLOCKED.** Source retirement did not land. The ordinary production
namespace still produces readable kernel-owned file descriptions that Helios
can map. Removing the legacy mmap population branch in this state would
break those mappings.

Native syscall 50 and Helios syscall 9 converge at
[`mmap_with_flags`](../../kernel/src/arch/x86_64/syscall.rs#L14213).
The coordinated candidate and debug private-mmap builds already dispatch
service descriptors and exact pending transactions to D2A/D2B. The
[legacy branch](../../kernel/src/process/mmap.rs#L253) instead takes a
kernel-owned descriptor, checks READ, locks the kernel namespace, gets file
size and type from its live handle, and copies bytes by offset into private
frames. Its read can reach the writable tmpfs or legacy FAT backend.

The production [init route](../../kernel/src/main.rs#L990) does not enable
coordinated file routing. The ordinary
[OPEN producer](../../kernel/src/arch/x86_64/syscall.rs#L6658) wraps a
legacy handle in `FileHandle::vfs`. These descriptions can also survive
through inheritance. They carry no service token, retained caller binding,
or service epoch. A path reopen cannot preserve object identity across
rename or unlink and would resolve against a different namespace owner.
Immutable embedded startup reads do not produce these descriptions.

The existing [service transaction](../../kernel/src/process/mmap/service.rs#L146)
pins the authenticated description and uses bounded positional PREAD.
Ordinary FSTAT can inspect a service description; it cannot translate a
legacy handle into one. The service continuation stages bytes across
scheduler waits, preserves the shared cursor, and rechecks the caller
and placement before the kernel publishes eager private frames. D2B
settles caller and service retirement. No change to demand paging is needed.

The smallest coherent cutover is at descriptor admission: before ordinary
callers can open on a writable mount, publish its authoritative service
attachment and admit those callers through the existing coordinated
namespace and inheritance route. If legacy descriptions already exist,
settle them before removing their backend. Legacy FAT mounts in production
still have no equivalent authority handoff at this boundary. Activating
only mmap routing or deleting this branch while leaving its producers
reachable would change the supported ABI. No kernel source was changed.

The unchanged strict and no-growth guards both **FAIL**. The strict
inventory is 69 before and after; no-growth is two before and after:
the kernel namespace access in `process::mmap::sys_mmap` and the FAT
constructor in `storage::mount`. The
[results ledger](vfs-legacy-private-mmap-retirement-results.json)
records the exact inventories and separates fresh host checks from
historical guest results. Fresh Native and Helios mapping qualification is
**NOT_RUN**. The ordinary production boot gate is **BLOCKED** by no-growth.
