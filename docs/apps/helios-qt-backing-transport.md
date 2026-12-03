# HELIOS-QT-24: authenticated VFS backing transport

**PARTIAL.** Direct host qualification of the QT-23 PMM primitive passed.
The production exchange and its PMM caller remain unimplemented. The native
qualification is **NOT_RUN**.

The implementation in this change links the production PMM and accounting
modules into the host kernel harness. The test initializes a two-frame memory
map, exercises oversize rejection and partial-batch rollback, retains two
independent references to each frame, drops both allocation owners, and checks
that the allocator cannot reuse the frames until both batches are released.
It also checks fail-fast behavior for an unaligned release, a repeated owner
release while retained, and a repeated reference release after settlement.
Unaligned reference release now asserts before it can consume a live count.

The source trace found two missing pieces at the transport boundary:

- [File publication](../../kernel/src/ipc/vfs_registration/file.rs#L853)
  correlates replies by registration, caller, request ID and operation.
  [Caller and registration retirement](../../kernel/src/ipc/vfs_registration/file.rs#L1193)
  can drop or clear those publications. There is no backing hold cleanup owner
  that survives abandonment of a dispatched acquire, or acknowledged release
  that can settle independently of the original descriptor.
- The [tmpfs provider](../../services/vfs_server/src/main.rs#L2205) suballocates
  slots from ordinary anonymous mappings. A PMM owner check cannot distinguish
  those live slots from other service pages. The existing
  [sealed range hold](../../sunlight-fs/src/vfs.rs#L1819) protects the inode and
  its slots locally. The transport still needs to bind that hold and its pages
  to the immutable generation and request, then validate the mappings and
  retain the frames under the exact service VM identity before allowing the
  response to complete. PMM references keep physical frames allocated but do
  not themselves reserve a tmpfs slot.

Both unchanged ownership guards passed. The focused host runs passed:
kernel memory 19 (including the direct PMM test), existing IPC file codec 11,
and sealed generation and retained inode 1. The latter two cover existing
components. No guest was run, so there is no five-frame identity proof for the
18,664-byte artifact or evidence of acknowledged hold release, final
settlement, two storage lease releases, ACPI S5, or QEMU exit 0.

See the [results ledger](helios-qt-backing-transport-results.json).
