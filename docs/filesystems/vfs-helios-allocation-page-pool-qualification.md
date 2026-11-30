# VFS-C2K8C1: Helios allocation and page pool qualification

Status: **PARTIAL**. The write boundary reproduced on the ordinary trusted-state
release configuration at 1 vCPU. The allocation responsible is unconfirmed.

The release build resolved to the same ELF hash as C2K8C. A new guest, separate
FAT images, and fresh workload artifacts were used. The authenticated Helios
snapshot loaded with the Native file still live. Every successful write counted
below returned exactly 4,096 bytes; verification compared every byte.

| Pages | Native bytes verified | Helios bytes verified |
|---:|---:|---:|
| 256 | 1,048,576 | 1,048,576 |
| 512 | 2,097,152 | 2,097,152 |
| 1,024 | 4,194,304 | 4,194,304 |
| 2,048 | No checkpoint | Unreached |
| 4,096 | 16,777,216 | Unreached |

Helios write 1,025 returned raw `-12`. Both workloads used the same tmpfs mount
and 4 KiB I/O, but the Native file stayed resident during Helios growth. The
reproduction therefore leaves service pressure and ABI personality confounded.
Two subsequent Native cycles each wrote and verified 512 pages. Shutdown reached
ACPI S5, with zero unresolved ownership obligations and independent checks of
both closed FAT images.

### Allocation investigation

Linux WRITE dispatches to the same service-backed write path as Native. That
path copies the caller payload into a bounded buffer and submits a file RPC.
The service writes through the retained description, advances its offset only
after successful I/O, and encodes `FsError::NoMemory` as reply errno 12.
Tmpfs quota rejection returns `FsError::NoSpace` instead; page-index reserve
and page-provider failure both return `FsError::NoMemory`. The service uses a
bounded libc heap and index growth can need both old and new buffers at once.
The serial log shows eight additional 512 KiB mappings after Helios starts and
no mmap failure at the boundary. This narrows the investigation but does not
identify the failing reserve, prove the original error, or establish free-frame
availability at failure. The per-mount default is 64 MiB; no 4 MiB file policy
was identified in this path. No runtime limit or allocation behavior was changed.

### Parallel allocator failure

The historical heap-statistics failure and a new full-fit failure both depend
on exclusive access to the process-wide Sunlight heap during multi-step
assertions. The allocator lock covers each allocation and stats snapshot
separately. Another test can legally allocate between those calls or occupy
part of the heap while the full-fit test runs. The test-only access lock gives
those two tests exclusive access and allows the other heap users to overlap.
The threaded Rust test now exercises `SunlightAlloc` directly in both workers;
host `Box` alone uses the host allocator. Exact statistics and full-fit checks
are unchanged. The nine-test parallel allocator filter passed 20 runs, and the
11-test global allocator filter passed with the threaded exercise.

### Evidence boundary

Raw evidence is under `target/vfs-c2k8c1/`; see the
[results ledger](vfs-helios-allocation-page-pool-qualification-results.json).
Both ownership guards, 21 parallel descriptor tests, 122 registration tests,
130 filesystem tests, 99 VFS service tests, 30 Helios ABI tests, the ledger
stack guard and the no-default-features check passed. Hosted tmpfs rollback
tests cover partial frame allocation failure; that does not qualify the real
Ring-3 chunk provider.

Direct region, frame, heap, descriptor, IPC, slot and index census at failure
and settlement is **NOT_RUN**. Native pool failure injection, concurrent
growth and reclaim, retirement with live slots, and fresh 2/4-vCPU and
authenticated Btop/KV/shared-namespace integration gates are **NOT_RUN**.
The FAT executable OPEN timeout remains separately unresolved and per-stage
OPEN/CLOSE attribution remains **NOT_RUN**.
