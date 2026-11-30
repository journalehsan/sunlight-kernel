# VFS-C2K8B: Storage latency and completion boundaries

**PARTIAL.** The executable failure reproduced. The sequential write probe
passed the historical 191-page boundary on both backends. Per-stage
OPEN/CLOSE latency and block request attribution are still open. Ownership
and C2K7F retain their earlier **PASS**.

## Executable OPEN

The uninstrumented release replay of the original 717,672-byte ELF from
`/mnt/bench` reached snapshot allocation, failed authenticated acquisition,
and returned shell status 126. FAT readback matched the original ELF.
This replay reached S5 with no outstanding descriptions, references,
block requests, transport or flush obligations; both leases were
released and 40,960 bytes of DMA were retained. The prior trace's rejected
shutdown remains a separate historical result.

The C2K8A trace established that kernel
[`expire_files`](../../kernel/src/ipc/vfs_registration/file.rs#L278)
marks the authenticated OPEN failed and replied at 500 ticks, clears its
frame, and wakes the caller through the file wake path. Taking that terminal
publication removes the slot and returns errno 5 with no token. The
service had passed namespace OPEN, executable authorization, size check
and snapshot allocation. No loader PREAD started. A reply after expiration
cannot match a live publication; the [service closes a successful OPEN
whose reply was rejected](../../services/vfs_server/src/runtime.rs#L506).
The instrumented release shows epoch 1 request 92 dequeued. The last
completed sampled read before expiration was at offset 524,288; the next
sampled read at 557,056 started after expiration. The exact in-flight
sector and unsampled chunk are unknown. The final read at 716,800
completed late and dispatch reported `reply_accepted=false` after the
rejected-reply cleanup branch. Shutdown confirmed zero descriptions,
references and outstanding storage obligations. The deadline canceled
caller delivery; it did not cancel the service's already running
snapshot copy. No block cancellation was observed.

Snapshot acquisition performs 176 serial positional reads, up to 4 KiB
each. [FAT positional reads](../../sunlight-fat/src/fat.rs#L411) restart
cluster traversal from the first cluster for every offset, then fetch data
sectors. This is a concrete source of repeated work with increasing offsets;
its contribution relative to transport and scheduling requires measurement.

## Sequential write

The probe reuses the standalone benchmark's raw WRITE and 4 KiB buffer.
It adds entry and return markers, then samples SEEK_END and SYNC at
cumulative targets of 4, 64, 192 and 256 pages. The marker writes also use
VFS (stdout is a FAT file), so time from run start includes marker I/O.
The 10→11 deltas exclude the marker writes themselves and remain tick
quantized. These are diagnostic traces, not throughput scores.

| Backend / ABI | Last observed return | Extent | SYNC | Status |
|---|---|---:|---|---|
| tmpfs Native | #248: 4,096 bytes; #249: raw −13 | 1,015,808 bytes | raw −17 | FAIL at 249, ~1.08 guest s |
| FAT Native | #193: 4,096 bytes; #194 entry marker only | 790,528 bytes on closed image | success through #192 | PARTIAL; host cutoff |
| tmpfs Helios | ELF acquisition failed after Native | — | — | BLOCKED |
| FAT Helios | Native command reached host cutoff first | — | — | NOT_RUN |

FAT reached full returns at 4, 64 and 192 pages at 0.09, 13.58 and
181.71 guest seconds (cumulative, including marker I/O). WRITE 193
returned about 2.20 guest seconds after its entry marker. This shows
progress beyond the historical boundary and substantial elapsed cost.
For #194 the caller issued an entry marker, but there is no return marker
or authenticated VFS/block trace. It could have been stopped before
submission, during WRITE, or before its return marker persisted. The
host shell wait and subsequent shutdown wait expired. No claim about
pending request counts, runtime settlement or an intrinsic stall follows.
The historical last returned WRITE remains unknown.

For tmpfs, the matching serial record shows a 4 KiB mmap failure in
VFS PID 3 with 256 regions and 327,055 free frames. The later Helios
snapshot mmap fails at the same region count. The
[provider](../../services/vfs_server/src/main.rs#L2192) creates one
anonymous mmap per tmpfs page; [reserve_pages](../../sunlight-fs/src/tmpfs/storage.rs#L113)
uses that provider for each newly backed page. This consumes the kernel's
[256-entry per-address-space region ledger](../../kernel/src/process/region.rs#L9)
well before tmpfs reaches its byte quota, and blocks unrelated snapshot
allocations in that service. As a separate correction, investigate backing
tmpfs pages with reusable slots inside bounded multi-page mappings owned
by the existing VFS provider, with explicit rollback and release. Preserve
quota accounting, kernel region and executable limits, and Ring-3 ownership.
No runtime correction was applied.

## Timing boundary

Both public monotonic clocks reach the same BSP-only 100 Hz
[`monotonic_ns`](../../kernel/src/timekeeping.rs#L43). C2K8A observed
10 ms steps. The unchanged Compatbench gate requires
`max(1 ms, 100 × step)`, or 1 guest second at that resolution. A
single OPEN, CLOSE or block delay cannot be resolved by that clock.

| Stage | Boundary to correlate | Measured time |
|---|---|---|
| Syscall validation and submission | syscall entry → authenticated publication | NOT_RUN |
| Queue and scheduling wait | publication → Ring-3 frame dequeue | NOT_RUN |
| Ring-3 dispatch and backend | dequeue → reply attempt, including backend waits | NOT_RUN |
| FAT metadata and transport | nested lookup and block submit → device completion; count requests and bytes | NOT_RUN |
| Reply and wake | accepted reply → caller resumes | NOT_RUN |
| Descriptor publication | resumed caller → returned OPEN | NOT_RUN |
| CLOSE | caller consumes fd and publishes final close → Ring-3 release and reply | NOT_RUN |

The matched C2K8A medians show a FAT route difference of about 1.87
ms/pair Native and 1.71 ms/pair Helios. They do not isolate a dominant
stage. CLOSE returns before the final Ring-3 release is acknowledged.
Cold/warm and CPU/wait splits are **NOT_RUN**. A follow-up should measure
exclusive elapsed intervals by authenticated epoch/request ID, report
transport as nested within backend elapsed, and derive CPU time from
running intervals rather than counting a parked task as executing.

## Replay and evidence

See the [results ledger](vfs-storage-latency-attribution-results.json).
Raw launch commands, CSVs, FAT images, serial logs, tool output, trace
patches and copied release ELF are under `target/vfs-c2k8b/`.
Use fresh output directories for each replay:

```sh
python3 tools/vfs_post_migration_baseline.py target/vfs-c2k8/release.elf OUTPUT --benchmark target/vfs-c2k8/bench.elf
python3 tools/vfs_post_migration_baseline.py target/vfs-c2k8/release.elf OUTPUT --filesystem --bounded tmpfs --write-boundary
python3 tools/vfs_post_migration_baseline.py target/vfs-c2k8/release.elf OUTPUT --filesystem --bounded fat --write-boundary
```

Write rows use `event,batch,ordinal,bytes_or_extent,elapsed_ns,status`:
10 before WRITE, 11 raw syscall return, 12 batch totals, 13 extent and
raw SYNC status, 14 final totals and raw CLOSE or first write failure.
The ordinary probe keeps the original accuracy gate and acquisition limits.
