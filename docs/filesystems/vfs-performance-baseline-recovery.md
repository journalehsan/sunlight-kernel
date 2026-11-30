# VFS-C2K8A: Performance baseline recovery

**PARTIAL.** Release probes recovered bounded Native and Helios measurements.
The original Compatbench failure was reproduced and traced to the authenticated
executable OPEN deadline. The long sequential write and per-stage latency
breakdown remain open. Ownership and C2K7F supported-runtime qualification
retain their previous **PASS**.

## Executable acquisition

The original request was `/mnt/bench`. The 717,672-byte release musl ELF
and the auxiliary FAT readback both hash to
`4c916b55d181a6fcf319c2b3f70aa6a7e27fd8f80a1d5af3707b5d70a0d0513e`.
The ordinary measured kernel is the optimized release ELF (292,274,592 bytes,
SHA-256 `f9bf0623ced723b0d61e2354ce33590c938f7eccfb36e4ab60d9ad0b8f6d8dfc`).
The boot banner hardcodes “debug”; Cargo and the ELF digest identify the profile.

The separate release trace replay shows a VFS snapshot mmap of `0xaf368`
bytes, executable OPEN request 92 expiring at 500 ticks (5 guest seconds),
then a failure reply with errno 5, zero token and zero size. The shell
reports spawn failure. The `dispatched` flag only tracks selected storage
and namespace mutations and cannot establish OPEN dequeue time. The
snapshot allocation establishes namespace resolution, execution permission
and size admission; no executable token reached the loader. Both endpoints
enforce a 3 MiB ceiling and one live snapshot/buffer slot per endpoint.
Snapshot reads and subsequent PREADs use at most 4 KiB per chunk. The evidence
does not identify which service, FAT or transport step consumed the budget.
No runtime limit changed. Timing out the host command is a separate event.

The older Compatbench lock contains the previous package version. The ISO
helper also used a development kernel, and the kernel's nested build of
VFS did not inherit the benchmark seed feature. A release build that still
had that packaging gap reproduced `/bin/compatbench` missing at shell
lookup (exit 127), even with the benchmark bytes present in the kernel
image. The tooling now forwards the opt-in to the nested VFS build, uses
release profile, and keeps the original ELF and workload definitions.
The corrected package reached Helios, exited 0, and wrote a report whose
guest ELF hash matches the original. The getpid median was 3.46 µs/op
(IQR 0.12 µs, five batches of 500,000). CPU and filesystem batches fell
below Compatbench's clock-resolution gate; IPC returned ENOSYS at fork.
Packaging recovery is **PASS**; the performance suite is **PARTIAL**.

## Sequential write

The C2K8 trace last reports a complete 1,000-pair Native OPEN/CLOSE timed
batch (sample 4, 3.77 guest seconds). The first outstanding batch is
Native sequential write warmup −2 (seek to zero, then 256 × 4 KiB).
The closed, timed-out disk image shows `native.dat` at 782,336 bytes
(191 × 4 KiB) and no write batch record. That proves partial file growth
and narrows the extent boundary, but cannot identify the last returned
syscall: file growth can precede reply delivery. Helios never launched.
The 150-second shell wait expired; the trace cannot distinguish a stall
from continued slow progress at this point.

Bounded replays completed seven four-page writes per ABI and backend, with
one initial allocation batch and subsequent overwrites. On FAT, the
initial four-write batch and later overwrite batches are retained
separately in the raw samples. These runs rule out an unconditional
first-write stall; they do not clear the 191-page boundary. A focused
follow-up should bracket that boundary with per-write entry and return
records, then correlate FAT allocation, block submit/complete, VFS reply,
and caller wake before proposing any correction.

## Ordinary release measurements

SeaBIOS, QEMU 11.1.3 TCG, `pc`, `max`, two vCPUs, 2 GiB, no NIC, with
fresh 64 MiB FAT32 VirtIO state and auxiliary images using writeback cache.
One boot per backend and five timed batches after two warmups. Files are
under `/state/users/0` for FAT and `/tmp` on the service-owned in-memory root
(the compatibility RAMFS spelling uses the same tmpfs backend).
Each reported value is the median followed by min–max when they differ.
The [ledger](vfs-performance-baseline-recovery-results.json) gives counts and
raw elapsed times. The guest clock advanced in 10 ms steps; short batches
are diagnostic and may span zero clock steps.

| Workload | Native FAT | Helios FAT | Native tmpfs | Helios tmpfs |
|---|---:|---:|---:|---:|
| getpid, µs | 2.50 (2.40–2.50) | 3.10 (2.80–3.20) | 2.50 (2.40–2.60) | 3.00 (2.80–3.10) |
| OPEN/CLOSE, ms/pair | 2.34 (2.19–2.50) | 2.34 (2.19–2.81) | 0.47 (0.47–0.63) | 0.63 (0.47–0.63) |
| Pathname stat, ms | 2.19 (1.88–2.50) | 1.88 (1.88–2.50) | 0.63 | 0.94 (0.63–0.94) |
| Directory enumeration, ms | 1.25 (1.25–2.50) | rewind failed | 0.63 | rewind failed |
| Sequential 4 KiB write, ms | 10.00 (7.50–10.00) | 7.50 (7.50–10.00) | unresolved | unresolved |
| Sequential 4 KiB read, ms | 2.50 | 2.50 (0–2.50) | unresolved | unresolved |
| File sync | returned success; unresolved timing | ENOSYS | raw −17 | ENOSYS |
| CPU recurrence | one tick/batch | zero or one tick/batch | zero or one tick/batch | one tick/batch |

FAT batch rates are descriptive: Native write median about 0.39 MiB/s
and Native read 1.56 MiB/s; Helios write about 0.52 MiB/s. The Helios
read sample includes zero elapsed time, so no throughput series is assigned.
This is guest writeback I/O. Helios directory rewind fails with EISDIR
before getdents, so enumeration itself is **NOT_RUN** in that probe.
The historical Alpine run used Alpine 3.24.4, KVM, `qemu64`, 1 GiB,
and different kernel and benchmark hashes. No parity score combines those runs.

## OPEN/CLOSE attribution and memory

FAT adds about 1.88 ms/pair for Native and 1.72 ms/pair for Helios versus the
in-memory route in these guests. That is a backend/path-associated elapsed
difference, including interactions with queueing and rescheduling. It does
not measure backend CPU time or identify a dominant internal stage. The
source route is syscall dispatch → caller and namespace admission → copied
request and park → Ring-3 lookup/open → validated reply and scheduler wake →
descriptor installation. CLOSE consumes the local descriptor and publishes
the final service close without waiting for settlement. Shutdown confirmed
zero outstanding descriptions and references in both bounded runs. Neither
the global scheduler diagnostics nor the acquisition-only trace decompose
the open pair into dispatch, validation, IPC, wait/wake, service/backend,
publication and closure. That breakdown is **NOT_RUN**.

Both ordinary boots report 483 MiB used after 15 seconds at the authenticated
TTY, 1,765 MiB managed, and zero ZRAM pages, bytes and allocator consumption.
Boot reserves 74,368 kernel-image frames, including 150,571 KiB of embedded
static RAMFS data; the latter are not added again. No separate boot module
is present. Shutdown shows 40,960 bytes DMA retained and zero reclaimed
with both leases settled. Dynamic kernel, userspace, VFS, page table, shared
and reclaimable ownership have no disjoint live census in these runs.
A stabilized logged-in desktop was **NOT_RUN**. A distinct ordinary server
configuration was not established; the headless QEMU display option still
boots the graphical stack and is not a server baseline.

## Replay

Use fresh output directories under `target/vfs-c2k8a/`. Run
`python3 tools/vfs_post_migration_baseline.py RELEASE_ELF OUTPUT --filesystem --bounded fat`
and then the same command with `--bounded tmpfs`. Each launch, probe build,
CSV, memory sample, serial transcript and closed FAT check is retained.
The original attempts remain under `target/vfs-c2k8/`. The acquisition
trace patch and release build log are evidence only; the ordinary source
contains no temporary probes. Run both unchanged ownership guards before
and after replay.

To replay the packaging recovery, build with
`CARGO_NET_OFFLINE=true bash tools/compatbench/sunlight-iso.sh BENCH_ELF OUTPUT_ISO`.
Use the corresponding release kernel ELF with
`python3 tools/vfs_post_migration_baseline.py RELEASE_ELF OUTPUT --benchmark BENCH_ELF --embedded-benchmark --bounded fat`.
