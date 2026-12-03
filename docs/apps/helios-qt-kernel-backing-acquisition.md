# HELIOS-QT-23: kernel authenticated backing acquisition

**PARTIAL.** The kernel has a frame retention primitive. Authenticated
acquisition and release are incomplete, and the release guest gate is **NOT_RUN**.

The change in [PMM](../../kernel/src/memory/pmm.rs) adds bounded references
to already allocated, page-aligned private frames with the expected PMM owner.
A failed batch unwinds the references already taken. If the allocation owner
releases a retained frame, PMM defers physical reuse and accounting release
until the last backing reference ends. The new methods have no production
caller; a PMM owner check alone does not authenticate a file or its provider.

The missing integration is the exchange between
[`Runtime::reply_file`](../../kernel/src/ipc/vfs_registration/file.rs#L853)
and the VFS [file request handler](../../services/vfs_server/src/runtime.rs#L505).
The existing reply path matches registration, caller, request ID and operation,
but the [file protocol](../../ipc/src/vfs_rpc/file_transport.rs) has no operation
that returns a hold and the original provider virtual pages for a descriptor
and byte range. It also has no release acknowledgement for that hold. The
[QT-22 hold](../../sunlight-fs/src/vfs.rs#L1819) remains local to VFS.
Before wiring the PMM methods in, the kernel needs to resolve the validated
provider pages under the exact service address-space identity and retain them
before that identity or the mappings can change. Rejected or abandoned
replies must also settle any hold made by VFS. The PMM batch only addresses
the physical reference part of rollback.

Both unchanged ownership guards and the ordinary release kernel type check
passed. Serial host suites passed: filesystem 139, IPC 176, kernel 228.
The host kernel library suite does not exercise the new PMM path.
No guest ran, so physical identity, descriptor closure, replacement and
retirement, rejection cases, rollback, release ordering, exact settlement,
ACPI S5 and QEMU exit 0 remain **NOT_RUN**. Qalculate remains **BLOCKED**.

Historical [QT-22](helios-qt-shared-backing-acquisition-results.json),
[QT-21](helios-qt-immutable-mmap-implementation-results.json),
[QT-20](helios-qt-shutdown-quiescence.md), and
[QT-18](helios-qt-immutable-shared-mmap-results.json) evidence remains in place.
