# HELIOS-QT-18: bounded runtime lifecycle and immutable shared mappings

**PARTIAL.** All 100 lifecycle cycles passed and the provider pool stayed
bounded. Shutdown settlement **FAIL**: admission found one description with
one reference, shutdown was rejected, and neither storage lease settled.
Immutable `MAP_SHARED` is **BLOCKED** by this current failure. The generic
mapping fixture, allocation rollback and Qalculate were **NOT_RUN**.

The qualification reuses bootstrap init's authenticated publication, replacement,
retirement and final close against the QT-16 inputs, in one ordinary release guest
with accounting probes. QEMU uses one KVM vCPU and snapshot disk overlays.
The first run reached 45 cycles before the driver timed out waiting for session
startup. The cycle-aware driver waits for the explicit 100-cycle marker before
beginning login and shutdown. Logs are under `target/helios-qt-18`.

Each completed cycle publishes a live generation, replaces it while its old
descriptor remains open, and retires the replacement while its reader remains
open. The fixture checks stale generation rejection, write denial, original
and replacement bytes, and namespace withdrawal. The kernel's description and
reference counts match at each operation; the VFS close records distinguish the
retired inode's final destruction from the earlier descriptor close syscall.

| Boundary | Inodes | Data slots | Index slots | Descriptions / refs |
| --- | ---: | ---: | ---: | ---: |
| Settled baseline | 622 | 3 | 3 | 0 / 0 |
| First publication | 623 | 8 | 4 | 2 / 2 |
| Replacement and old descriptor live | 624 | 13 | 5 | 4 / 4 |
| Replacement retirement, reader live | 624 | 13 | 5 | 5 / 5 |
| Replacement final VFS close | 623 | 8 | 4 | Asynchronous close |
| Both retired inodes destroyed | 622 | 3 | 3 | 0 / 0 at kernel final close |

The instrumented run correlated the provider's first 128-page chunk with a
128-frame increase in VFS-owned PMM frames under the same VM transaction.
The settled bitmap recorded 6 occupied slots and 122 reusable slots. Empty
slots in that chunk keep their physical backing as long as another slot is
occupied. The PMM delta covers the provider chunk; it does not establish a
census of all allocations by the VFS process or the broader system.

Samples at cycles 1, 2, 10, 25, 50, 75 and 100 are in
`target/helios-qt-18/cycle-census.json`. Every cycle returned to zero kernel
descriptions and references and released both retired inodes. The count of
one appeared after the cycle gate, login and the regression commands. This
narrows where to look but does not identify the live reference or establish
that it has the same origin as the historical failure. Shutdown rejected the
request before either lease was withdrawn. No reference was forcibly dropped.
The follow-up release adds observation at shutdown admission: it prints the
live slot, token, epoch and reference count, and correlates it with service FDs
in the scheduler's process table. An unmatched slot still requires checking
owners outside that table, including pending children and retained transactions.

To build the cycle probe, use
`SUNLIGHT_QT18_CENSUS=1 cargo build --release -p sunlight-kernel`.
The guest driver's `--cycles --retirement` mode waits for the cycle marker
and requires ordinary ACPI S5. The census script emits the periodic results
even when shutdown fails and returns a nonzero status for that failure.

The historical one-reference shutdown failure remains unexplained and is not
classified as fixed. Historical parallel accounting and boot-root failures,
the RAMFS entry limit, the consecutive large mapping timeout, and the
incomplete system allocator census remain tracked by the QT-16 and QT-17
ledgers. The last two do not substitute for this provider's accounting.

Both unchanged ownership guards passed. Serial host suites passed for kernel
(228), filesystem (139), and IPC (176). The fresh memfd pool fixture settled
its normal and queued-reference release cases. An independent Wayland replay
of the QT-16 fixture verified two scanout frames and disconnect.
The authenticated release guest denied application publication, completed
dynamic musl and private DSO probes (42, 42, 127), and returned 134 in all
three SIGABRT cases.

See the [machine-readable ledger](helios-qt-immutable-shared-mmap-results.json).
