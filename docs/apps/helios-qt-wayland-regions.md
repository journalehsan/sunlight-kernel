# HELIOS-QT-36: Wayland regions

QT-35 failed on a legal version-1 request. The session listener in
`services/helios-wayland-fixture/src/bin/wayland.rs` calls the shared
`protocol::serve` in the ring-3 Wayland process. Its registry advertised
compositor version 1 and accepted only a version-1 bind. Object 4 was that
client's compositor. Opcode 0 allocated surface 6 in the connection's
object bitmap. The next 12-byte message, opcode 1 with new ID 7, had no
dispatch arm or region storage. It reached the default rejection before ID
allocation. This was neither object exhaustion nor a version mismatch.
The subsequent xdg requests in the QT-35 stderr image were queued client
requests, not work accepted by the server.

The [official core protocol](https://wayland.freedesktop.org/docs/html/apa.html)
defines compositor requests 0/1 (surface/region), region requests 0/1/2
(destroy/add/subtract), and surface requests 4/5/6 (opaque/input/commit).
The new handlers use the existing client-local object allocator. Regions
store disjoint half-open rectangles; editing subtracts the overlapping area
from existing rectangles and inserts the new rectangle for a union. Empty
rectangles contribute no area. Endpoint overflow and exhaustion of the
64-rectangle budget fail before replacing the previous region. The existing
object ID bound remains unchanged. Surface assignments copy region values.
NULL input means the whole surface and NULL opaque means empty. A bufferless
surface can hold both pending and committed attributes without an xdg role.
The pre-existing one-presented-toplevel limit is unchanged.

Display remains the owner of hit testing. The Wayland service sends a
committed input region to its native window through an owner-checked SGP
transaction. Display stages a bounded list and replaces the active region
only on apply. A hole returns a client-area miss, allowing the normal
front-to-back search to reach the window underneath. Native decorations
retain their existing controls. Opaque state is retained as a hint.

Evidence is under `target/helios-qt-36/`. The authenticated one-vCPU KVM
guest ran the original independent SHM fixture; both QMP captures passed
their existing pixel checks (hashes `f2d6fd05` and `21373585`). The separate
`wlround regions` process used Alpine's actual libwayland-client and exited
zero (713 user frames, 14 page tables, zero swap and IPC clears on reap).
Its four connections exercised:

| Connection | Server observation |
| --- | --- |
| Normal | Empty input was distinct from NULL. Two overlapping additions and a subtraction were assigned to separate surfaces. Mutating and destroying the source before commit left identical input/opaque fingerprints (`97039fe2`) on their respective surfaces. NULL restored both defaults. Both surfaces were destroyed. |
| Wrong interface | A surface used as a region was rejected with `invalid wl_region`; disconnect discarded one region and two surfaces. |
| Exhaustion | The 65th disjoint rectangle was rejected with `region rectangle limit`; disconnect discarded one region and two surfaces. |
| Reconnect | The complete normal sequence passed again using the same object IDs. Both normal connections ended with only registry and compositor IDs live. |

Host tests checked rectangle coverage against a pixel oracle, atomic capacity
and arithmetic failures, assignment-copy lifetime, and overlapping native
window hit testing. Both unchanged ownership audits passed; IPC passed 176
unit and nine integration tests. The full display suite had six failures;
an isolated build of the original display source reproduced the identical
six. See `host.log`, `display-baseline.log` and `hit-test.log`.

**Qalculate crossed the region boundary.** The executable on both auxiliary
disks has SHA-256 `28654b15b6ff7cc1cec7e95f0aa7848dd2473f57cbdab819149807d4f68643ac`.
In `guest/serial.log:6898` the v1 compositor, SHM and shell globals bound
as objects 4, 5 and 3. Starting at line 14630, the server created surface 6
and region 7. The client added (0, 0, 378, 291), assigned it as the opaque
region and destroyed it. The server then created xdg_surface 8 and
xdg_toplevel 9, establishing that dispatch had passed destruction.

The exact next rejection at line 14639 is **xdg_toplevel.set_min_size(378, 291)**,
object 9, opcode 8, 16 bytes. The request has no dispatch arm. The guest
terminal capture `guest/qt-stderr.ppm` shows the arguments and subsequent
queued max-size, title, app-ID and commit requests. The server did not reach
the title or initial commit, configure/ack, SHM attachment, or a calculator
frame. Arithmetic, keyboard, mouse, resize, redraw and normal close are
unqualified. The two pixel-verified captures are exclusively fixture frames.

The QT-35 instrumentation was applied to private mount-namespace copies of
the same two source files for this qualification build. PID 40, generation
96, peaked at **461/512**. It exited -1 and reaped 77,553 user frames and
173 page tables; workers 41–43 owned zero. Teardown removed 458 records and
reported zero live, pending and allocated slots. All five immutable mappings
released their references. The disconnected client discarded seven explicit
object IDs including one surface and no surviving region. Logout reaped the
Wayland service (2,573 frames and 13 page tables); the unrelated session was
refused. Both parents synchronized and released their leases; pre-S5 had
zero descriptions and references, both parents vacant with zero mapping users
or outstanding work. Each retained 20,480 DMA bytes, reclaimed zero. QEMU
exited 0 after ordinary ACPI S5.

Input hit testing is host-verified, not a Qalculate pointer interaction.
The fullscreen coordinate correction postdates the guest image; the final
services built successfully. The kernel host suite passed all 242 tests.
The independent canvas static library cannot link a host test binary because
its panic handler conflicts with std; this does not affect the guest frame tests.
