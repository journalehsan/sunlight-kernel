# HELIOS-QT-22: authenticated shared backing acquisition

**PARTIAL.** This run verified the existing host baseline. The production
acquisition and mapping lifetime changes were not implemented. The ordinary
release guest acceptance gate remains open.

`map_shared_fd` still accepts only the shared-page descriptor and memfd.
The QT-21 page lookup still returns a borrow scoped to the VFS operation.
The VFS provider supplies slots from anonymous mappings in the service's
address space. Keeping a physical frame alive alone would still allow VFS
to recycle its slot. Reusing the memfd mapping path as-is would also leave
partial unmap unsupported. The missing integration must retain both the
provider slot and the frame through translation retirement.

Both unchanged VFS ownership guards passed. Serial host tests passed for
the kernel library (228, including existing SHM lifetime and VM ledger
tests), filesystem (139), and IPC (176). Logs are in
`target/helios-qt-22/check-*.log`.

The release fixture, physical frame identity, live mapping retirement,
allocation rollback, and exact resource settlement were **NOT_RUN**.
Qalculate is **BLOCKED** on the release fixture. The recorded historical
failures and outstanding qualification work remain in the
[QT-21 results](helios-qt-immutable-mmap-implementation-results.json),
[QT-20 shutdown report](helios-qt-shutdown-quiescence.md), and
[QT-18 results](helios-qt-immutable-shared-mmap-results.json).
