# HELIOS-QT-34: VM region ledger scalability

QT-33 recorded `mmap(NULL, 20480, 3, 0x22, -1, 0)` returning ENOMEM
with 409 regions, 750,892 free physical frames and 9,843,840 free heap
bytes. The old ledger stores 40-byte records, so its 16 KiB budget
admits 409. For a hintless demand-backed anonymous mmap, the ledger
preflight runs before the mapping cursor is published or data pages
are allocated. At capacity with no pending insertions, preflight
rejects any request that cannot extend an adjacent compatible record.
The syscall line alone does not show whether that branch fired.

The existing ledger merges on ordinary insertion and on staging fixed
replacement and protection changes. Its merge predicate requires matching
kind, protection, policy and backing and excludes shared and explicit
no-merge records. QT-34 preserves that predicate and the existing frame
and lease ownership paths.

The candidate stores protection, policy and kind in unused low bits of
the two page-aligned endpoints. It keeps the complete typed backing
value, including generation and memfd offset, and decodes the same
logical record for callers. Stored records take 32 bytes instead of 40.
Committed and staged vectors retain the same independent 16 KiB limits;
the maximum is now 512 records. At 409 live records the occupied payload
falls from 16,360 to 13,088 bytes, separate from allocated vector slots.
Allocation and staging still happen before the PTE transaction; commit
reuses reserved storage or moves the staged vector. Full staged plans
still scan and copy linearly. No timing benchmark has been collected.

The production ledger host fixture inserts 409 separated five-page
ranges, inserts the 410th, then unmaps and reinserts it 32 times with no
additional slots. Clearing the ledger releases the vector. This tests
ledger behavior, not page-table or guest PMM settlement. The 242-test
kernel host suite passes, including merge, immutable split, fixed
replacement, protection, atomic capacity failure and PMM backing tests.
Both unchanged VFS ownership guards pass.

Guest logs and replay commands are under `target/helios-qt-34/`. The
baseline and diagnostic KVM replays reached authenticated Qalculate
exec and dependency mapping; the corrected release built. The exact
guest census, mapping retry, startup, and corrected-image settlement
remain unqualified until the corresponding serial and display evidence
is available. Earlier QT-33 frame captures belong to the independent
client. The historical RAMFS entry-limit fixture and boot-root host
expectation failures remain tracked in QT-08 and QT-33.

## HELIOS-QT-35: Native qualification

Both KVM replays reached an application exit and ordinary shutdown. The QT-34
checkpoint above remains historical. Evidence below is relative to
`target/helios-qt-35/`. The authenticated F2 release desktop ran the unchanged
Alpine candidate with the same five immutable plugins and packaged definitions.
The saved QEMU commands use one vCPU and snapshot overlays. No replay restart
was needed to recover the results.

| Gate | Status | Native evidence |
| --- | --- | --- |
| Original allocation | FAIL | `baseline/serial.log:11957`: PID 39, anonymous private RW, 20 KiB, ENOMEM, 750,892 free frames, 9,844,384 free heap bytes. Qalculate exited 134. |
| Rejection diagnosis | PASS | `diagnostic/serial.log:11974` and next 409 rows: 397 anonymous, 10 ELF segments, one brk and one user stack; 409 live, zero pending, 409 slots. No adjacent compatible record for the request. In `RegionLedger::preflight` the full-ledger branch returns `CapacityExhausted` before demand allocation; the caller reports `LedgerCapacityExhausted`, then ENOMEM. |
| Corrected allocation and capacity | PASS | `compact/serial.log:12058`: mmap returned **0x1012fc9000**. `trace/serial.log:12973` identifies the same five pages, RW, policy 115, AnonymousOwner(39), generation 94; 751,827 free frames. This insertion took occupancy from 408 to 409. Crossing 409 is a separate observation (line 12355). The traced startup peaked at **461/512**, leaving 51 slots. |
| Immutable identity and protection | PASS | On the compact release all five retain/map/release sequences match by request ID and ordered physical frames, generation 94, offset zero, user read-only/NX. This checks these live mappings and the retried anonymous mapping; it is not a guest-wide PTE comparison. |
| Definitions and calculator initialization | PARTIAL | Execution passed the former XML allocation failure and reached construction of a window titled “Qalculate!”. The capture does not certify successful parsing of every definition or working arithmetic. |
| Wayland startup | FAIL | The guest stderr capture (`compact/qt-stderr.ppm`) shows surface 6, opaque region 7, requests for xdg_surface 8 and toplevel 9, the title and initial commit. The server rejected **wl_compositor.create_region** (object 4, opcode 1, 12 bytes; `compact/serial.log:15042`). In `services/helios-wayland-fixture/src/protocol.rs::serve`, compositor opcode 0 creates the surface; opcode 1 falls through to “unsupported request or invalid order” and disconnects the client. The trace last reported 460 live regions at rejection. PID 39 exited -1. The queued xdg requests are client evidence only. |
| Configure/ack, SHM submission, first calculator frame | BLOCKED | The disconnect precedes server-side role completion. The initial surface commit and advertised SHM formats do not demonstrate a submitted buffer. |
| Arithmetic, keyboard, mouse, resize, normal close | NOT_RUN | No visible calculator. The two earlier frames are the independent fixture; the terminal screenshots show client diagnostics. |
| Reap and ledger teardown | PASS | Release PID 39 reaped 77,553 user frames and 173 page tables, workers 40–42 zero each, no swap. Trace generation 94 dropped 458 remaining records; live, pending and allocated slots all zero (`trace/serial.log:17932`; clear drops the vector). Baseline owner reaped 78,011 frames and 166 tables. |
| Immutable references and holds | PASS | Five sequential retains of 5, 27, 10, 16 and 7 frames (65 total). Each matching release returned refs to zero and VFS hold count from one to zero. |
| VFS, leases, poweroff | PASS | Zero pre-S5 descriptions and references. Leases 1 and 2 synchronized, settled and released; both vacant, no mapping users, pending blocks, flush or transport. Each retains 20,480 DMA bytes and reclaims zero. Ordinary ACPI S5. The original-vars diagnostic and compact runs and compact trace have successful harness exits; the harness asserts QEMU exit 0. The baseline serial also records S5; its wrapper log is empty. |
| Host and ownership regressions | PASS | All 242 kernel host tests passed again, including the 410-record, 32-cycle fixture. Both unchanged VFS audits passed (zero remaining, zero new). |

The compact ledger passes native qualification for this startup workload.
First-window qualification remains blocked at the Wayland request above.
