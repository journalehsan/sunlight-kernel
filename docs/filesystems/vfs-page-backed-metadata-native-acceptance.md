# VFS-C2K8C5 native allocation lifecycle acceptance

**PASS** for Native rollback and the matched 1-, 2- and 4-vCPU matrix.
VFS resources and observed IPC settled at every required checkpoint.
System-wide IPC accounting remains **PARTIAL**.

This qualification extends [C2K8C4](vfs-page-backed-metadata-lifecycle.md).
The [results ledger](vfs-page-backed-metadata-native-acceptance-results.json)
records the artifact hashes, per-guest verdicts and raw counter samples.
Raw guest logs, closed FAT images, build logs and diagnostic source
snapshots are under `target/vfs-c2k8c5/`.

## Native allocation rollback

**PASS** at 1 vCPU. An authenticated shell launched the Native ABI
fixture. It used ordinary OPEN, WRITE, SEEK, READ, UNLINK and CLOSE
through the kernel's copied file transport into the Ring-3 VFS. Its
writes exercised the same frame-allocation boundaries as the hosted
test. The Native raw ENOMEM result is `-13` and the service reports
errno 12. The following values are absolute guest counters. Each
failed write preserved the prior extent and contents byte for byte.
Every retry grew the file, checked its new EOF and read back the
appended byte, including zero fill across the gap in the index case.

| Injection | Data / metadata pages before and after failure | Data / metadata pages on retry | Occupied slots before / on retry |
| --- | ---: | ---: | ---: |
| Metadata frame at the 255-page boundary | 258 / 4 | 259 / 5 | 262 / 264 |
| Data frame after metadata preparation | 258 / 4 | 259 / 5 | 262 / 264 |
| Second data frame after appending a provisional page across the segment boundary | 258 / 4 | 260 / 5 | 262 / 265 |
| Chunk mapping result when all three chunks were full | 379 / 5 | 380 / 5 | 384 / 385 |

The chunk failure exercises the service's actual new-chunk error path by
substituting ENOMEM at the 512 KiB mapping call. The retry makes the real
mapping and adds exactly one VFS VM region and 128 owned frames. This
case qualifies service-side rollback when the mapping fails. Kernel
mmap failure internals are outside this fixture's scope.

Every failure preserved the occupied slots, mapped chunks, VM regions
and VFS-owned frames sampled before the write. Each unlink and final
close returned to three data pages, three metadata pages, six occupied
slots in one chunk, six VM regions and 22,472 VFS-owned frames.
VFS heap state returned to 22 live allocations and 108,368 backing
bytes, and both backend handles matched baseline. S5 and both closed
FAT checks passed. The closed auxiliary image's fixture matched the
seed executable byte for byte.

The first launch was blocked by the sandbox's QMP socket restriction.
The next launch reached the allocation fault and exposed the fixture's
use of the Linux raw ENOMEM value. The acceptance run used the Native
ABI value from the existing kernel and libc definitions.

## Diagnostic build and ordinary artifacts

The fixture reuses the C2K8C4 build-time source overlay, authenticated
guest runner and missing-OPEN census. The overlay scopes frame fault
budgets of 0, 1 and 2 and the chunk failure to the dispatch of marked
WRITE payloads. The frame budget and chunk flag reset immediately after
dispatch. The build has no new syscall, IPC opcode, allocator, ownership
route or scheduler policy. Ordinary builds use the restored source.

The diagnostic images and three release variants each contain an exact byte
match of their separately built VFS ELF. The ordinary kernel and its embedded
VFS are byte-identical to the C2K8C4 artifacts. The ordinary, isolated
I/O and service-loss variants all embed the same ordinary VFS ELF and
contain zero C2K8C5 fault or census signatures. Only the diagnostic
images contain the probes. The fixture's source overlay was reproduced
and restored byte for byte against the archived build inputs.

The reproducible fixture sources are in
[tools/vfs-native-acceptance](../../tools/vfs-native-acceptance/).
From the repository root, apply `instrument.py apply`, build
`sunlight-kernel` in release mode with `native_document_viewer`, and
save the kernel as `target/vfs-c2k8c5/diagnostic.elf` before running
`instrument.py restore`. Use `SUNLIGHT_TRUST_LEGACY_STATE=1` and
`SOURCE_DATE_EPOCH=1795996800` for the recorded builds. With
`PYTHONPATH=tools`, run `rollback.py <new-run-name>` first, then
`matrix.py <cpus> <A|B|C|D> <attempt>` for each matrix cell.
The runners need QEMU local QMP sockets and the existing integrated
guest runner dependencies. Each invocation requires a fresh run directory.
For the supplemental IPC replay, pass `--ipc` to both source overlay
commands, save the diagnostic kernel as `target/vfs-c2k8c5/ipc.elf`,
and pass `--ipc` to `rollback.py`.

## Matched growth and concurrent allocation

| Case | Workload | Live data | 1 vCPU | 2 vCPUs | 4 vCPUs |
| --- | --- | ---: | --- | --- | --- |
| A | Native alone | 16 MiB | PASS | PASS | PASS |
| B | Helios alone | 16 MiB | PASS | PASS | PASS |
| C | Native then Helios | 32 MiB | PASS | PASS | PASS |
| D | Helios then Native | 32 MiB | PASS | PASS | PASS |

Each cell runs in a fresh authenticated guest of the diagnostic image.
The growth programs use the C2K8C4 checkpoints at 256, 512, 1,024, 2,048
and 4,096 pages per file. The independent verifier is a newly loaded
executable on the auxiliary FAT mount. It reads each still-live file
through Native file calls, compares every byte and checks EOF. Each cell
then runs two concurrent Native and Helios cycles. Both processes grow
and independently verify a 2 MiB file. Barriers keep both files live
through the peak census and readback. The processes then truncate,
verify data through the retained descriptions after unlink, and close.

| Phase | Data pages above baseline | Metadata pages above baseline | Occupied slots above baseline | Added VM regions | Added VFS-owned frames |
| --- | ---: | ---: | ---: | ---: | ---: |
| Isolated 16 MiB peak | 4,096 | 17 | 4,113 | 32 | 4,096 |
| Mixed 32 MiB peak | 8,192 | 34 | 8,226 | 64 | 8,192 |
| Concurrent 4 MiB peak in each cycle | 1,024 | 6 | 1,030 | 8 | 1,024 |
| Post-cleanup settlement | 0 | 0 | 0 | 0 | 0 |

The pool vector retains capacity for 64 chunk records after an isolated
peak and 128 after a mixed peak. The mapped pool settles to one chunk
with six occupied slots. Both concurrent cycles settle at the same heap
backing and live allocation counts within each run.

All 12 guests completed ACPI S5 with zero unresolved storage ownership
obligations and zero final file descriptions and references. Both closed
images passed independent `fsck.fat -n` in each run. The state volumes
reported an uninitialized free-cluster summary and exited successfully.
The auxiliary executables and script matched the seed bytes, and the
state CSVs matched the workload checkpoints. The existing device DMA
reservations retained 40,960 bytes per guest.

The initial 1-vCPU mixed-order runs completed peak readback and one
concurrent cycle before the 360-second host shell watchdog expired.
The replays used the same diagnostic image and workload with a
900-second host watchdog. The ledger retains both initial failures.

## Observed IPC scope

The census samples copied stat, file, chdir and spawn state, descriptions
and references, and the VFS process's inbox, reply slot, active reply
target and deferred reply targets. It also enumerates endpoints owned by
the VFS PID and counts their queued messages and caller waiters. The
deliberately missing OPEN contributes one in-flight copied file request.
Every rollback settlement had zero descriptions, references, inbox
entries, generic replies, reply targets, deferred reply targets, endpoint
messages and endpoint waiters. The remaining file request was the
sampling OPEN. The pre-S5 shutdown inventory independently checks
descriptions, references and storage ownership.

A second 1-vCPU rollback run used the existing best-effort PID-reference
counter across IPC shards. It also counted unsent and delivered remote
namespace frames and pending remote caller retirements from the Ring-0
registration state. All four counters were zero at all 17 samples,
including each failure and retry. The supplemental guest passed the
same rollback, shutdown and closed FAT checks.

Broad IPC accounting is **PARTIAL**. The phase samples cover the VFS PID
and its owned endpoints, copied VFS transport tables, and the independent
shutdown inventory. The extended PID-reference and remote namespace
counters cover the supplemental rollback run. Full peer-owned endpoint
activity and IPC backing memory remain outside the census. Endpoint
message counts cover entries in the queue. Global free frames also
track unrelated processes. The pool bitmap, region ledger and PMM owner
count are the direct VFS settlement measures.

## Regression

Both unchanged ownership guards passed before and after qualification.
The strict guard found zero Ring-0 VFS ownership references and the
no-growth guard found zero additions.

The focused hosted runs passed 133 filesystem tests, 101 VFS service
tests, 10 libc allocation and allocation-failure tests, 122 registration
tests and 226 kernel library tests. All 21 descriptor tests passed with
parallel execution enabled. The ordinary, isolated I/O and service-loss
release builds and the kernel no-default-features check passed.

The supported single-protected-`/state` runtime retains its C2K7F
**PASS**. The C2K8C4 retirement result remains **PASS** for a 2 MiB live
file and zero frames owned by the retired VFS PID after reap.
[C2K7F supported runtime qualification](vfs-supported-runtime-smp-qualification.md)

FAT executable OPEN timeout and storage latency attribution remain
separately pending. STACK-2 and D3 fault restoration were **NOT_RUN**.

**PASS** means evidence met the criterion. **PARTIAL** means evidence
covers part of the scope. **FAIL** means an attempted check missed a
criterion. **BLOCKED** identifies an unmet prerequisite. **NOT_RUN**
identifies a check without a qualifying execution.
