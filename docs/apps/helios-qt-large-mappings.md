# HELIOS-QT-06 · large private file mappings

**Mapping: PASS. Qalculate startup: PARTIAL.** On the ordinary release image the Alpine musl interpreter mapped all four views of Gallium twice (requested by EGL and GL). Its next operation, replacing 458 pages with anonymous writable BSS, returned ENOMEM. The loader exited 127. Complete relocation, Qt initialization, Wayland selection and window creation were not reached.

## Request and rejection

The QT-05 ordinary serial trace contains two `private span 45821952 exceeds 16777216` lines. The historical preflight in `kernel/src/process/mmap/service.rs` returned `MmapError::NoMemory` after checking the rounded span and file offset, before placement, allocation, or PREAD. The Helios syscall conversion returned -12 (ENOMEM). QT-05 did not print the fd or address argument. The successful QT-06 replay supplied those fields: PID 37, hint 0, length 45,821,952, offset 0, PROT_READ (1), MAP_PRIVATE (2), fd 3, authenticated VFS token 676, epoch 1. The second open reused fd 3 with token 1175. The first returned address was 0x100368a000. File identity is corroborated by SONAME, exact file length (43,945,840), and all segment offsets. Token numbers are specific to this boot.

| PT_LOAD offset = virtual address | File bytes (hex) | Memory bytes (hex) | Flags |
| --- | ---: | ---: | --- |
| 0 | 17560 | 17560 | R |
| 18000 (hex) | 185ae61 | 185ae61 | RX |
| 1873000 (hex) | 106cd72 | 106cd72 | R |
| 28e0318 (hex) | 108380 | 2d2488 | RW |

All four loads align to 4096. The initial mapping spans the rounded end of the final load. It establishes the image's address range **and** supplies readable file data; the first load remains in that view. Musl then overlays RX, R and RW ranges with MAP_FIXED. Silently treating the first request as an empty reservation would lose observable contents.

| View | Offset | Virtual bytes | File bytes copied |
| --- | ---: | ---: | ---: |
| Initial R | 0 | 45,821,952 | 43,945,840 |
| Fixed RX | 98,304 | 25,538,560 | 25,538,560 |
| Fixed R | 25,636,864 | 17,223,680 | 17,223,680 |
| Fixed RW | 42,860,544 | 2,961,408 | 1,085,296 |

## Resource boundary and correction

QT-05 allocated one contiguous PMM run for the entire span, zeroed it, then allocated user frames while retaining that run. Its 16 MiB limit bounded temporary physical storage and indirectly the eager installer's work. It was neither a user address-space limit nor a VFS heap or message limit. At Gallium's size that algorithm would need 11,187 contiguous frames and a second 11,187-frame image before releasing staging.

The service continuation now reserves a fallible index of physical addresses and acquires one independent frame per page receiving bytes. Short replies continue within the same zeroed page. EOF needs no staging frames for the remaining pages. The existing eager VM transaction allocates and sanitizes each destination; it consumes and frees one staged frame at a time. The installed mapping has no reference to the file. Failed installs use the existing VM rollback; dropping the continuation releases its unconsumed frames. Fixed replacements retain original backing until the retirement transaction commits. The caller/epoch/description checks and single pending transaction are unchanged.

The new **48 MiB per-request ceiling** permits the measured 43.70 MiB view. It bounds a transaction to 12,288 destination pages, at most 98,304 bytes of frame addresses, and at most 12,289 simultaneous staging-plus-new-user frames (excluding tables, existing mappings and rollback metadata). It does not guarantee admission under memory pressure. There is no enlarged VFS allocation; one PREAD carries at most 4,096 bytes in a 4,272-byte protocol frame. The kernel heap remains 16 MiB. There is no pager or page-fault IPC. A lazy file view would need persistent backing identity and EOF metadata, a versioned or immutable source, asynchronous fault parking/replay outside VM locks, and cancellation on unmap, replacement, exit and service withdrawal.

The existing [private mmap contract](../filesystems/vfs-service-private-mmap.md) applies: partial EOF pages are zero-padded, and this backend also zeroes whole pages beyond EOF. Full Linux SIGBUS semantics are not implemented. Retaining the description prevents fd reuse from switching sources; the PREAD sequence does not freeze simultaneous external writers. The evidence is for stable media. No atomic multi-read snapshot under concurrent mutation is claimed.

## Qualification

The [fixture](../../tools/helios-dynamic-elf/large-private-map.c) mapped 16 MiB minus one page, 16 MiB, 16 MiB plus one page, and 45,821,952 bytes. It checked both ends of every full file page against an independent pattern, the EOF tail, all three fixed views, mprotect on a subrange, a private write against PREAD, reads after closing the source fd, and complete unmapping. All four cases passed in the authenticated release guest; the process exited 0. Generate the file with `python tools/helios-dynamic-elf/large-private-map-data.py > mapdata`; build the PIE with `musl-gcc -O2 -fPIE -pie`, stamp it with the existing Helios stamp tool, and place both files beside the pinned interpreter on the auxiliary FAT volume.

For the exact first Gallium view, the guest staged **10,729 frames**, committed **11,187 private pages**, and allocated **89,496 bytes** of frame index. The complete view was resident at publication; the 458 wholly beyond-EOF pages required no PREAD payload. Across the first install in the measurement guest, free frames went from 820,702 to 809,493 (11,209 fewer system-wide). Kernel heap usage went from 4,459,424 to 5,271,120 bytes with the install ledger still live (+811,696). These are sampled system counters, not process quotas. Ring-3 VFS allocator samples at 8 MiB intervals reported 123,536 live bytes and a 125,024-byte allocator high-water mark throughout that initial read. Peak transaction data for the initial view is 11,187 pages; backing from the previous view remains live during fixed replacement.

In a separate measurement build the PMM rejected allocations after 2,048 successes during the exact-size install. At failure 2,043 staging frames had been consumed; 8,686 remained and the destructor asserted their exact return. The rollback verified the original free-frame balance adjusted only for consumed staging, 687 owned frames, 13 regions, unchanged cursor, and every requested leaf absent. The fixture observed ENOMEM and exited 0. The isolated D2B guest also passed all six read/allocation/epoch rollback cases and its parked caller-retirement, normal-commit and service-withdrawal cases. Source instrumentation for the measurement image was removed before the final release rebuild.

## Ordinary application result

The unchanged candidate ran with `LD_LIBRARY_PATH=/mnt/qt/lib`. Qt Gui's four views and its 20-page anonymous replacement succeeded. Immediately after Gallium's first RW view, PID 37 requested address 0x1006073000, length 0x1ca000, PROT_READ|PROT_WRITE, flags 0x32 (PRIVATE|FIXED|ANONYMOUS), fd -1, offset 0. The eager fixed transaction in `kernel/src/process/mmap.rs` rejects anonymous replacements above 32 pages. At rejection 809,503 frames and 11,895,360 kernel heap bytes were free. A second load reproduced the failure. The 32-page ceiling and its retirement budget remain unchanged.

Static Native and Helios controls returned 0; the minimal musl probe and external DSO fixture returned 42; the missing DSO control named libqt05.so and returned 127. Ordinary Qalculate reaping reclaimed 16,308 user frames and 45 page tables. Both authenticated release workloads reached S5 with zero VFS descriptions/references and QEMU exit 0. Block DMA remained retained (20,480 bytes per parent). Read-only FAT checks passed. Both unchanged ownership guards passed before and after; 434 host tests passed (14 ELF, 32 ABI, 228 VM/lifecycle, 123 VFS transport, 21 descriptions and 16 FAT). The historical RAMFS fixture remains independently BLOCKED at 659 entries versus a limit of 647; no historical guest was run.

During the first RX replacement, the original image and the 6,235 replacement pages coexisted: 17,422 data pages in total at prepared publication. The kernel heap sample was 6,434,008 bytes, compared with 4,729,872 before that replacement. The instrumented shutdown separately verified zero owned frames and regions, reclaimed root, released stack and cleared cleanup state for Qalculate, the allocation-failure fixture and all three dynamic controls. It also reached S5 and QEMU exited 0.

See the [results ledger](helios-qt-large-mappings-results.json). Raw serial output, QEMU commands, measured-build probes, build logs, fixture payload and FAT checks are under `target/helios-qt-06/`; the original failure and `gallium.readelf` are under `target/helios-qt-05/`.
