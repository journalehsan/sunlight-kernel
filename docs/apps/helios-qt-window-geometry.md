# HELIOS-QT-38: XDG window geometry

The ring-3 Wayland server decodes object-local opcode 3 (24 bytes) as four
signed 32-bit integers. Each xdg surface owns its pending rectangle. On
commit, the last request wins and the server intersects it with validated
surface bounds using widened arithmetic. Without an explicit request the
geometry follows the surface bounds. An explicit effective rectangle stays
latched across buffer replacement. The server snapshots pixels from the SHM
layout, translates the crop and input region by the effective origin, and
changes native client size without requesting a new desktop position.

Evidence paths below are relative to `target/helios-qt-38`.

| Gate | Result | Evidence |
| --- | --- | --- |
| Geometry fixture | PASS | Alpine libwayland client PID 44 exited 0. `qualification/serial.log:2616` onward: default 256×160; two setters before one commit produced [8,4,240,150]; [-8,-4,256,160] clamped to [0,0,248,156], retained on replacement. Separate connections checked zero and negative width protocol errors. |
| QT-37 lifecycle edges | PASS | PID 43 exited 0 at line 2392. The sizes fixture committed twice before dispatching the first configure and destroyed each role with a pending surface callback. |
| Independent SHM and regions | PASS | Both fixture scanouts captured; region client PID 42 exited 0 at line 1992. These frames do not belong to Qalculate. |
| Host validation | PASS | Three geometry and three region tests; 242 lifecycle, 176 IPC unit, nine integration and 277 UI unit tests. Both ownership guards reported zero findings. Atomic preservation on invalid geometry was host-tested after packaging the guest. |
| Display suite | FAIL | 85 passed; same six failure names as QT-37. |
| Independent simultaneous explicit geometries, physical translated hit testing and offset-only desktop position | NOT_RUN | Size isolation and fixture roundtrips alone do not establish these gates. |

The first combined driver undercounted completed fixtures: its initial count
included both finish and termination lines, while its final count included
only finish lines. The guest had already recorded a successful geometry exit.
The application replay uses the corrected counter.

**Application: BLOCKED in qualification.** The unchanged candidate on the
auxiliary disk has SHA-256
`28654b15b6ff7cc1cec7e95f0aa7848dd2473f57cbdab819149807d4f68643ac`.
It launched as PID 43 in the authenticated desktop. The driver timed out
waiting for process exit while the guest log still showed library mapping
and resource activity (`application-driver.log`, `application/serial.log`).
There is no candidate geometry request, new protocol rejection, calculator
SHM submission or first frame in this capture. The QT-37 request's four
arguments remain unknown. Candidate ledger peak, object and backing
settlement, lease releases, S5 and clean QEMU exit are unqualified.

## HELIOS-QT-39: startup replay

QT-38's watchdog had two successive 180-second waits after process creation:
one for a commit or exit, then one for an exit marker. The second expired
at runtime-publication-guest.py:225. The driver's finally block sent SIGTERM
to QEMU; application/qemu.log confirms the signal. There was no surviving
guest or guest exit record. The final PID-attributed operation is the commit
at application/serial.log:4707: fd 3, offset 0, read-only private mapping at
0x10066e6000, span 191827968, 190973792 file bytes. These sizes and address
match the previously identified LLVM library. This is kernel-side mmap
completion, not a trace of the last userspace syscall return. No candidate
Wayland request was recorded. Subsequent QT27-CLOSE lines are VFS File::drop
observations without caller identity; they cannot establish PID 43's state
at timeout. Dependency loading is demonstrated, but a time split among XML,
IPC and loading, or a runnable/blocked verdict at termination, is unavailable.

QT-39 uses separate snapshot overlays, the QT-38 replay kernel and the
same candidate (SHA-256 verified directly from aux.raw). The previous
successful QT-37 trip to the protocol boundary took about 13 minutes from
the independent frame captures. For this replay, checkpoints sample every
30 seconds; inspect after seven minutes without a new candidate milestone
or twenty minutes total after starting the observer. Repeated global VFS
counts do not reset this policy. Evidence is under target/helios-qt-39.

**Application: FAIL at attach, first frame BLOCKED.** PID 42 completed the
LLVM reservation and the later 110206976-byte executable view. At the
570-second observer checkpoint it had bound Wayland globals; by 600 seconds
the main process had exited -1. application/serial.log:10630 records the
configure acknowledgement, then xdg object 8 setting [0,0,378,291]. The
setter accepted the pending geometry. Before any corresponding surface
commit, the server disconnected with "unknown attachment". In protocol.rs
the acknowledged wl_surface.attach arm (opcode 1, 20 bytes, offsets both
zero) looks up the buffer word in the connection's buffer array; absence
is fatal. No create_pool preceded this request on this connection, so
there was no registered buffer. The trace did not capture the buffer word.
The protocol permits a null buffer and this lookup cannot handle one, but
the evidence does not distinguish null from an unknown nonzero ID. No
candidate SHM pool, buffer, successful attach, damage, rendered commit,
callback, release or visible calculator frame was established. Arithmetic,
input, redraw, resize and normal calculator closure were NOT_RUN.

**Independent geometry: PASS.** dual/serial.log:2196 shows surface 12
presenting [12,9,180,110], then surface 3 re-presenting [0,0,248,156]
while both windows were live. The fixture exited 0. Windows 5 and 4
detached with remaining counts 1 then 0; shell objects 14,13,8,7 were
destroyed. Disconnect reported seven object bits, zero regions and zero
surfaces; this is not a post-drop census of every protocol resource.
Physical offset hit testing remains NOT_RUN. Surface-local pointer delivery
is BLOCKED: the pointer-fixture branch emits fixed coordinates on a sync
request; production protocol.rs has no physical wl_pointer event route.
The native hit-test regression passed but does not prove guest delivery.

**Settlement: PARTIAL.** The candidate reaper reported 77562 user frames
and 173 page tables, with zero frames/tables on the three sibling reap
records. Five VM-generation-100 backing acquisitions (65 PMM references)
had matching frame lists at release, refs=0, and accepted VFS release
with holds=0. Candidate connection teardown counted eight object bits,
zero regions and one surface before final scope destruction. No post-drop
census or VM ledger high-water/final region count was captured. The older
461/512 result is not this run's peak. At shutdown both leases were
released; both parents were vacant with zero mapping users, no unresolved
work and 20480 retained DMA bytes each. VFS descriptions and references
were zero. Both replay guests reached ordinary ACPI S5 and QEMU exit 0.
Both unchanged ownership guards and six focused host geometry/region
tests passed. The display suite had 85 passes and the identical six
historical failure names. No production change was made.
