# HELIOS-QT-17: exact runtime reference settlement

**PARTIAL.** The unchanged QT-16 release reached ACPI S5 with zero service descriptions and references on a fresh authenticated replay. Three further runs of the release with reference tracing also passed. The historical one-reference failure did not recur, so its owner and acquisition origin remain unverified. No ownership correction was made, and the shared mapping gate remains blocked.

Evidence is under `target/helios-qt-17`. The replay used the original boot and data images with snapshot overlays, saved OVMF variables, one vCPU and KVM. The trace build used ordinary release features and a temporary retain/release trace, removed from the source tree afterward. Its patch is preserved as `reference-trace.patch`. The guest driver required the pre-S5 marker and QEMU exit status zero.

| Boundary | Evidence from the instrumented KVM replay |
| --- | --- |
| Before deployment | No outstanding service description at entry to the traced deployment sequence. |
| First publication | Epoch 1 token 2 (input) and token 3 (staging description for object 624), one reference each. Owner attribution follows the open order in bootstrap init's `runtime_resource::deploy`. |
| Replacement with old FD live | Token 4 opens the replacement input, token 5 opens its staging description, and token 6 opens the reader for the replacement object 625. Token 3 stays live. |
| Retirement and final closure | Tokens 6 and 5 reach zero before the lifecycle success message; tokens 4, 3 and 2 follow. The service reports final object closes for 625 and 624. No separate reference snapshot was taken at the retirement acknowledgement itself. |
| Process exit and reap | The deployment routine runs inside persistent init and returns after closing its FDs. The separate application-origin denial probe exits zero and is reaped (PID 36 in the traced KVM run). |
| Shutdown | Zero descriptions and references at admission and pre-S5. Both storage parents become Vacant, with no active lease, pending blocks, mapping users, pending flush or unresolved obligations. Each retains 20,480 bytes of transport DMA. |

In source, the descriptor table owns references acquired by open, duplication, and committed descriptor copies; private service mmap has a separate retain/release path. The shutdown admission path checks both the kernel description census and pending file publications. A count of one in the historical log does not distinguish a live FD from an off-table owner. The new traces balance the fixture references, but cannot identify the slot, token, epoch, PID, FD, pending operation or owner of the historical reference. A failing-run capture must correlate the live rows with process, pending-child and thread tables, retained mapping contexts and file publications at shutdown admission.

Tmpfs returned one inode, five data slots and one index slot per generation. Totals moved from (624, 13, 5) to (623, 8, 4) to (622, 3, 3). The provider assigns slots from a bitmap in 128-page private anonymous chunks. Clearing a bit makes the slot reusable; it triggers a chunk unmap only when the last occupied bit clears. The trace records the 512 KiB provider mapping, but does not provide a physical frame census, prove that any individual close returned a frame to PMM, or rule out unreachable frames. Separate boot replays establish repeatability of the slot result. Repeated deployment in the same guest and bounded physical growth remain unqualified.

Both unchanged ownership guards and the focused serial host suites passed (kernel 228, filesystem 139, IPC 176). Dynamic musl and private DSO probes returned 42 and 42, missing DSO returned 127, and default, blocked and ignored SIGABRT cases returned 134. Memfd and independent Wayland results remain historical QT-16 passes; neither was freshly rerun. Historical boot-root host failures, parallel accounting failure, RAMFS entry limit, consecutive large mapping timeout, incomplete allocator census and the QT-16 shutdown failure remain recorded.

Immutable shared mapping is **BLOCKED** pending exact settlement qualification. Its generic fixture and Qalculate are **NOT_RUN**, including the 18,664-byte plugin mmap and first frame. See the [results ledger](helios-qt-runtime-settlement-results.json).
