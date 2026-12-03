# HELIOS-QT-22: authenticated shared backing acquisition

**PARTIAL.** The VFS can now keep a sealed inode alive independently of
the description used to request the hold. Kernel-authenticated acquisition
and VM ownership are still missing. The ordinary release guest acceptance
gate remains open.

`map_shared_fd` still accepts only the shared-page descriptor and memfd.
The QT-21 page lookup still returns a borrow scoped to the VFS operation.
The new provider hold validates a nonempty range with an aligned start
against the sealed inode's logical size and takes one slot from the
existing bounded, generation-checked handle table. The handle retains the
whole inode until closed; it does not grant mapping rights or implement
partial release.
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
