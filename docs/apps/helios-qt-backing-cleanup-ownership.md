# HELIOS-QT-25: Backing hold transport and cleanup ownership

**PARTIAL.** This pass verified the existing components and traced the
production continuation. It did not implement the acquire or release exchange.
Native qualification is **NOT_RUN**.

The existing [VFS publication dispatch](../../services/vfs_server/src/runtime.rs#L495)
provides the authenticated request and reply path. Its
[descriptor verification](../../services/vfs_server/src/open.rs#L285) binds the
token to its caller and derives the immutable generation from handle metadata.
The existing [sealed range retain](../../sunlight-fs/src/vfs.rs#L1819) supplies
the independent handle. For the 18,664-byte artifact, the full byte range
covers five pages; the retain API checks the byte endpoint against EOF.

The integration trace evaluated reusing file publication close compensation.
It cannot carry a backing obligation as written: [expiry](../../kernel/src/ipc/vfs_registration/file.rs#L295)
reclaims terminal close slots, [caller retirement](../../kernel/src/ipc/vfs_registration/file.rs#L1193)
discards ordinary publications, and [registration retirement](../../kernel/src/ipc/vfs_registration/file.rs#L1224)
clears closes. The reply matcher also rejects replies to publications already
marked terminal. Wiring retain behind this path alone would leave a dispatched
acquire without a cleanup owner after cancellation. No source patch was
attempted, and no external prerequisite was found to prevent implementing
the missing lifecycle.

The existing publication pool is a candidate for reserving a cleanup slot
before dispatch. That slot needs to remain distinct from caller completion,
accept a correlated late result, and keep an idempotent release pending until
the original authenticated service acknowledges settlement. An endpoint
withdrawal alone does not establish that the VFS dropped the hold.

Both unchanged ownership guards passed. The existing transport codec passed
11 host tests and the sealed inode lifecycle passed one host test. These
checks do not exercise the requested production exchange. No guest or
Qalculate was run, and no commit or push was made.

See the [results ledger](helios-qt-backing-cleanup-ownership-results.json).
