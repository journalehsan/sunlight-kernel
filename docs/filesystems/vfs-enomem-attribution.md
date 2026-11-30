# VFS-C2K8C2: Isolated ENOMEM Attribution

Status: **PASS** for attribution. **FAIL** for the capability "two concurrent
16 MiB tmpfs files". No limit was changed and no runtime code changed in this
stage. No commit or push.

## Four isolated cases (fresh 1-vCPU guests, ACPI S5, zero obligations, FAT closed-image checks passed)

| Case | Work dir | Result |
|---|---|---|
| A Native alone, 4096 pages | `target/vfs-c2k8c2/trace-A`, `clean3-A` | PASS, verified, all status 0 |
| B Helios alone, 4096 pages | `trace-B`, `clean3-B` | PASS, verified, all status 0 |
| C Native then Helios, Native file retained | `trace-C` (identical to historical), `trace-C3`, `clean3-C` | FAIL: Helios write #1025 raw -12 (4 MiB verified before) |
| D Helios then Native, Helios file retained | `trace-D`, `trace-D3`, `clean3-D` | FAIL: Native write #1025 raw -13 (Native ERR_ENOMEM) |

The failure follows cumulative VFS metadata consumption, not the ABI or the
order. Native and Helios fail the same way at the same cumulative point.
Live sizes at failure: C Native 16,777,216 + Helios 4,194,304; D the reverse.

## Origin and translation chain (traced build, request id 15004, token 29, pid 44)

1. First failing operation: `self.pages.try_reserve(extra)` in
   `sunlight-fs/src/tmpfs/storage.rs::reserve_pages`. The page index is a
   `Vec<PhysFrame>` at 16 bytes per entry. Growing from 1024 to 2048 entries
   needs one contiguous 32,768 bytes.
2. The fixed 256 KiB ring-3 VFS heap (`sunlight-libc`, `STATIC_HEAP_SIZE`)
   had 68,648 bytes free in 9 blocks, with a largest block of 29,912. The
   allocation fails (`heap_failed=1`).
3. `FsError::NoMemory` (`sunlight-fs/src/error.rs`).
4. `failed()` in `services/vfs_server/src/runtime.rs` replies errno 12.
5. Kernel `service_errno_raw(12, is_linux)` in
   `kernel/src/arch/x86_64/syscall.rs`, called from the
   `sys_write_with_nonblocking` completion: Linux `linux_errno(12)` gives -12;
   Native gives `ERR_ENOMEM` (-13 as observed).

## Census

| Point | tmpfs frames | pool chunks | heap_alloc | heap_free | largest free | blocks |
|---|---:|---:|---:|---:|---:|---:|
| Baseline (writes=256, Native) | 256 | 2 | 113,528 | 148,616 | 143,992 | 7 |
| writes=1024 | 1018 | 8 | 125,944 | 136,200 | 119,304 | 8 |
| writes=2048 | 2039 | 16 | 142,584 | 119,560 | 86,480 | 9 |
| writes=4096 (Native done) | 4084 | 32 | 175,864 | 86,280 | 64,048 | 9 |
| writes=4352 (Helios) | 4336 | 34 | 181,208 | 80,936 | 54,600 | 9 |
| Pre-boundary (writes=4864) | 4842 | 38 | 193,496 | 68,648 | 29,912 | 9 |
| Failure (write 5120 = 4096 + 1024) | 5123 | 41 (mapped 21,495,808 B) | 193,496 | 68,648 | 29,912 | 9 |

At failure: quota 20,987,904 of 64 MiB used; payload about 20.98 MB; PMM free
frames 319,974; VFS regions 5; pending IPC 0; handles 3; kernel heap about
12.6 MB free; pool mmap_fails=0, vector_fails=0. Heap use changes only at
index reallocations; there is no per-write leak.

Cleanup: not captured as a per-counter census. Evidence is the guest
`rm /tmp/native.dat` exit 0 and post-run `free`/`freezram` in `memory.json`
(about 1273 MB free, zram 0). Status: PARTIAL.

## Falsified alternatives

Quota, page-pool provider failure, PMM exhaustion, the 256-region ledger,
pending IPC, kernel heap, per-write leaks. All shown unaffected above.

## Verdict and decision required

This is an intentional bounded-metadata policy limit, not an unintended defect.
Even without fragmentation, two 16 MiB files need 2 x 64 KiB of index from a
256 KiB heap. The only pre-existing correction retained is geometric growth
(`try_reserve` instead of `try_reserve_exact`); the exact-growth variant fails
earlier, at about 3,137 pages (invalid build `clean.elf`/`clean2.elf`,
sha `fa93530a...`, which also had a stale embedded vfs-server because
`kernel/build.rs` does not watch `sunlight-fs/src`; touch
`services/vfs_server/src/lib.rs` after editing `sunlight-fs`). Not cited as a
valid run.

Architectural decision, not yet authorized: back the tmpfs page index with
the page pool (page-granular index), or explicitly size the metadata heap.
Neither was applied.

## Guards and builds

`audit_vfs_cutover.py --check` and `--no-growth`: identical before and after,
0 ring-0 VFS ownership references. Instrumentation removed (`rg` finds no
hits outside docs/tools). Clean release `clean3.elf` sha256
`12a6721b2fabdaee52fdcee87e382a1e975ac3698dd234f1908ea8c733e5312e`;
traced `f1ad308c892f7e35f4a5f5c9fdd5186c6bf23e4fd90269b77ceaf8ad21ac6051`;
baseline `6e0cc60ec0af0214b5f0fa297451320ba0376c074fd55fe8e3e2de6f80de1916`.
`cargo check -p sunlight-vfs-server` passed.

## NOT_RUN

No net runtime change, so the full suites were not rerun: all 21 parallel
descriptor tests, three release builds, no-default-features check. Also
NOT_RUN: 2/4-vCPU qualification, concurrent allocation stress, injected pool
failure, service retirement with live slots, FAT executable OPEN timeout,
storage latency attribution.
