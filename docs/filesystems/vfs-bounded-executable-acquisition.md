# VFS-C2K8D bounded executable acquisition

**PARTIAL.** A single-pass Ring-3 snapshot fixes the reproduced FAT OPEN
timeout for the original 717,672-byte Compatbench ELF. The unchanged
five-second deadline remained in force throughout the replays. See the
[results ledger](vfs-bounded-executable-acquisition-results.json) for
individual verdicts and provenance.

## Snapshot cost

The historical trace located the failure in authenticated executable OPEN.
Snapshot reads continued after OPEN expired at 500 ticks, followed by a
rejected late reply and clean settlement.
[C2K8A](vfs-performance-baseline-recovery.md) ·
[C2K8B](vfs-storage-latency-attribution.md)

The first C2K8D source-built release baseline reproduced the acquisition failure at
1 vCPU. Its attempted shutdown was rejected, and the harness terminated
that guest. A separate diagnostic build replayed the original copy logic
with timestamps and leased-read counters. It allowed the service to
finish and then successfully launched a second FAT executable.

The paired diagnostic runs used SeaBIOS, QEMU 11.1.3 TCG, 1 vCPU, 2 GiB
and fresh 64 MiB FAT32 VirtIO state and auxiliary volumes. Both used the
same 717,672-byte ELF from the preserved C2K8B FAT readback. The snapshot
targets a 512-byte-cluster volume. Other qualification work overlapped
parts of these single-sample runs. Compare the read counts directly and
treat elapsed times as descriptive.

| Observation | Original copy | Single pass |
| --- | ---: | ---: |
| Request enqueue to service dequeue, guest clock | 10 ms | 10 ms |
| VFS snapshot allocation elapsed, 10 ms clock | same tick | same tick |
| VFS snapshot copy elapsed, guest clock | 7,950 ms | 170 ms |
| Leased 512-byte read calls during copy | 126,355 | 2,805 |
| Sector bytes requested during copy | 64,693,760 | 1,436,160 |
| Elapsed TSC cycles inside leased-sector calls | 19,516,924,204 | 380,965,683 |
| Elapsed TSC cycles for the whole copy window | 19,884,751,579 | 393,306,999 |
| OPEN reply | expired at 5,000 ms, late reply refused | accepted |

The sector count includes file data, FAT chain entries and retained-handle
metadata checks. The same 1,402 data sectors cover the payload in both
copies. The old loop issued 176 positional reads inside the service, each
starting its FAT chain walk at the first cluster. Those restarts account
for 123,200 redundant chain lookups. Each read also authenticated the
retained FAT handle by checking the entry location and refreshing the file
stat. Removing 175 duplicate checks saved 350 more sector reads on this
image. The observed reduction was 123,550 requests.

The leased-sector calls account for 98.2% of elapsed TSC cycles before
the change and 96.9% after. At their respective boot-calibrated TSC rates,
these were approximately 7.81 s and 154 ms. This span includes block
syscall validation, VirtIO processing and waits, and descheduling within
the syscall. The trace separates the initial copied-IPC
enqueue-to-dequeue interval from the service copy. An independent split
of block-device processing, block transport and scheduler wait remains
unmeasured. The allocation call and the first copy sample were in the
same guest tick. The existing snapshot is one eager mapping, 176 pages
for this ELF, with zero per-chunk payload allocations. The mapping's
exact allocation CPU time and the subsequent kernel buffer allocation
time were outside this measurement.

## Correction and ownership

Native spawn and exec use the existing authenticated executable source
selector. Helios exec reaches the shared loader path. Ring 3 resolves and
opens the path once, checks execute permission and the size and slot
limits, then copies into its private snapshot. The change supplies the
entire bounded snapshot slice to the same VFS read on the same open
handle. FAT follows the chain once, and tmpfs uses its existing region
read. The namespace lock spans metadata capture and the copy. A
concurrent rename, unlink, replacement, truncate or write therefore
cannot interleave with the copy. After OPEN, the kernel's existing
4 KiB PREAD requests consume the private snapshot and its captured
metadata. Process publication follows existing ELF validation.

The payload ceilings remain 3 MiB per copy and 6 MiB across the service
mapping and kernel buffer. The snapshot is a single bounded capture
followed by the existing authenticated transfer. A short or failed
service read frees the mapping and closes the backend handle. A rejected
late OPEN reply drops the unpublished description. Once the kernel
accepts OPEN, its pre-reserved CLOSE settles the description on completion
or failure. The payload limit bounds the copy work after cancellation.
The existing transfer has at most 768 PREADs, advancing by the full
requested chunk or aborting on error. The before trace observed the
cancelled copy finishing 2.98 guest seconds after expiry. The same guest
reached S5 after a successful launch of a different FAT executable.

## Compatbench

The ordinary 1- and 2-vCPU release guests launched `/mnt/bench` directly
from the authenticated TTY. Serial shows Linux ELF classification,
loading and child publication, followed by exit 0. Their reports recovered
from closed `/state` record the guest ELF SHA-256
`4c916b55d181a6fcf319c2b3f70aa6a7e27fd8f80a1d5af3707b5d70a0d0513e`,
matching the host fixture and closed FAT readback. Acquisition and report
recovery passed. Benchmark scoring remains **PARTIAL**. The observed
clock step was 10 ms and the bounded report applied its clock-resolution
gate. IPC separately reported unsupported fork with errno 38. The
4-vCPU full and reduced-batch runs both published the same ELF but
stopped making visible progress after process startup and produced no
report before host cutoff. A fresh 4-vCPU guest invoked that exact
FAT ELF with zero workload arguments and observed its expected usage
exit. This verifies acquisition and execution at 4 vCPUs. Benchmark
timing at that vCPU count remains **FAIL**.

## Qualification and settlement

The ordinary release kernel was built from the working tree at
`057ac15604b09bdc1e8780875e6b6fdf66665d1d` with
`SUNLIGHT_TRUST_LEGACY_STATE=1` and `native_document_viewer`.
Its SHA-256 is
`ba68e9565db48af74632a7f57367370639461d8d61fce9bf978da1f0ed82e0b4`.
An ordinary rebuild pinned to the original UTC build timestamp
reproduced the complete kernel byte for byte. The embedded VFS service
has SHA-256
`6f76d8c2667ceda3e14f5b3858b89cefb8197319622332b0c05d158b0582d114`.
The ledger includes compiler, QEMU and diagnostic artifact provenance.

The ordinary guest runner uses the existing Native and Helios shared
namespace fixtures. The executable copies under `/tmp` are created
with execute permission by an authenticated Native installer. Fixture
execution checks use the existing persistent state test data or
mount observation, so acquisition from tmpfs is independent of tmpfs
file sync. Both FAT near-limit fixtures contain 3,145,727 bytes. The
3,145,729-byte fixture is rejected, then the near-limit Helios ELF
launches successfully. Another pair of workers contends for the same
near-limit source and checks that one attempt fails, one completes and a
subsequent attempt succeeds. The closed-image check compares FAT fixture
bytes against the seeded payloads, in addition to the read-only FAT
consistency checks.

The 1-vCPU run completed before the 2- and 4-vCPU attempts.

| Ordinary acceptance | 1 vCPU | 2 vCPUs | 4 vCPUs |
| --- | --- | --- | --- |
| Native and Helios from authoritative FAT and tmpfs | PASS | PASS | PASS |
| Both near-limit FAT ELF fixtures, oversize refusal and reuse | PASS | PASS | PASS |
| Concurrent slot contention and subsequent acquisition | PASS | PASS | PASS |
| Original Compatbench FAT acquisition | PASS | PASS | PASS |
| Compatbench report recovered from closed FAT | PASS | PASS | FAIL |
| Orderly S5 and both closed FAT checks on the acquisition replay | PASS | PASS | PASS |

At each passing pre-S5 census, descriptions and references were zero,
both leases were vacant, and both parents had zero pending blocks,
mapping users, flush work, retained data and unresolved obligations.
Each retained 20,480 DMA bytes, for 40,960 total and zero reclaimed.

In the corrected diagnostic guest, the authenticated worker was killed
after its executable OPEN was dequeued and its snapshot mapping created.
Request 98 finished its bounded copy and its reply was refused. The
worker reaped with exit status 137 and no Compatbench child was
published. Request 104 opened the same FAT ELF successfully and the
benchmark reported the expected digest. Shutdown recorded zero
descriptions, references and storage obligations, then reached S5.
Both closed FAT checks passed.

The 1-vCPU allocation diagnostic injected a single ENOMEM at the
snapshot mapping boundary after the service snapshot slot had been
acquired. Service backend handles returned to 4, VFS VM regions stayed
at 6, VFS-owned frames stayed at 22,460, and descriptions and references
stayed at zero. The next OPEN of the same executable succeeded and
temporarily raised the census to 5 handles, 7 regions and 22,636 frames,
matching one 176-page mapping. Compatbench then exited zero, S5 settled
both parents, and both closed FAT checks passed. The injection exercises
the allocation error return and its cleanup. Physical allocator
failure partway through eager mapping is a separate case.

A retirement diagnostic exited VFS after copying 4,096 bytes and before
replying to OPEN. The caller failed closed and published no child. The
service reaper reclaimed 22,645 user frames and 52 page tables and
measured zero remaining VFS-owned frames. The shutdown census observed
zero descriptions, references and pending block operations, but both
parents still held active leases in `Retiring` with unresolved obligations.
Retirement settlement is **FAIL**, and same-guest reacquisition and
orderly S5 are **BLOCKED** in this fault run. The host stopped the
disposable guest after the guard rejected shutdown. Both closed-image
FAT checks passed. This is a separate result from the already-qualified
C2K8C5 service-loss fixture.

The hosted copied-channel acquisition test checks exact bytes and ELF
plans through the current limit, changes the source by rename, truncate,
write and replacement between snapshot reads, and verifies cancellation,
kernel reserve failure, rejected OPEN, short PREAD, and registration
withdrawal. It checks handle and copied-publication settlement. FAT
and tmpfs lifetime suites also passed. A live writer changing a FAT
executable during acquisition and a full per-stage kernel and service
allocation census remain **NOT_RUN**.

Ordinary, isolated-I/O and service-loss release builds and the
no-default-features check passed. The focused suites passed with
14 FAT, 133 filesystem, 104 VFS with authenticated features, 10
allocator and directory, 226 kernel library, 122 copied-channel and
lifecycle, and 21 parallel descriptor tests. The early hosted service
runs without both required candidate features kept their failed log.
Both unchanged ownership guards reported zero findings before and
after. C2K7F and C2K8C5 keep their historical acceptance.

## Evidence

Local raw artifacts are under `target/vfs-c2k8d/`. The ordinary guest
replay, fault replays, temporary instrumentation scripts and patches,
build logs, serial transcripts, benchmark reports, raw images and
filesystem check logs are retained there. The ordinary passing runs are
`final-1`, `final-2` and `final-4-acquire`. Historical C2K8A and C2K8B
runs remain in their original directories. Use fresh output directories
for replays.
