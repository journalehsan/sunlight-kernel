# HELIOS-QT-21: immutable shared file mapping

**PARTIAL.** VFS can borrow pages from authenticated publication's sealed
tmpfs inodes. The Linux syscall is not connected to this interface yet;
ordinary release immutable MAP_SHARED is not implemented.

VFS resolves a live file handle and accepts only a sealed tmpfs inode.
The page lookup takes an aligned offset within the logical file and
returns exactly one data page without allocating. It excludes FAT,
mutable tmpfs, reserved space beyond EOF and page index metadata. The
borrow ends with the VFS borrow; it grants no VM lifetime guarantee.

The filesystem host test checks the final page of the 18,664-byte
fixture, including its zero tail, rejects unaligned and beyond-EOF
lookups, and compares the provider page addresses for independent handles.
The old handle still resolves the same page after replacement, while the
new generation resolves a different page. Closing the old handles and
retiring and closing the new generation restore the inode and frame
baseline. This evidence is for host provider addresses and open-handle
lifetime only. It does not establish guest physical frame sharing or
retention after descriptor close.

The remaining integration must authenticate page acquisition against the
registered VFS image and exact description, retain both the inode's provider
slots and the underlying frames until translation retirement, and connect
that ownership to the shared VM transaction, including partial unmap, exec
and exit. Holding a frame alone would not keep its tmpfs slot from being
reused. The guest fixture and Qalculate gate have not run.

Both unchanged ownership guards and all 139 filesystem host tests passed.
The QT-20 shutdown evidence remains in the
[shutdown report](helios-qt-shutdown-quiescence.md). Deterministic pending
read and close acknowledgement, independent deferred retirement, and the
historical boot-root host failure remain separate qualification debts.
