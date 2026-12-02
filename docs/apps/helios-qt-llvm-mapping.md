# HELIOS-QT-09: LLVM private file mappings

The Alpine DSO is 190,973,792 bytes. Its SHA-256 is
`b18a2d3a58c244ad8bb58729a563f0a58bfebbdeffb74895d7b0d5f57c0d4b15`
in both the bundle and QT-07's extracted copy. The QT-08 guest rejected
191,827,968 bytes before staging or installing any pages: its physical
commitment for that rejected request was **zero**.

The ELF headers and musl's `map_library` establish the following layout.
Addresses below are relative to the returned base; ends are exclusive.

| PT_LOAD | File offset | Virtual address | File size | Memory size | Page-aligned mapping |
|---|---:|---:|---:|---:|---|
| R | 0 | 0 | 0x5766d0 | 0x5766d0 | [0, 0x577000) |
| RX | 0x577000 | 0x577000 | 0x6919abd | 0x6919abd | [0x577000, 0x6e91000) |
| R | 0x6e91000 | 0x6e91000 | 0x456802d | 0x456802d | [0x6e91000, 0xb3fa000) |
| RW | 0xb3f9b00 | 0xb3fab00 | 0x2263e0 | 0x2f5848 | [0xb3fa000, 0xb6f1000) |

Musl requests `mmap(NULL, 0xb6f1000, PROT_READ, MAP_PRIVATE, fd, 0)`.
There are alignment gaps between segment bytes, **no whole unused pages
between segments**, and 208 whole pages beyond the file. Only the first
1,399 pages escape later replacement. The RX, R and RW file overlays use
flags 0x12, offsets 0x577000, 0x6e91000 and **0xb3f9000**, and lengths
110,206,976, 72,781,824 and 3,108,864. In the RW segment musl clears 288
bytes after 0xb620ee0 and replaces [0xb621000, 0xb6f1000) with 208
anonymous RW pages (flags 0x32). The ELF requires 849,000 zero-initialized
bytes, including the partial page; the rounded allocation also covers
padding after the logical end of BSS. After successful relocation musl
requests R protection on [0xb3fa000, 0xb617000) for GNU_RELRO. The
dynamic table has BIND_NOW and no TEXTREL.

The generic correction retains explicit eager private copies. Anonymous
first-touch reservation can only supply zeros: the initial R mapping is
readable throughout, and the kernel cannot assume that future overlays
will materialize. Reusing its zero fault handler would silently return
incorrect data. A transient staging frame is consumed as each destination
frame is populated. Fixed transactions must retain original frames until
invalidation and commit. Neither a file snapshot nor a per-page file
reference survives commit. Reclaim and unmap may subsequently reduce
physical residency; the virtual reservation says nothing about future
access frequency.

The bounds are the observed initial and largest replacement sizes rounded
up to 2 MiB page-table coverage units: 184 MiB and 106 MiB respectively.
The larger bound is only for an unoccupied range. At the largest allowed
initial span the frame index is 376,832 bytes (47,104 entries); the fixed
limit is 27,136 pages. On the actual initial request the index is 374,664
bytes and the resulting eager mapping has 46,833 leaves. The largest
overlay needs 26,906 new leaves while originals remain live; the two
mappings together account for 73,739 data frames at preparation, excluding
tables and other processes. This is a transaction cost, not extra
permanent residency. Staging and destination are not two complete
simultaneous copies. The table rollback journal now reserves at most one
record per touched 2 MiB range and records only table creation, including
partial creation on error. Per-page replacement records, original
protection and TLB retirement remain authoritative.

The service reads at most 4,096 bytes per authenticated positional request,
with at most one pending transaction. No file I/O enters a fault handler.
An asynchronous file pager would additionally require persistent backing
identity, an EOF and mutation contract, fault parking and replay, and
cancellation on replacement, unmap, exit and service loss. This change
does not implement those prerequisites. The existing file contract pads
the partial EOF page with zeros; it also supplies zeros on whole pages
beyond EOF, unlike Linux SIGBUS. Musl replaces those pages before use.

Raw builds, serial logs, fixture media and driver commands are under
`target/helios-qt-09/`. The [results ledger](helios-qt-llvm-mapping-results.json)
distinguishes measured results from bounds.

The generic fixture uses a patterned file of the same length. Its first
release run checked one byte per file page, the partial EOF page, all
three overlays, the neighbor on each left boundary, a private write
against independent PREAD, the BSS replacement, RELRO and unmap. It
exited 0. In the instrumented fixture the initial installation consumed
46,926 physical frames from the pre-staging sample (46,833 leaves and 93
additional table frames), with 7,513,616 kernel heap bytes in use before
dropping transaction storage. The RX preparation used 26,906 additional
data frames and had 9,360,280 kernel heap bytes in use. It preserved
all originals through commit. These are checkpoint measurements.

An isolated allocation failure after 2,048 successful PMM allocations
consumed 2,043 staged frames. Rollback checked the cursor, all 46,833
vacant leaf positions, free frames, 687 owned frames and 13 original
regions. Staging destruction asserted return of all 44,582 remaining
frames. The caller received ENOMEM, exited 0, and reaped to zero owned
frames, RSS, page tables, regions and virtual bytes.

The unrelated boot-root test still fails in both isolated host builds:
the default build has no resolver reply; enabling `vfs-c2e-candidate`
reaches the separate stale ENOENT expectation for readable
`/etc/gitconfig`. Both the invariant and earlier evidence remain intact.
The historical 659-entry RAMFS fixture remains blocked at its independent
647-entry limit.

The unchanged authenticated release application committed
`mmap(0, 191827968, 1, 2, 3, 0) = 0x10066e6000`, reading exactly
190,973,792 bytes. The instrumented application reached the same address
and byte count. Its first large-library checkpoint had 3,460 owned and
resident pages, 18 tables and 14 regions. Immediately after the LLVM
initial commit it had 74,662 owned and resident pages, 157 tables, 276
regions and 305,815,552 virtual bytes. The first checkpoint is after an
8,089,600-byte mapping, not the process-publication baseline. The
15-minute driver deadline on the first ordinary attempt is preserved;
the second release run used fresh copies of the media.

The instrumented guest completed the three LLVM overlays and anonymous
BSS replacement, loaded more dependencies, and reached Qt platform
plugin discovery. Qt reported that it could not map
`/mnt/qt/plugins/platforms/libqwayland.so` (Invalid argument) and
could not find the requested xcb platform. This is the next demonstrated
startup blocker. The log does not establish the rejected plugin syscall
arguments, or that the preceding unsupported statx calls caused it.
No platform initialized and no window appeared. The terminal event was
a Ring-3 general-protection fault at 0x8004270b, exit 139.

| PID 37, VM generation 90 | Owned / resident pages | Tables | Regions | Ledger span bytes | System free frames | Kernel heap free bytes |
|---|---:|---:|---:|---:|---:|---:|
| First observed library commit | 3,460 / 3,460 | 18 | 14 | 14,172,160 | 832,999 | 12,580,424 |
| Initial LLVM commit | 74,662 / 74,662 | 157 | 276 | 305,815,552 | 761,658 | 10,491,784 |
| Immediately before VM reclamation | 76,348 / 76,348 | 161 | 362 | 312,840,192 | 759,968 | 10,220,896 |
| After reap | 0 / 0 | 0 | 0 | 0 | 836,477 | 10,271,376 |

The PMM delta across VM reclamation was exactly 76,509 frames, the sum
of the 76,348 user pages and 161 tables in the reaper receipt. Swap and
queued IPC counts were zero. No application VM remained. The RX staging
checkpoint had 734,752 system free frames, below the pre-reap count;
pre-reap RSS alone would miss temporary memory. Ring-3 VFS reported
119,913 requested bytes at the first sampled read, a 127,656-byte
allocator lifetime high water by the last close, and 123,225 requested
bytes then. Both leases settled, with zero descriptions, references and
mapping users at S5; retained DMA was 20,480 bytes per parent. Those
service and system counters are not application allocations.

Full four-boundary accounting remains **PARTIAL**: the first census
hook missed publication, pre-reclaim follows exit and descriptor cleanup,
and there is no continuous allocator peak or exact attribution of the
remaining kernel and service heap to specific owners. The VM settlement
is measured independently. The release fixture passed once, then its
second consecutive invocation exceeded the driver deadline after the
RX overlay. The independent instrumented fixture passed to ordinary S5;
that does not turn the timed-out release repeat into a pass.

Ordinary release independently reproduced the plugin error, the exit
status of 139, and the same 76,348-frame / 161-table reap. Native stat
and static Helios returned 0; the musl and external-DSO probes returned
42, and the missing-DSO control returned 127. Both parents reported zero
mapping users, both leases settled, and QEMU exited 0 after ACPI S5.
All 228 VM host tests and both unchanged ownership guards passed.
