# VFS-C2K8C4 page-backed metadata lifecycle qualification

**PARTIAL.** The current ordinary image passed the four single-cycle
1-vCPU growth and readback cases, independent verification of both mixed
32 MiB peaks, and a separate two-cycle concurrent Native and Helios
workload. Native allocation fault injection remains the prerequisite for
the 2- and 4-vCPU matrix.

This stage follows [C2K8C3](vfs-page-backed-metadata-scalability.md).
The Ring-3 VFS still owns tmpfs and its page pool. The pool maps 512 KiB
chunks, the VFS heap is 256 KiB, and the kernel region ledger has 256
entries. The page index has zero heap directory allocations by inspection
of its inline head and linked page segments. The raw evidence and build
logs are under `target/vfs-c2k8c4/`. The
[results ledger](vfs-page-backed-metadata-lifecycle-results.json) records
statuses, artifact hashes and exact sampled values.

## Matched workloads and regression

| Case | Workload | Payload | 1 vCPU growth and readback | 2 vCPUs | 4 vCPUs |
| --- | --- | ---: | --- | --- | --- |
| A | Native alone | 16 MiB | PASS | BLOCKED | BLOCKED |
| B | Helios alone | 16 MiB | PASS | BLOCKED | BLOCKED |
| C | Native then Helios | 32 MiB | PASS | BLOCKED | BLOCKED |
| D | Helios then Native | 32 MiB | PASS | BLOCKED | BLOCKED |

Each ordinary run validated six CSV fields per record, exact byte counts
and readback at five allocation checkpoints, orderly S5 and the shutdown
inventory. Both closed FAT images passed independent `fsck.fat -n` checks
and the seeded programs and scripts were compared byte for byte. The
initial runner printed an `ls` error for the regular file operands in
all four cases. The same errors occur in the historical C2K8C3 serial
logs. The shell continued because that command's exit status was unchecked.
The C and D reruns required both workload exits and a newly acquired
`/mnt/peak.elf` to succeed before cleanup. The verifier independently
opened and read both complete 16 MiB files through Native file calls in
the authenticated session. Those runs also verified the closed FAT images
and payloads. Two complete 16/32 MiB cycles in a single matched guest
remain **NOT_RUN**.

A separate ordinary regression passed authenticated login, persistent
KV, the shared Native and Helios namespace, actual Btop execution before
and after auxiliary withdrawal, orderly shutdown and exact closed FAT
payload checks. Both merged-storage shutdown reports record 40,960
bytes of device DMA retained, with zero reclaimed device DMA bytes. This
device reservation is independent of tmpfs.

## Guest resource census

The guest probes sampled the Ring-3 mount quotas, the chunk bitmap and
vector, and the libc heap before formatting diagnostics. The kernel sampled
the VFS address space, PMM ownership, global free frames, service descriptions
and copied request tables. Each observation used a deliberately missing
pathname and includes that OPEN request. The settled sample uses a separate
executable after the cleanup process has exited. The shutdown census
independently checks zero descriptions and references before S5. The
partial-truncation checkpoint called the existing Ring-3 inode shrink
operation from a temporary fixture because the ordinary file path only
exposes truncation to zero here. The verifier then checked the new EOF,
the last retained page and the end-of-file read via ordinary Native calls.

| Phase | Data pages | Metadata pages | Chunks | Occupied slots | VM regions | VFS-owned frames | Global free frames |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Stabilized baseline | 3 | 3 | 1 | 6 | 6 | 22,464 | 325,140 |
| First allocation | 4 | 4 | 1 | 8 | 6 | 22,464 | 325,140 |
| 32 MiB peak | 8,195 | 37 | 65 | 8,232 | 70 | 30,656 | 316,931 |
| First file shrunk to 8 MiB | 6,147 | 29 | 50 | 6,176 | 55 | 28,736 | 318,854 |
| First file truncated to zero | 4,099 | 20 | 34 | 4,119 | 39 | 26,688 | 320,906 |
| Second file unlinked and retained | 4,099 | 20 | 34 | 4,119 | 39 | 26,688 | 320,906 |
| Final close | 3 | 3 | 1 | 6 | 6 | 22,464 | 325,139 |
| Settlement | 3 | 3 | 1 | 6 | 6 | 22,464 | 325,141 |

| Phase | Heap live allocations | Heap backing bytes | Heap free bytes | Backend handles | Descriptions | References | File requests |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Stabilized baseline | 24 | 108,664 | 153,480 | 5 | 2 | 2 | 1 |
| First allocation | 26 | 108,920 | 153,224 | 6 | 3 | 3 | 1 |
| 32 MiB peak | 25 | 112,688 | 149,456 | 4 | 0 | 0 | 1 |
| First file shrunk to 8 MiB | 25 | 112,688 | 149,456 | 4 | 0 | 0 | 1 |
| First file truncated to zero | 26 | 112,872 | 149,272 | 5 | 1 | 1 | 1 |
| Second file unlinked and retained | 25 | 112,800 | 149,344 | 5 | 1 | 1 | 1 |
| Final close | 23 | 112,544 | 149,600 | 4 | 0 | 0 | 1 |
| Settlement | 23 | 112,544 | 149,600 | 4 | 0 | 0 | 1 |

The absolute counts include three data and three metadata pages from the
ordinary boot state. At peak the two files account for 8,192 data pages and
34 metadata pages above that baseline. The additional 64 mappings account
for 8,192 VFS-owned frames above baseline. Six live slots remain in one
mapped chunk after final closure. The expanded pool vector retains capacity
for 128 chunk records and the heap shows that allocation in its settled
totals. The 122 vacant slots in the retained chunk remain available for
reuse. The global free-frame samples include processes and resources
outside VFS. VFS-owned frames and region counts are the direct settlement
measures. The IPC samples cover copied stat, file, chdir and spawn tables.
The shutdown inventory reports outstanding storage ownership separately.
Generic IPC queues and remote namespace deliveries lack phase-by-phase
counts, so broad IPC census coverage remains **PARTIAL**.

## Concurrent growth and service retirement

The two concurrent cycles used independent Native and Helios processes
with start and live-data barriers. Each grew a 2 MiB file, checked exact
EOF and readback, truncated via an ordinary open, then verified readback
from the retained description after unlink. The diagnostic rerun sampled
both 4 MiB peaks and both settled states. The peaks had 1,027 data pages,
nine metadata pages, 1,036 occupied slots and nine chunks including boot
state. After each cycle the service returned to six occupied slots in one
chunk, six VM regions, 22,472 owned physical frames, zero descriptions and
zero references. The vector settled with capacity for 16 chunk records
and 109,232 heap backing bytes after each cycle. The allocation count
returned to 22. Equal settled heap backing across cycles shows bounded
reuse over this run.

The existing protected-boot service-loss fixture verified a 2 MiB tmpfs file
and kept it linked across the existing SIGKILL retirement path. Its 512 data
pages require three live index segments. The kernel reaper reclaimed
22,981 user frames and 53 page tables for the whole VFS process. A post-reap
PMM scan directly counted zero frames owned by the retired VFS PID. Stale
Native and Helios I/O failed, the held descriptions and aliases closed,
and both storage parents reported vacant leases and zero mapping users.
The existing fault harness independently verified both closed FAT images
and the expected raw image deltas.

## Hosted rollback and direct lifecycle checks

The hosted provider injects deterministic per-thread frame-allocation
failures. At a 255-entry index segment boundary, the existing test exercises
failure before allocating the metadata segment, after preparing that segment
and before allocating the first data page, and after appending one provisional data
page during the failed multi-page growth. Each attempt now verifies
`FsError::NoMemory`, the old EOF, retained content, exact data and metadata
charges and provider frames, rereads the entire existing extent, then
retries successfully and shrinks to the
same starting extent. Hosted tests also cover repeated inode lifetimes,
open/unlink reclamation and sparse zero-fill semantics.

The hosted 32 MiB census reads both files byte for byte in each of two
cycles. It directly samples quotas, provider frames and backend handles.

| Phase | Data pages | Metadata pages | Provider frames above baseline | Handles |
| --- | ---: | ---: | ---: | ---: |
| Baseline | 0 | 0 | 0 | 0 |
| First allocation | 1 | 1 | 2 | 1 |
| 32 MiB peak | 8,192 | 34 | 8,226 | 2 |
| First file shrunk to 8 MiB | 6,144 | 26 | 6,170 | 2 |
| First file truncated to zero | 4,096 | 17 | 4,113 | 2 |
| Second file unlinked with retained description | 4,096 | 17 | 4,113 | 1 |
| Final close | 0 | 0 | 0 | 0 |
| Settlement | 0 | 0 | 0 | 0 |

**BLOCKED** for the requested Native fault matrix. `sunlight_mm::testutil`
uses hosted thread-local storage and does not compile into the freestanding
service. The existing kernel mmap fault controls target other fixture
sizes and operations. No existing injection path was found that can fail
these allocations in the Native VFS guest, including an actual 512 KiB
pool chunk allocation. Hosted fault results do not establish Native
errno or pool settlement.

## Build and status conventions

The ordinary artifact was built at
`057ac15604b09bdc1e8780875e6b6fdf66665d1d` with the existing local manifest
changes and rustc 1.98.0-nightly (8954863c8). The release command used
`SUNLIGHT_TRUST_LEGACY_STATE=1 SOURCE_DATE_EPOCH=1795996800 cargo build
--offline --release -p sunlight-kernel --features native_document_viewer -vv`.
Whole service ELF matching against the kernel and SHA-256 hashes identify
the exact guest artifacts. The ordinary rebuild after restoring the source
produced a byte-identical embedded VFS ELF. Temporary census and retirement
probes were removed from the source tree after capturing their images.
Remaining source edits are test-only, including
a hosted closure signature correction to match the current filesystem
interface. The feature-matched service suite enables
`vfs-c2e-candidate,vfs-persistent-kv` so the canonical path probe has its
dispatcher. Its feature-less run failed at the gated canonical path probe. The
feature-matched run passed 133 filesystem and 101 service tests. Also
passed were 122 registration tests, 226 kernel-library tests, 10 focused
allocator and libc allocation tests, and all 21 parallel descriptor
tests. The ordinary, isolated I/O and service-loss release variants
and the kernel no-default-features check passed. Both unchanged ownership
guards reported zero findings before and after qualification.

**PASS** means the stated check passed. **PARTIAL** means some required
evidence exists. **FAIL** means an attempted check missed its acceptance
criterion. **BLOCKED** identifies a prerequisite that prevents completion.
**NOT_RUN** identifies a check with no qualifying execution.

FAT executable OPEN timeout and storage latency attribution remain
separate pending items.
