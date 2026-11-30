# VFS-C2K8: Post-migration engineering baseline

The Ring-3 ownership migration and the supported C2K7F runtime remain **PASS**.
The engineering baseline is **PARTIAL**. The [results ledger](vfs-post-migration-baseline-results.json)
contains individual run verdicts, raw samples, and provenance. No runtime
code or ownership guard changed.

## Source and artifact sizes

| Source snapshot | First-party Rust | Kernel Rust | Non-kernel Rust | Kernel share | Kernel : non-kernel |
| --- | ---: | ---: | ---: | ---: | ---: |
| Before first VFS registration, `0ce12cad2` | 556,442 | 83,794 | 472,648 | 15.06% | 1 : 5.64 |
| Before ordinary cutover, `c4dd8de86` | 639,086 | 118,048 | 521,038 | 18.47% | 1 : 4.41 |
| Post-migration, `3892c49d3` | 637,895 | 115,903 | 521,992 | 18.17% | 1 : 4.50 |

Historical counts are fresh measurements of real Git archives with the same
`count-lines.py` in filesystem mode. The current Git-mode and filesystem-mode
Rust results agree. Non-kernel code includes userspace, shared crates and tools;
the ratio does not isolate deployable userspace. Since immediately before
cutover, kernel Rust fell by 2,145 lines, non-kernel Rust grew by 954 and
first-party Rust fell by 1,191. The longer interval includes unrelated work.

The cutover retired legacy kernel namespace, filesystem and descriptor
producer paths. Namespace resolution and mutation, persistent descriptions,
runtime FAT attachments and filesystem metadata now use the existing VFS
service. Ring 0 still validates provenance and block extents, supplies
authenticated IPC and privileged storage transport, and integrates descriptors,
loading, mappings and shutdown. New routing, admission, settlement and
regression code also contributes to the diff. The line deltas are net changes;
there is no measured count of lines transferred verbatim or split by purpose.

| Artifact | Bytes | After separate `strip --strip-all` |
| --- | ---: | ---: |
| Development kernel ELF | 323,860,336 | 292,602,424 |
| Release kernel ELF | 292,274,592 | 292,274,592 |
| Embedded VFS service ELF | 89,133,616 | 89,132,216 |
| Original boot wrapper ISO | 332,591,104 | — |
| Release measurement ISO | 296,484,864 | — |

Builds used the existing trusted-state opt-in. The release Cargo invocation
reused the cached ELF, byte-identical to the qualified C2K7F ELF. Cargo build
profiles and ELF hashes establish profile provenance: the kernel's serial
`profile=debug` banner is a literal in the source. The embedded VFS service
size comes from the exact byte sequence found in the measured release kernel.
The ordinary ISO boot log reports no initrd module; there is no standalone
compressed bootstrap archive in this configuration. The historical
[compressed boot prototype](../memory/compressed-boot-resource-module-results.json)
measured an 86,389,346-byte module with a different image and resource layout.
Its binary and memory totals are not comparable to this ordinary build.
No matching pre-migration ELF, ISO, stable memory, or boot timing series was
found; no before/after delta is assigned for those metrics.

## Boot and memory

Measurements use the ordinary graphical login followed by the authenticated
TTY shell. They do not qualify a logged-in desktop or a separate server
configuration. Host elapsed time starts immediately before QEMU launch and
uses first observation of serial markers with a nominal 50 ms poll interval.
Markers in one poll can share a timestamp. Kernel initialization ends at
`[PROC] Entering scheduler`; base service timing ends at spawn-pass completion,
not at individual service readiness. Login readiness is the TTY marker;
authenticated readiness is shell capability lookup. The latter includes
the runner's input schedule; the ledger also records login input start.
The clean control summaries exclude the benchmark guest and any run that
did not pass shutdown and both closed FAT checks.

QEMU 11.1.3, TCG, default PC machine, `max` CPU, 2 vCPUs and 2048 MiB,
no NIC, optical Limine boot. SeaBIOS and OVMF are separate groups. Each
guest receives fresh 64 MiB raw FAT32 VirtIO volumes; the protected volume
is `/state`, the ordinary auxiliary volume is `/mnt`. The ledger records
each launch command, observed firmware, timing samples, median and range.

| Milestone | SeaBIOS median (range), seconds, n=2 | OVMF median (range), seconds, n=3 |
| --- | ---: | ---: |
| Kernel entry | 20.056 (18.903–21.209) | 20.591 (20.492–20.690) |
| Kernel initialization complete | 20.358 (19.205–21.512) | 20.945 (20.796–20.994) |
| VFS registration | 20.410 (19.256–21.563) | 20.996 (20.897–21.095) |
| Authoritative root | 20.511 (19.357–21.664) | 21.098 (20.948–21.146) |
| Required mounts | 20.688 (19.510–21.866) | 21.300 (21.151–21.399) |
| Base service spawn pass | 21.067 (19.914–22.220) | 21.708 (21.505–21.753) |
| Login ready | 20.612 (19.459–21.765) | 21.199 (21.049–21.298) |
| Authenticated shell | 28.287 (27.135–29.439) | 28.934 (28.729–28.975) |

All five controls passed orderly shutdown and read-only FAT checks. A
filesystem probe guest overlapped parts of the second BIOS control and
first OVMF control. Keep these host timings descriptive; the sample count
and overlap do not establish a firmware performance difference.

The native `free` command reports whole MiB of PMM-managed memory. It samples
once after shell readiness and again after 15 seconds with no scripted
workload after the first probe pair. The command itself runs as a process.
The serial boot PMM totals and the ZRAM status prefix are also preserved.
The stabilized BIOS controls reported 1,765 MiB managed, 483 MiB used and
1,281 MiB free; OVMF controls reported 1,759 MiB managed, 483 MiB used and
1,275 MiB free. Both groups reported zero ZRAM pages, compressed payload
and allocator consumption. These separately rounded values need not add
to the rounded total.

| Accounting item | Evidence and limit |
| --- | --- |
| Kernel image | BIOS boot reserved 74,368 frames. This is included in managed allocations, and is not the full kernel footprint. |
| Bootstrap and RAMFS | BIOS logged 150,571 KiB of static RAMFS file data embedded in the kernel image and no second retained boot-image copy. Do not add static bytes again. Runtime RAMFS metadata and mutable backing were not isolated. |
| Storage DMA | Passing shutdowns retain 20,480 bytes per parent, 40,960 total, and reclaim zero. This is a shutdown census, not a stabilized-runtime sample. |
| Userspace, live VFS, kernel dynamic, page tables and shared memory | No complete simultaneous owner census was captured. Process teardown counts are not a live snapshot. |
| Reclaimable versus retained | No complete loader and runtime allocation census. ZRAM allocator occupancy and shutdown DMA above cover only those owners. |

## Performance and open evidence

The primary release image is `f9bf0623ced723b0d61e2354ce33590c938f7eccfb36e4ab60d9ad0b8f6d8dfc`.
Debug was sized only. Compatbench used a stamped static musl ELF and a
readback-verified auxiliary FAT fixture, with two warmups and five requested
samples. Its attempt **FAIL**ed before the executable ran: serial reported
`authenticated source acquisition failed: /mnt/bench`, the shell exited 1,
and subsequent shutdown settlement was rejected before the host timed out.
There was no report or guest hash. The build and run commands, ELF size,
host digest, serial log and failed extraction are preserved under
`target/vfs-c2k8/bios-2` and its parent. This reproduces the observed failure
on the measured image without assigning a cause. No CPU score or timing is
inferred from it. The [historical Alpine comparison](../audit/benchmark/environment.json)
used a different image and topology; Alpine was **NOT_RUN** here.

The standalone measurement probe requests two warmups and five timed batches
per workload for Native and Helios. It measures getpid, paired open and
close, sequential 4 KiB reads/writes, pathname stat, directory enumeration
and file sync. Helios enumeration includes resetting the directory offset;
Native uses its pathname API. Raw records hold operation ID, sample index,
operations, bytes per operation, elapsed nanoseconds and return status.
See the ledger for results and omissions. I/O measures the guest filesystem
path and configured QEMU cache; sequential writes are timed separately from
file sync and are not a durable throughput measurement.

The initial standalone probes failed to create scratch files on the auxiliary
volume (Native raw `-9`, Helios `-30`). The retry used the established
`/state/users/0` fixture and recovered all five Native `getpid` samples:
**3.70 µs/op** median (2.50–4.80). Paired Native open and close measured
**3.79 ms/pair** (3.73–3.94). These observed batches passed their sample
gates, but are from one release guest. There was no record for the next
workload, sequential write, before the 150-second command timeout.
Native read, stat, enumeration and sync did not produce samples. The
serial log contains no Helios probe launch during the retry and the host
also timed out waiting for orderly shutdown. The full performance baseline
remains **PARTIAL**. The first incomplete operation, error text, raw CSV,
and exact replay inputs are preserved under `target/vfs-c2k8/bios-fs-retry`.

## Closure and deferred qualification

| Item | Verdict |
| --- | --- |
| Ownership migration and unchanged strict and no-growth guards | **PASS** |
| [C2K7F integrated supported runtime](vfs-supported-runtime-smp-qualification.md), 1/2/4 vCPUs through authenticated workloads and S5 | **PASS** |
| Dual protected `/boot` and `/state` | **BLOCKED** by verified boot-media provenance |
| Btop 1.4.5 | **PARTIAL**: valid mountinfo with zero optional fields can be skipped; independent mount probes and `/mnt` capacity passed |
| Exact per-Btop acquisition buffers, descriptions and references; historical theme-directory trace | **NOT_RUN** |
| Same-process Btop withdrawal refresh at 2 and 4 vCPUs | **NOT_RUN**; C2K7F passed relaunch at all counts and refresh at 1 vCPU |
| tmpfs and three-layout partition restart fixture ports | **PARTIAL** |
| [Earlier Native C/C++ matrix](vfs-native-c-cpp-regression-closure.md) | **PASS** historically, 94/94; fresh reruns **NOT_RUN** |
| [Broader hosted libc](vfs-final-production-qualification.md) | historical **FAIL** and serial secret-store stall; fresh rerun **NOT_RUN** |
| Isolated mapping and mount observation; desktop and server measurements | **NOT_RUN** |
| D3 fault restoration | **NOT_RUN**; existing prerequisites stay open |

Use fresh output directories for replays. Build with
`SUNLIGHT_TRUST_LEGACY_STATE=1 cargo build --offline --locked -p sunlight-kernel --release`
after provisioning the ordinary embedded inputs. Run
`python3 tools/vfs_post_migration_baseline.py RELEASE_ELF OUTPUT_DIR`
with the ordinary wrapper ISO at `target/sunlightos.iso`; add
`--firmware /usr/share/edk2/x64/OVMF.4m.fd` for UEFI, `--benchmark BENCH_ELF`
for compatbench, or `--filesystem` for the standalone probe. Run one guest
at a time for comparable measurements. Use the
[compatbench build recipe](../../tools/compatbench/README.md); for this run
the checked-in lock rejected `--locked`, so the build used a copied source
and a locally regenerated lock with `--offline`. Both versions, the build
logs, and the exact command inputs are retained. Run
`python3 tools/audit_vfs_cutover.py` and its `--no-growth` variant before
and after. Preserve failed run directories.
