# HELIOS-QT-19: post-lifecycle reference settlement

The baseline is [QT-18](helios-qt-immutable-shared-mmap.md). Its 100 completed
cycles, 200 destroyed inodes, and one retained provider chunk (6 occupied and
122 reusable frames) remain **PASS**. The replay workload uses that cycle
sequence to reach the shutdown under investigation.

QT-18's original failing guest last reported zero descriptions and references
at final close (token 497, serial line 2954). After login and all eight
regression probes, shutdown admission reported one description and one
reference (line 4182). Both leases were still active and shutdown was rejected.
The capture does not identify when the live reference appeared within that
interval.

The QT-18 owner replay also reached zero at final close (line 2954) and
completed the denial, retired path and dynamic musl probes. Its last record is
`/mnt/muslprobe -> 42` (line 3950). It has no shutdown request or admission
snapshot; the driver and QEMU logs are empty. The reason the capture ended is
unrecorded. No owner, slot, token or epoch can be inferred from this run.
The originals are under `target/helios-qt-18`; the preserved evidence hashes
are in `target/helios-qt-19/qt18-evidence.sha256`.

The matched KVM guests use the QT-18 owner image, one vCPU, and the same state
and auxiliary images under snapshot overlays. The driver can stop at a
specified probe count, with zero selecting ordinary login alone and eight
preserving the original workload.

| Phase | Result | Evidence under `target/helios-qt-19` |
| --- | --- | --- |
| A: shutdown before login | **FAIL** | `phase-a/serial.log:2959`: zero references; five queued closes at admission. |
| B: login, then shutdown | **FAIL**, reproduced twice | `login/serial.log:3862`, `login-saved/serial.log:3865` |
| C: isolated regression probes | **NOT_RUN** | B shows that the probes are unnecessary to reproduce the live reference. |
| D: full workload | **FAIL** | `full/serial.log:4234` records zero descriptions and references, but settlement is rejected. |

Both B runs retained slot 0, token 526, epoch 1, refs 1, owned by Vortex
Shell FD 3 (PID 34, incarnation 81, address space generation 84).
The traced B run opened `/var/sunlightos/wallpapers/wallpaper.simg`
at line 3829, before any regression probe. Shutdown admission saw the
same descriptor and replied READ request 33656 at lines 3923–3925.
The owner performed the exact final close at line 3926. The first
demonstrated divergence is shutdown reaching admission while the live
reader still owns its FD; there is no demonstrated missing release.

The traced D run closed the same token before wallpaper decode finished
(`trace-full/serial.log:3942`), completed all eight probes and reached
normal ACPI S5 with zero descriptions and references and both leases
released (lines 4374–4391). The matched D failure without extra tracing
had zero references at admission, but no pending publication census.
That failure remains unexplained. Neither B nor the failing D settled
either storage lease.

A used an opt-in init build to request orderly shutdown immediately
after the final cycle. At admission init (PID 1, incarnation 49,
address space generation 24) had five undispatched CLOSE publications
for epoch 1 tokens 501 through 497, despite a zero kernel reference
census. That is direct evidence that final descriptor removal can
precede transport settlement. VFS subsequently destroyed the last two
retired inodes, but the attempted shutdown did not settle either lease.
This does not establish the pending state of the failing D run.

The diagnostic build with `SUNLIGHT_QT19_TRACE=1` records up to 192
non-bootstrap open and final-close events and the occupied file publication
slots at shutdown admission. It leaves release and admission behavior intact.
No ownership fix was made. Repeated full-workload shutdown qualification
remains **FAIL**; the traced pass does not qualify a correction. Immutable
`MAP_SHARED` remains **BLOCKED** and Qalculate is **NOT_RUN**.

Both unchanged ownership guards and focused serial host suites passed
(kernel 228, filesystem 139, IPC 176). Independent Wayland and memfd settlement
retain their QT-18 results. The historical QT-16 reference failure remains
separate and unidentified. The earlier parallel accounting and boot-root
failures, RAMFS entry limit, consecutive large mapping timeout, and incomplete
allocator census remain tracked in the [QT-18 ledger](helios-qt-immutable-shared-mmap-results.json).
