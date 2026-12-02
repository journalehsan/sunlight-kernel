# HELIOS-QT-08 · dynamic library resource exhaustion

The first Qalculate ENOMEM comes from the address space's region ledger.
The unchanged Alpine bundle reproduces it through the authenticated shell
and Ring-3 VFS. A separate diagnostic release image captured the rejection
in the service mapping preflight, before staging data or preparing PTEs.
Raw evidence is under `target/helios-qt-08/`; the original
[QT-07 report](helios-qt-anonymous-bss.md) and logs are preserved.

The failing operation is `mmap(0x100657a000, 57344, 0x5, 0x12, 3, 16384)`
in PID 37. It requests read/execute, private, fixed placement of a 14-page
segment of `/mnt/qt/lib/libnghttp2.so.14`. The descriptor identity is
corroborated by musl's error, the immediately preceding 132,896-byte read
into the 139,264-byte initial view, and the staged ELF program headers.
The diagnostic did not capture the opaque service token for this FD.

`Transaction::new` validates the service description and epoch, then
calls `mmap::service::preflight`. The fixed RX overlay falls inside a
read-only range and needs two additional ledger records to represent
the unchanged head and tail and the new permissions. The adjacent
records cannot absorb the RX range. The replacement plan reports
`LedgerCapacityExhausted` with 256 of 256 records occupied;
`mapping_error` converts it to `NoMemory`, or Linux errno 12. A read-only
initial view of the next dependency still commits because it can merge
with a compatible adjacent range. Its RX split also fails. This is
cumulative legitimate mapping metadata, with repeated rejection at the
record limit; it is unrelated to the 48 MiB file-span preflight.

| Checkpoint | Measured result |
|---|---|
| Start | Authenticated exec and musl interpreter handoff for PID 37 |
| Gallium boundaries | Initial view 45,821,952 bytes; overlays 25,538,560, 17,223,680 and 2,961,408 bytes; the 458-page BSS replacement succeeds |
| Gallium transient staging | Initial view staged 10,729 frames for 11,187 resident pages, with an 89,496-byte staging index; RX overlay staged 6,235 frames with a 49,880-byte index |
| First ENOMEM | 808,607 free frames of 972,350 tracked (163,743 nonfree, system-wide); 11,899,224 kernel heap bytes free; 256 of 256 regions; no file staging, new page tables or PTE retirement reservation for this request |
| Baseline Qalculate reap | 27,461 user frames and 65 page tables reclaimed; zero swap blocks and zero IPC entries cleared |
| Baseline shutdown | Zero VFS descriptions, references and mapping users; both leases settle; 20,480 bytes of retained DMA per parent; ACPI S5 and QEMU exit 0 |

The census is **PARTIAL**. There is no exact startup-to-reap reconciliation
of private versus shared pages, live page tables, kernel heap largest
extent, VFS heap/page pool, or acquisitions and description references at
each checkpoint. The reaper totals show what it reclaimed, and the
shutdown snapshot establishes VFS settlement at shutdown. They do not
establish a process-wide resource delta at each boundary. The temporary
diagnostic patch is archived with the evidence and removed from source.

The correction keeps the sorted ledger and existing merge rules, and
allocates records in a fallible vector as needed. A 16 KiB record payload
budget per address space, plus a separately bounded staged plan, replaces
the unconditional 256-slot array. This admits the observed split while
keeping a per-image memory bound. Merging ranges across the RX boundary
would discard protection information. Simply enlarging the inline array
would charge the extra storage to every address-space slot. Insertions and
unmap splits reserve storage at preflight; replacement and protection
commit by moving the prepared vector. Reap drops the backing allocation.
The 48 MiB file and 1,024-page anonymous replacement ceilings, PTE rollback,
and authenticated descriptor ownership are unchanged.

The corrected ordinary release committed the exact failed RX overlay
and the remaining two libnghttp2 overlays. Qalculate then requested a
191,827,968-byte private mapping for `libLLVM.so.22.1`, which Gallium
requires. The existing 48 MiB limit rejected it. Musl reported missing
LLVM symbols during relocation and exited 127. Qt and Wayland were not
reached; there is no window or screenshot. The corrected Qalculate reap
released 29,457 user frames and 69 page tables, with zero swap blocks
and IPC entries. The successful controls and failed application were
followed by shutdown with zero descriptions and references, settled
leases, and QEMU exit 0.

The corrected release passed all six anonymous replacement boundaries,
all four large file mapping sizes, the native and static Helios controls,
and the musl and DSO probes. The missing DSO control returned 127 as
expected. The fixture guest shut down with zero descriptions and references
and QEMU exit 0. All 228 VM host tests passed. Both unchanged ownership
guards found zero violations before and after the correction.

The boot-root regression reproduces alone and in a fresh default host
suite (98 pass, one fails). Its first `RESOLVE_PATH` has no reply because
that dispatch arm requires `vfs-c2e-candidate` and the test has no matching
feature gate. With the candidate enabled, dispatch succeeds and the test
reaches a separate stale expectation: `/etc/gitconfig` returns success,
while the test expects ENOENT. The bundled Git commit `ab185c8c9` added
that readable seed; `b693bfa69` added the absence assertion. This is a
reproducible fixture/feature mismatch, and the original test and logs
remain intact. The historical RAMFS entry-limit fixture remains separately
**BLOCKED** (659 entries versus 647; historical guest **NOT_RUN**).

See the [results ledger](helios-qt-resource-exhaustion-results.json) for
separate release, application, fixture and settlement verdicts.
