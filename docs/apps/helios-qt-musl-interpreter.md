# HELIOS-QT-03: musl interpreter qualification

**PARTIAL.** Ordinary release interpreter handoff is not implemented. The last
guest launch evidence is the [QT-02 rejection](helios-qt-dynamic-release.md):
authenticated Ring-3 VFS acquisition succeeded, then the kernel returned
`ElfLoadFailed` before publishing a child. QT-03 independently inspected the
unchanged staged image and reran its host control.

## Executable classification

The stamped probe is little-endian x86-64 ELF64, `ET_DYN`, entry `0x1050`,
with 13 program headers of 56 bytes at file offset `0x40`. Its Helios stamp is
`HLNX01`. `PT_INTERP` at file offset and VA `0x36c` contains
`/lib/ld-musl-x86_64.so.1`, including a trailing NUL (25 bytes total).
`PT_DYNAMIC` is at offset `0x2dc8`, VA `0x3dc8`, size `0x1e0`, alignment 8.
The remaining headers are PHDR, two NOTEs, GNU_PROPERTY, GNU_EH_FRAME,
GNU_STACK (RW), and GNU_RELRO.

| PT_LOAD offset | VA before bias | File bytes | Memory bytes | Permissions | Alignment |
| ---: | ---: | ---: | ---: | --- | ---: |
| 0x0000 | 0x0000 | 0x698 | 0x698 | R | 0x1000 |
| 0x1000 | 0x1000 | 0x1c2 | 0x1c2 | RX | 0x1000 |
| 0x2000 | 0x2000 | 0x0b4 | 0x0b4 | R | 0x1000 |
| 0x2db8 | 0x3db8 | 0x250 | 0x2b8 | RW | 0x1000 |

The final load occupies pages starting at `0x3000` and `0x4000` and
requires a 104-byte zeroed tail. The entry is in RX. The dynamic table has
`DF_1_PIE`, `RUNPATH=$ORIGIN`, and `DT_NEEDED` for
`libhelios-baseline.so` and `libc.musl-x86_64.so.1`.

In [the static loader](../../kernel/src/process/elf_loader.rs), `load_elf`
first calls `parse_elf_header`. [That parser](../../sunlight-elf/src/lib.rs)
passes `allow_dyn=false` and rejects every `ET_DYN` before walking program
headers. The static segment walk also rejects `PT_INTERP` with
`HasDynamicSection`. Despite its name, that error identifies
`PT_INTERP` in this walk, rather than a standalone `PT_DYNAMIC`.

| Image class | Distinguishing evidence | Existing ordinary load behavior |
| --- | --- | --- |
| Static ELF | ET_EXEC without interpreter | Static loader, subject to segment validation |
| Static PIE | ET_DYN without interpreter, built as a self-relocating executable | Rejected by type; no ordinary static PIE relocation path |
| Dynamic executable | ET_EXEC with PT_INTERP and dynamic metadata | Rejected by static segment walk |
| Dynamic PIE | ET_DYN with PT_INTERP and dynamic metadata | Rejected by static header parser |
| Shared object | Typically ET_DYN without PT_INTERP, usually with dynamic metadata; actual fixture DSO has zero entry | Rejected by static header parser |

ET_DYN without PT_INTERP is ambiguous by itself. A nonzero entry or
PT_DYNAMIC alone is insufficient to authorize an object as an executable.

## Release handoff boundary

The [acquisition source](../../kernel/src/ipc/vfs_registration/executable.rs)
has one global bounded buffer slot and one executable description per
transaction. [Syscall acquisition](../../kernel/src/arch/x86_64/syscall_executable.rs)
revalidates caller identity, receipt, and path on replay. A second
independent open has no contract that ties its snapshot to the original
bundle and launch. The [SunApp resolver](../../sunlight-libc/src/sun_exec.rs)
checks ownership, write permissions, and marker when resolving a registered
entry, but its path-only result does not attest a runtime to the kernel.

The implementation needs a single authenticated launch continuation that
holds bounded snapshots of the entry and its runtime interpreter, with
Ring-3 VFS attesting the trusted bundle and preventing interpreter
substitution. The interpreter declaration should select a binding inside
that runtime. Existing dynamic segment planning, page mapping and Linux
auxv construction can then be shared with the release path; the diagnostic
fixture relocations and GNU lookup stay gated. Validate both image plans
before mapping, including executable entries, disjoint windows, mapped
PHDRs and alignment. Set AT_ENTRY to the biased application entry, AT_BASE
to the interpreter bias, and the initial instruction pointer to the
interpreter entry. Retain the existing argv/envp and stack contract and
publish only through the existing process transaction. Guest evidence for
these steps and exact rollback is still absent.

The staged probe already has a separate shared library: the executable
calls `verify` through its dynamic function reference, and the library
reads and updates initialized data and checks all 8192 BSS bytes before
writing its last byte. The unchanged probe printed
`musl dynamic baseline: symbol, data and BSS OK` and exited 42 when invoked
with the staged Alpine interpreter on the host. A separate application
reference to a DSO data symbol was not exercised by that fixture. No QT-03
guest run or negative-control guest execution took place.

## Staged Alpine payload

The table measures the QT-02 full staged tree with all five plugin roots.
Regular files are counted by path, allocated bytes use `st_blocks × 512`,
and contents are compared by SHA-256. The graphics row includes the
Mesa/LLVM chain plus the display, font rendering, and image helper libraries.

| Category | Files | Apparent bytes | Allocated bytes |
| --- | ---: | ---: | ---: |
| Application | 1 | 3,248,352 | 3,252,224 |
| Qt libraries | 7 | 29,214,056 | 29,229,056 |
| C/C++ runtimes and compiler support | 4 | 3,987,040 | 3,993,600 |
| Graphics stack | 32 | 242,056,144 | 242,118,656 |
| Other shared dependencies | 43 | 30,362,952 | 30,453,760 |
| Plugins | 5 | 257,312 | 266,240 |
| Fonts | 1 | 410,712 | 413,696 |
| Translations | 14 | 1,298,827 | 1,327,104 |
| Other resources, including provenance | 13 | 1,887,048 | 1,916,928 |
| Regular files total | 120 | 312,722,443 | 312,971,264 |

All 120 regular-file contents are unique. The 79 symlinks add 1,522 bytes of
link text with no additional copies of their targets. Full tree allocated
size from `du -s -B1` is 313,294,848 bytes. Seven named debug sections total
659 bytes in the Sunlight platform theme plugin, already included in the
plugin row. This excludes any separate debug packages outside the staged tree.

QT-02 recorded 85 Alpine versus 78 historical Arch dependency objects at
the same Wayland and XDG plugin roots. The 308,330,592 Alpine bytes at that
scope count ELF objects alone; the 122,816,354 historical Arch bytes count
the entire historical regular-file payload. Those sizes are not equivalent
measurements. No dependency was removed. The retained signed package
verification and per-file provenance are identified in the QT-02 report.
Corresponding source and complete redistribution notices remain open.

## Qualification status

| Gate | Status |
| --- | --- |
| Probe ELF inspection and host probe | PASS |
| Unchanged strict and no-growth VFS ownership guards | PASS |
| ELF and Helios ABI host tests | PASS (14 and 32) |
| Ordinary release interpreter handoff | FAIL (last guest evidence: QT-02) |
| Guest output, exit 42, DSO symbols/data/BSS, negative controls, and exact settlement | NOT_RUN |
| Qalculate startup and guest libQt6Gui resolution | BLOCKED by the unqualified probe |
| Bundle inventory and corresponding source | PARTIAL |
| Release builds, no-default check, parallel descriptor suite | NOT_RUN |
| Dedicated Btop, Git, persistent KV and storage authorization | NOT_RUN |
| Fresh authenticated desktop, theme provisioning, application exit and guest shutdown | NOT_RUN |
