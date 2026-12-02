# HELIOS-QT-07 · fixed anonymous BSS

The fixed anonymous replacement and its focused guest tests pass. See the
[results ledger](helios-qt-anonymous-bss-results.json) for separate application,
regression, and historical fixture outcomes.

## Original rejection

In [QT-06](helios-qt-large-mappings.md), PID 37 requested
`mmap(0x1006073000, 0x1ca000, 0x3, 0x32, -1, 0)`. This is a
458-page, 1,875,968-byte read/write, private, fixed anonymous mapping.
The range ends at `0x100623d000` (exclusive). It replaces the zero-padded
tail of Gallium's writable private file view
`[0x1005f6a000, 0x100623d000)` starting at offset `0x109000` into that
view. The 265 preceding pages in the writable view and the earlier R/RX/R
views are outside the replacement. At the rejection, the system still had
809,503 free frames and 11,895,360 free heap bytes.

The original `map_fixed_transaction` rejected `populate.is_none() &&
count > 32` before allocating descriptors or frames. The separate
`Table<8, 32>::reserve_mapping` check also enforced 32 descriptors and
at most 64 backing entries (one original and one replacement per page).
This was a bound on transaction ownership and rollback bookkeeping.
There was no contiguous physical allocation requirement or 32-page region
ledger rule. The old anonymous path also did not record newly attached
page tables for preparation rollback.

## Implementation and accounting

Anonymous fixed replacement admits at most 1,024 pages (4 MiB), with up
to 2,048 retirement entries. The file path keeps its independent 48 MiB
ceiling and now expresses its corresponding retirement capacity explicitly.
Both use fallible heap vectors, independently allocated and sanitized user
frames, and the existing retirement transaction. The scratch copy of the
old leaves is dropped after reservation. Preparation records newly attached
tables, including partial walks, for reverse-order withdrawal on failure.
The existing commit order invalidates translations before retiring original
backing; failure restores installed leaves and invalidates translations
before releasing replacement backing. The existing region preflight,
protections, process lifecycle, and authenticated Ring-3 VFS path remain.

The guest checked all bytes for zero, wrote the entire writable replacement,
replaced it again, changed it to read only, and checked both neighboring file
pages. It checked every original file page after the 1,025-page rejection.
The 458-page case was left mapped for process reaping; the other cases
unmapped. The reaper reported 1,147 user frames, 15 page tables, and zero
swap blocks for the fixture.

| Fully overlapped fixture | Added frames at preparation | Committed replacement frames | Free frames before / prepared / committed | Peak descriptor payload |
|---|---:|---:|---|---:|
| 458 pages | 458 | 458 | 834,974 / 834,516 / 834,974 | 109,920 bytes |
| 1,024 pages | 1,024 | 1,024 | 834,407 / 833,383 / 834,407 | 245,760 bytes |

The payload peaks come from measured element sizes and exact capacities,
including the two descriptor copies during reservation. After the scratch
copy is freed, the corresponding payloads are 91,600 and 204,800 bytes.
These figures exclude allocator overhead, swap candidate storage, and region
planning metadata. The existing and replacement data coexist during
preparation. The owner retained exactly 1,147 / 1,713 frames after commit at
the respective sizes. The first replacement split the original region
(14 to 16); the second kept the count at 16.

The measurement image injected two PMM failures across a page table boundary.
The 459-page attempt failed after one replacement allocation when preparing
the next table. The 460-page attempt failed after 17 allocations, after
attaching a table and preparing replacement data. Both returned ENOMEM,
preserved the original file page and vacant neighboring range, and restored
835,434 free frames, 688 owned frames, and 14 regions. The measurement
instrumentation was removed from the production source. Its patch is retained
alongside logs under `target/helios-qt-07/`.

## Unchanged Qalculate candidate

The ordinary release guest completed the musl handoff and all four
`libQt6Gui.so.6` views. It completed the 45,821,952-byte Gallium view and
its three overlays, then returned `0x1006073000` for the 458-page BSS
request. Execution continued through additional dependency mappings.

The first new loader failure is ENOMEM for `libnghttp2.so.14`, needed by
`libcurl.so.4`. Its initial 139,264-byte view committed at
`0x1006576000`; comparison to the staged ELF identifies the first fixed
overlay as its RX segment at `0x100657a000`, length 57,344, offset 16,384.
The ordinary release trace reports only `NoMemory` for the rejected
overlay. A diagnostic replay reproduced the error without hitting the
fixed region preflight error probe. The specific allocation or reservation
that returned ENOMEM remains unconfirmed. A separate 191,827,968-byte private request matches the
rounded load span of the staged `libLLVM.so.22.1` and exceeded the
unchanged 48 MiB ceiling. Musl exited 127 before complete relocation;
Qt initialization, Wayland selection, and window interaction were not
reached. Qalculate reaping reported 27,461 frames, 65 page tables and zero
swap blocks. The first Qalculate run's shutdown gate was missed because
the driver waited for a nonexistent `/bin/hello` control. The diagnostic
replay reached S5 with zero descriptions and references and QEMU exit 0.
The separate ordinary control guest used `/bin/stat` and completed shutdown.

## Regression evidence

Both unchanged VFS ownership guards passed before and after. The ordinary
release fixture passed all four QT-06 file mapping sizes and reached ACPI S5
with zero descriptions or references and QEMU exit 0. The measured guest also
reached S5 and exited 0. Each block parent retained 20,480 bytes of DMA.

The combined host run passed 564 tests across VM/lifecycle, ELF, Helios ABI,
FAT, IPC, and VFS; one VFS service boot-root file-channel test failed when
its reply was absent. The RAMFS historical fixture remains separately
blocked at the previously recorded 659 entries versus a limit of 647.
