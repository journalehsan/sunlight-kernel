# HELIOS-QT-10: Qt platform plugin loading

**PARTIAL.** The ordinary QT-09 release log establishes plugin discovery,
the mapping diagnostic, the subsequent xcb diagnostic and exit 139. It
does not contain a matching rejected mmap record. The QT-10 driver reused
the release ISO and private copies of both disk images. Its fresh serial
evidence is under `target/helios-qt-10/ordinary/`.

The plugin extracted from the release disk matches the staged Alpine file.
It is 18,664 bytes, SHA-256
`176fecf2d82924164652e1f450b3c5259cf3aef4fe33e30c78e68a9319b611c3`.
Its load segments have 0x1000 alignment:

| Access | Offset | Virtual address | File size | Memory size |
|---|---:|---:|---:|---:|
| R | 0x0 | 0x0 | 0x1218 | 0x1218 |
| RX | 0x2000 | 0x2000 | 0x45d | 0x45d |
| R | 0x3000 | 0x3000 | 0x310 | 0x310 |
| RW | 0x3bf0 | 0x4bf0 | 0x4b0 | 0x518 |

The earlier LLVM load used a private file reservation, three fixed
overlays and an anonymous BSS replacement. The Qt diagnostic alone does
not prove that musl reached its runtime ELF mapping sequence: the file can
also be inspected during discovery. The rejected address, length, offset,
protection, flags, descriptor identity and internal error remain unknown.
The authenticated private mapper rejects unsupported flag combinations
as `InvalidFlags`, which translates to Linux EINVAL, but the release
record does not tie that branch to this plugin. No runtime change was made.

The staged `qt.conf` sets `Plugins=plugins`. The reproduced launch
driver sets `LD_LIBRARY_PATH=/mnt/qt/lib` and supplies no explicit Qt
platform override. The historical guest discovers the Wayland plugin
file but subsequently reports that it cannot find xcb. This does not
establish successful Wayland selection or a connection to the compositor.

The instruction responsible for the historical GPF is confirmed. The
guest reports musl `AT_BASE=0x80000000` and Ring-3 RIP `0x8004270b`,
with GPF error code zero. At offset `0x4270b` the staged interpreter
executes `hlt` in `abort()`. The preceding code raises SIGABRT, tries
to reset its disposition, issues `tkill(tid, SIGABRT)` and unblocks it.
Execution reached the privileged fallback instruction. Which signal
operation allowed execution to continue remains unqualified. The prior
release reaped 76,348 user frames and 161 page tables, with zero swap
blocks and queued IPC entries reported, and reached ACPI S5.

Both unchanged VFS ownership guards passed again. QT-09's second
large-mapping fixture run committed the 110,206,976-byte RX overlay for
PID 39, then reached the 900-second driver deadline without a completion
record. The first run and the instrumented run passed independently.
The timeout does not identify the cause of the subsequent stall and
remains a failure. The incomplete allocator census, both boot-root host
failures and the historical 647-entry RAMFS ceiling remain open as
recorded in the [LLVM mapping report](helios-qt-llvm-mapping.md).

Runtime dlopen qualification, Wayland registry and surfaces, SHM and
first commit, screenshots, and input testing remain unqualified. See
the [results ledger](helios-qt-platform-plugin-results.json).
