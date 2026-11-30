# HELIOS-GIT-06: working tree consistency and timestamps

**PASS for ordinary authenticated tmpfs.** The post-switch status deadlock
was reproduced and fixed in Helios positional I/O. Ring-3 tmpfs supplies
mtime and ctime. The unchanged Git passed same-size and different-size
change detection and repeated branch switches. Guest full fsck remains
blocked. The individual gates are in the
[results ledger](helios-git-working-tree-consistency-results.json).

## Post-switch status

The [HELIOS-GIT-05 report](helios-git-local-history.md) and its preserved
ordinary serial capture record `git switch main` exiting zero, followed by
`git status --porcelain` as PID 127. The last recorded stat request, 1497,
received a validated ENOENT reply. Earlier index and loose object mappings
completed. The historical trace records the command deadline and the
completed requests but does not show where the process waited.

The fresh interactive replay used the same ELF and verified the unchanged
Git executable. It encountered shell key IPC timeouts after publishing the
first commit and exporting its config; the next status never launched. This
is a distinct failure. The Native sequence driver records argv, exits and
QMP CPU samples with fewer interactions through the shell. An early run
expired its sequence budget while Git subprocesses were still completing.

Two subsequent ordinary two-CPU guests, one with the original runtime and
one with only the timestamp change, reproduced the same stall. The Native
driver recorded Git init, add and three commits, then a successful
`switch main` (step 014). Step 015 launched status as PID 57. Both logs
end with validated root stat replies through request 606. QMP sampled the
same kernel spin loops repeatedly on both CPUs. In the baseline ELF the
spinning addresses `ffffffff800f3382` and `ffffffff8012a8d2` read the
same scheduler mutex byte at `ffffffff912bf380`, which read back as 1.

The first operation that cannot complete is Linux `pread64` (17,
translated dispatch 1032), on fd 4 for 20 bytes at offset 0, with
destination `0x7fffffffe980` in the baseline. The saved kernel stack
contains both the arguments and the syscall numbers. The [positional I/O
adapter](../../kernel/src/arch/x86_64/syscall.rs) held the scheduler mutex
while probing procfs, then tried to reacquire it when the descriptor
wasn't procfs. Git is stuck in the kernel and never reaches completion of
that operation. The stat replies settled and the positional file request
was never submitted; no timestamp difference can clear this lock.

The correction scopes the procfs lock to the probe, then uses the existing
authenticated VFS PREAD operation for retained service descriptors. It
validates read rights and the user output range before submission and
preserves positional semantics. Scheduler and IPC policy are unchanged.
The unsupported positional write path no longer reacquires its own lock.

## Filesystem metadata

The writable VFS server mounts tmpfs with a realtime callback. Realtime is
the existing validated UTC base plus the elapsed canonical 100 Hz tick
count. Tmpfs stores the result on the inode or in the mount's bounded
metadata for seeded entries. Pathname stat and retained descriptor stat
carry mtime and ctime through their existing authenticated replies. Helios
converts the integer nanosecond values into the x86-64 stat timespecs.
The Native timed stat calls expose the same values and preserve the original
24-byte Native stat layout for existing callers.

Creation and successful nonempty writes and truncation set both times.
Permission and ownership changes set ctime; rename sets the moved inode's
ctime and updates the source and destination directories. Creating and
removing entries updates the parent directory; unlink also updates the
ctime returned for a retained inode. Reads and empty writes do not advance
these timestamps. There is no per-edit counter: updates within a tick can
share the same value. Git's racy-index behavior is a separate gate: Git may
compare content when cached file mtime is at or after the index's own mtime.
Neither stat observation, on its own, proves that Git took that path.

The focused guest used two different 34-byte versions of the same path.
Native stat and fstat agreed with Helios stat and fstat both before and
after the edit. The exact UTC nanosecond values advanced from
`0x18eceecd24f92780` to `0x18eceecd773a4880` for both mtime and ctime.
Porcelain reported ` M sample`, the normal and staged diffs contained
the exact line replacement, and the second commit exposed the new blob
and returned to clean status. That edit crossed multiple clock ticks.

A probe on the final image observed writes within one 10 ms tick and writes
across ticks. The writes left the same-size edited fixture in place; Git
produced the exact diff and recorded the new blob. The probe verifies
filesystem resolution and change detection. It did not instrument Git to
prove that it took the racy-index path.

Atime and pre-existing seed timestamps are not synthesized. No supported
explicit timestamp setter was found on this ordinary VFS route. FAT can
store a two-second last-write time in its directory entry and has no POSIX
ctime field. The current FAT adapter does not expose or persist the new
tmpfs timestamps. Closed-image FAT verification is a separate integrity
test; it cannot establish FAT repository or timestamp semantics.

## Qualified repository and settlement

The final image switched to main, feature, main and feature. Each switch
produced empty porcelain status and the expected worktree bytes, refs and
HEAD. All seven indexes had the expected entry and valid checksums. The
HEAD, config, index and both branch locks were absent. The host independently
inflated and hashed nine loose objects, verified the three-commit parent
chain and ran `git fsck --full --strict` on the reconstruction. Guest
combined fsck exited 25 with three unsupported fork calls. The direct
verifiers and the remaining object/connectivity checks succeeded.

The completed workflow reached ACPI S5 with zero descriptions and references
and no unresolved obligations. Each parent retained 20,480 DMA bytes and
reclaimed zero. Read-only `fsck.fat` passed on both closed images. The state
volume reported an uninitialized free cluster summary. Persistent KV,
shared namespace and vectored writes passed; Btop ran before and after
storage withdrawal. Both ownership guards passed before and after. All three
release builds, the no-default-features check, focused host suites, 123
registration/lifecycle tests and 21 parallel descriptor tests passed.

## Running the gates

Build the ordinary release using
`SUNLIGHT_TRUST_LEGACY_STATE=1 cargo build --release -p sunlight-kernel --features helios-git,native_document_viewer`.
Run `python3 tools/test_helios_git_consistency.py KERNEL FRESH_OUTPUT NATIVE_HASH`
using the Native hash utility from HELIOS-GIT-02. The SHA-256 of the unchanged
Git is `1df52e733ac5a90d5040f053644c94a5b0d45991455c7368460aabf4a6e9bf6d`.
Use `--baseline` for the original, size-changing second fixture,
`--short` for a branch replay, and `--timestamps-only` to isolate same-size
detection. Guest full fsck remains **BLOCKED** on Linux fork; a host fsck
on reconstructed data is a separate gate. Service-owned readv, network
operations, and persistent FAT repositories remain outside this milestone.

The two unexplained historical pre-login failures remain **FAIL**:
`target/helios-git-04/before/serial.log` and
`target/helios-git-04/unlink-trace/serial.log` record “write did not settle;
DMA remains pinned.” The later pre-login failure with no trusted-state
build flag is recorded separately and does not explain them.
