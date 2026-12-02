# HELIOS-QT-05 · musl shared libraries and Qalculate startup

The authenticated release guest passed the Alpine musl shared-library fixture.
The staged Alpine 3.24 Qalculate Qt 5.11.0 executable reached the musl loader
with its original Qt 6.11.1 dependencies. Qalculate qualification remains
**PARTIAL**. The first reproduced compatibility failure was the 1 MiB cap in
service-backed private mmap. After the bounded fixes below, musl mapped
Qt Gui and its BSS. **The first remaining failure is Gallium**: its
45,821,952-byte private file mapping exceeds the 16 MiB transaction limit.
Qalculate exited 127 before Qt initialization.

## Shared-library fixture

The fixture uses the same pinned Alpine musl 1.2.6-r3 interpreter as Qalculate.
GCC built an independent PIC DSO and a PIE with `DT_NEEDED=libqt05.so` and
`RUNPATH=$ORIGIN`. The app uses a `JUMP_SLOT` relocation for the DSO function
and a `GLOB_DAT` relocation for its initialized data. The DSO also relocates a
pointer to that data. The test checks a zeroed BSS byte in the constructor and
another at the end of the 8 KiB BSS array. The application updates the DSO's
initialized data and checks that the function sees the new value.

The ordinary authenticated shell ran `/mnt/dsoprobe`. It printed these
lines in order and exited **42**.

```text
qt05: DSO constructor
qt05: DSO call, initialized data, BSS and relocation OK
qt05: DSO destructor
```

The VFS-backed mapper committed the DSO's initial read-only span and its RX,
R and RW mappings. The ELF offsets and protections match the segment table.

| DSO view | File offset | Mapped bytes | Bytes read from the file |
| --- | ---: | ---: | ---: |
| Initial R reservation | 0 | 28,672 | 16,648 |
| RX text | 4,096 | 4,096 | 4,096 |
| R data | 8,192 | 4,096 | 4,096 |
| RW data and tail | 8,192 | 16,384 | 8,456 |

The missing-DSO control ran the identical executable and interpreter under
`/mnt/nodso` without `libqt05.so`. Musl named the missing library and its
requesting executable, reported unresolved symbols, and exited **127**.
Both fixture children and the unchanged QT-04 probe passed exact reaping
assertions. The positive and negative fixture cases reclaimed 694 and 687
user frames respectively, with 14 and 12 page tables. VFS reported zero
descriptions and references before ACPI S5. QEMU exited 0 and both FAT
volumes passed read-only checks.

- [Fixture application](../../tools/helios-dynamic-elf/musl-shared-main.c)
- [Fixture DSO](../../tools/helios-dynamic-elf/musl-shared-library.c)
- [QT-04 release handoff](helios-musl-handoff.md)

## Qalculate startup

FAT media carried the staged candidate and dependency tree. FAT has no
symlinks, so each SONAME alias on the media contains the bytes of its staged
target. The executable and pinned sibling interpreter were submitted via
the same authenticated launch path as the fixture.

An initial launch with the default environment exited **127**. Musl reported
`libQt6Widgets.so.6` and `libQt6Gui.so.6` missing. The candidate declares
`RUNPATH=/usr/lib` and its staged dependencies live under `/mnt/qt/lib`.
The shell's existing `export LD_LIBRARY_PATH=/mnt/qt/lib` supplied that
directory for the next run. Musl then reported **Out of memory** for both
libraries and exited **127**. The kernel logged `[VFS-D2A] mmap rejected
NoMemory` for six requests. The Qt Gui initial ELF span is 9,748,480 bytes,
which exceeds the preflight cap before file population begins.

The rebuilt guest committed the complete `libQt6Gui.so.6` mapping sequence.
These were real VFS reads from the staged Alpine library, identified by
the matching file size and ELF segment offsets.

| Qt Gui view | File offset | Mapped bytes | Bytes read from the file |
| --- | ---: | ---: | ---: |
| Initial R reservation | 0 | 9,748,480 | 9,668,472 |
| RX text | 1,126,400 | 7,045,120 | 7,045,120 |
| R data | 8,171,520 | 1,294,336 | 1,294,336 |
| RW data and tail | 9,465,856 | 282,624 | 202,616 |

## Bounded private mapping correction

Private service-backed mmap now stages at most 16 MiB in temporary physical
pages. The previous staging buffer lived on the 16 MiB kernel heap, which
also serves executable acquisition and unrelated subsystems. One transaction
holds the staging buffer, and its destructor returns every frame on commit,
failure or retirement. The allocator may return `ENOMEM` under physical
memory pressure or fragmentation.

The existing authenticated PREAD continuation still reads the retained
Ring-3 VFS description in 4 KiB chunks. It zero-fills unread bytes, validates
the caller and service epoch, and rechecks placement before the mapping
transaction publishes pages with the requested permissions. Musl owns
dependency discovery and relocations. The interpreter admission and digest
contract is the QT-04 contract.

The 4 KiB-cluster FAT replay then showed sustained read amplification and
`EIO` while populating large Qt segments. At one sample, the auxiliary disk
had performed 1,884,856 reads. Its FAT positional reader re-read a sector for
each cluster-chain entry. It now reuses one 512-byte FAT sector within each
positional read, including the initial seek and the data walk. The cache
expires when the read returns. This change uses the existing Ring-3 VFS
filesystem path and leaves the on-disk files and mapping protocol intact.

- [Private service-backed mmap](../../kernel/src/process/mmap/service.rs)
- [FAT positional read](../../sunlight-fat/src/fat.rs)

## Anonymous BSS replacement

After the four Qt Gui file mappings committed, musl requested a
`MAP_PRIVATE | MAP_FIXED | MAP_ANONYMOUS` replacement at
`0x10010ef000` for `0x14000` bytes. The kernel returned `ENOMEM` with
830,335 physical frames free. The writable file segment had already
populated those 20 pages. The old retirement ledger budgeted 32 records,
and an in-place replacement requires one record for each original page and
one for each replacement. Musl unwound the library and exited **127**.
Qalculate's reap returned 13,722 frames and 40 page tables, with zero
outstanding owned frames and regions.

The anonymous fixed transaction keeps its 32-page request limit and can
now reserve up to 64 retirement records. The regression test admits the
20-page, 40-record transaction and rejects a 33-page request. The existing
retirement transaction still holds the old backing until commit and
preserves the rollback path.

- [Rollback record capacity](../../kernel/src/memory/retirement/transaction.rs)

## Final ordinary release replay

With the corrected kernel, PID 37 mapped the four Qt Gui file views and
replaced its 20-page BSS at the requested address. Musl then reported
`libgallium-26.1.6.so: Out of memory` for both `libEGL.so.1` and
`libGL.so.1`. The serial log records two rejected 45,821,952-byte spans;
the rounded end of Gallium's last ELF load segment matches that size.
This is a mapping admission failure before Qt can select a rendering
backend. Additional ENOMEM messages occur later and are not attributed here.
Neither loading all relocations nor executing Qt Gui initialization is proven.
Qalculate TLS, thread/futex startup, Wayland plugin loading and Sunlight
Display window creation are **NOT_RUN**. There is no application screenshot.

The ordinary replay (`reconfirm/serial.log` under the evidence directory)
reaped 16,308 user frames and 43 page tables for Qalculate, ran both static
controls and both dynamic fixtures, and reached S5 with zero VFS descriptions
and references. QEMU exited 0; read-only FAT checks passed on both replay
volumes. The separate instrumented replay (`final/serial.log`) asserted
zero remaining owned frames and regions, reclaimed root, released stack
and cleared cleanup state for Qalculate and all three dynamic controls.
Protected block DMA was retained (20,480 bytes per parent), not reclaimed.
Rebuilding the fixture from the two C sources produced a byte-for-byte
match with both guest artifacts.

## Historical diagnostic lifecycle

The unchanged historical `helios_dynamic_elf_orphan_fixture` build reproduced
the compile-time RAMFS assertion. A temporary compile-time length probe
measured **659 entries against a limit of 647**, a shortfall of 12. The
enabled fixture chain contributes 12 probe, 4 relocation, 16 shared-library
and 1 orphan entries. Its capacity formula adds 6 shared-library and 1
orphan slots to 640. The temporary diagnostics were removed. The historical
build remains **BLOCKED** and its guest phase **NOT_RUN**. This configuration
failure is independent of the authenticated release executions.

## Regression qualification

Both unchanged ownership guards reported zero findings before and after the
changes. The host suites passed 14 ELF tests, 32 Helios ABI tests, 228 kernel VM
and lifecycle tests, 123 VFS registration and transport tests, 21 descriptor
tests and 16 FAT tests. The FAT regression crosses a FAT sector boundary
during a positional read.

An isolated `--no-default-features --features vfs_d2b_test` guest reached
`[VFS-D1B] complete` after six private-mmap rollback cases and all three
parked-request controls. The controls covered caller retirement with a
late reply, normal commit and service withdrawal. This is separate from
the blocked historical Helios orphan fixture.

## Reproduction and evidence

Build the fixture with the QT-02 Alpine toolchain and stamp only the PIE
with the existing Helios ELF marker.

```sh
gcc -fPIC -shared -Wl,-soname,libqt05.so musl-shared-library.c -o libqt05.so
gcc -fPIC -pie musl-shared-main.c -L. -lqt05 -Wl,-rpath,'$ORIGIN' -o dsoprobe
bash tools/stamp_helios_elf.sh dsoprobe
```

Place the executable, library and pinned interpreter together on auxiliary
FAT media and repeat the executable and interpreter in a sibling directory
without the library. Boot the default-feature release kernel, authenticate
in the shell and run the two absolute paths. For Qalculate, mount the staged
candidate, export its library directory and run the staged executable by
absolute path. Exact settlement replay uses temporary assertions in the
release build and the same authenticated path.

Raw serial logs, QEMU arguments, build logs, ELF metadata, media verification
and artifact digests are under `target/helios-qt-05/`. The
[results ledger](helios-qt-shared-libraries-results.json) records per-gate
statuses and evidence paths.
