# VFS-C2K8C: Userspace region scalability

Ring-3 VFS still owns tmpfs backing and executable acquisition. C2K7F and
the VFS ownership migration retain their prior PASS.

## Diagnosis and correction

The fresh ordinary release replay in `target/vfs-c2k8c/before-retry`
returned 248 full writes (1,015,808 bytes), then write 249 returned
raw −13. The VFS process had 256 regions, 324,747 free physical frames,
and 12,755,496 bytes free in the kernel heap. The subsequent authenticated
Helios snapshot failed to mmap 9,440 bytes at the same region count.
The original C2K8B evidence is unchanged.

[Tmpfs growth](../../sunlight-fs/src/tmpfs/storage.rs#L113) charges its quota,
reserves the page index, then allocates and clears an owned frame per new
page. The original VFS provider translated every frame request into a
separate private anonymous mmap. With 248 file pages live, eight ledger
entries covered other mappings. The kernel's
[256-slot ledger](../../kernel/src/process/region.rs#L9) ran out of entries;
neither the 64 MiB default tmpfs quota nor physical memory was exhausted.
The 248 file frames accounted for 992 KiB of physical data, excluding page
tables and process overhead. Their 248 page indices accounted for 3,968 bytes
before allocator overhead. These mappings were live file data. Closing
the last description of a linked file does not delete that data.

[Frame drop](../../sunlight-mm/src/lib.rs#L36) returns pages to their provider.
Previously the provider unmapped one page; the new provider unmaps the
entire original mapping when its final slot is returned.
[Unmap](../../kernel/src/process/mmap.rs#L1282) preflights the ledger change,
retires backing and commits the removal; a whole-record removal returns
ledger capacity without splitting a mapping. New anonymous mappings use
the existing bump cursor, so reuse of ledger capacity does not imply reuse
of the previous virtual address.

The [VFS provider](../../services/vfs_server/src/main.rs#L2191) now takes
exclusive 4 KiB slots from 512 KiB private RW chunks. A mutex protects the
bitmap and chunk lifetime. Metadata reservation and mmap are fallible;
neither failure publishes a slot. Tmpfs already drops newly obtained
frames and restores the quota charge when growth fails. It clears slots
before handing them to a file, including recycled slots. Snapshot allocation
continues to use its own exact mapping and retains the 3 MiB per-copy and
6 MiB aggregate limits.

The first pooled release passed 1,024 pages but Native stopped at 3,140
returned writes without a matching kernel mmap failure. The page vector
requested exact growth on each new page; libc's realloc allocates a
replacement before freeing the previous block. The final implementation
uses fallible geometric growth to avoid repeated copying and simultaneous
old and new allocations on each write. Kernel mapping code, limits,
permissions, capability checks, and retirement interfaces are unchanged.

## Resource accounting

These are payload and metadata calculations for a fresh sequential file
in isolation. The native mmap path installs physical backing eagerly.
Where another file or seeded tmpfs page shares a chunk, total VFS regions
and frame use cannot be inferred from this table alone.

| Live file pages | Verified payload target | Payload mappings before | Chunks after | Resident chunk payload | File index at capacity |
|---:|---:|---:|---:|---:|---:|
| 256 | 1 MiB | 256 (unreachable in baseline) | 2 | 1 MiB | 4 KiB |
| 512 | 2 MiB | 512 | 4 | 2 MiB | 8 KiB |
| 1,024 | 4 MiB | 1,024 | 8 | 4 MiB | 16 KiB |
| 4,096 | 16 MiB | 4,096 | 32 | 16 MiB | 64 KiB |

Each chunk record occupies 32 bytes on x86_64 before vector slack and
allocator overhead. A 4,096-page sequential allocation therefore needs
1 KiB of live chunk records. The kernel ledger has the same fixed storage
before and after. After a partial release an occupied chunk can pin up to
127 unused pages; first-fit reuse consumes those slots before mapping a
new chunk. The unchanged kernel ledger bounds the total number of chunks,
and the existing per-mount quota bounds charged live file data. Empty
chunks release their physical frames and ledger slots immediately; the
chunk vector releases its allocation when the last chunk is removed.
Direct PMM, allocator, and region census at each peak and settlement is
**NOT_RUN**. The estimates exclude page tables, kernel map transaction
scratch space, service heap and concurrent system activity.

## Evidence and outstanding gates

See the [results ledger](vfs-userspace-region-scalability-results.json).
The guarded data fixture checks each byte at every completed batch. It runs
Helios with the Native file still linked, then deletes both and repeats
Native growth across a truncate. CSV rows record cumulative writes and
bytes (12), byte-for-byte readback (13), and final status (14).

The fresh release verified all four Native checkpoints at 1, 2 and 4 vCPUs.
The authenticated Helios snapshot succeeded with the 16 MiB Native file
still live. Helios verified 1,024 pages of its own file before WRITE 1,025
returned raw −12, without a corresponding kernel mmap failure. Its larger
write gate is **PARTIAL** and the limiting allocation is unconfirmed.
All three boots completed two 512-page Native reuse cycles with exact readback,
then reached ACPI S5 with zero ownership obligations and clean independent
closed-image FAT checks.

The separate integration run also passed persistent KV, shared Native and
Helios namespace, actual Btop execution, and orderly shutdown. Overall
qualification remains **PARTIAL**: direct memory census, injected native
pool failure, concurrent allocation stress, and service retirement with live
tmpfs slots were not run. Hosted tmpfs tests covered partial frame allocation
rollback and unlink while open. The allocator tests passed serially; the
parallel run failed the shared heap statistics assertion.

Raw evidence is under `target/vfs-c2k8c/`. To replay the final fixture:

```sh
python3 tools/vfs_post_migration_baseline.py RELEASE_ELF FRESH_OUTPUT --filesystem --bounded tmpfs --region-probe --cpus 2
```

The independent FAT executable OPEN failure remains **FAIL**: request 92
completed after the five-second caller deadline. The FAT sequential-write
host cutoff remains **PARTIAL** and does not establish a runtime stall.
Per-stage OPEN/CLOSE latency remains **NOT_RUN**.
