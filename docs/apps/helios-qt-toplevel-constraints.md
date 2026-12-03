# HELIOS-QT-37: XDG toplevel size constraints

**PARTIAL: Qalculate crossed the size and configure boundaries.** In the
authenticated release desktop the unchanged client set its minimum to
378×291 and cleared both maxima on toplevel 9. The server accepted the
title “Qalculate!” and application ID. Its bufferless commit produced
`xdg_toplevel.configure(378,291,[])` followed by
`xdg_surface.configure(1)` (`guest/serial.log:15340` onward).
Qalculate acknowledged serial 1 at line 15498.

**BLOCKED:** The next rejected request was **xdg_surface.set_window_geometry**,
object **8**, opcode **3**, **24 bytes**, at line **15500**. The dispatcher
has no handler for that request. The four signed argument values were not
logged. No Qalculate SHM pool, buffer, attachment, presented frame or
calculator screenshot was observed. Arithmetic, keyboard, mouse, redraw,
resize and normal calculator closure are **NOT_RUN**.

**PASS: settlement.** Generation 98 peaked at **463/512** and dropped 460
remaining records, leaving (0,0,0). PID 41 exited −1 and reaped 77,562
user frames and 173 page tables; workers 42–44 owned zero. All reported
zero swap and IPC cleanup entries. The server dropped seven client object
IDs, including one wl_surface, one xdg_surface and one toplevel; no native
calculator window existed. Logout reaped Wayland PID 34 (2,575 frames,
13 tables). Five immutable mapping releases returned references and VFS
holds to zero. Both storage leases synchronized and released. At pre-S5
both parents were vacant, with zero mapping users and unresolved work;
each retained 20,480 DMA bytes and reclaimed zero. Descriptions and
references were zero. Ordinary ACPI S5 and QEMU exit 0 were observed
(`guest/serial.log:16233` onward).

QT-36 negotiated xdg-shell version 1. Its server classified object 9 as an
xdg_toplevel, but had no branch for the 16-byte opcode 8 request. The
default rejection is recorded at `target/helios-qt-36/guest/serial.log:14639`.

The shared ring-3 dispatcher in `services/helios-wayland-fixture/src/protocol.rs`
now tracks the xdg role, pending/current hints, title, application ID,
configure serial and native window separately for each client surface.
Following the stable xdg-shell XML, each request replaces two signed
dimensions. Zero clears just that bound. Negative values raise
`xdg_toplevel.error.invalid_size`; commit checks min/max against the final
pending pair before changing committed state. The initial bufferless commit
sends the toplevel's preferred geometry followed by its xdg_surface serial.
The acknowledgement must match that surface. Destruction drops its hints.

Window geometry here excludes native title bars and borders. Wayland sends
committed hints to the existing display window using an owner-checked SGP
request. Floating edge and corner drags apply the hints to logical width
and height; moving a left or top edge preserves the opposite edge. Normal
display minima and panel boundaries can override client hints. A hint
does not create a window, resize a buffer, or change the validated SHM layout.

Evidence below is relative to `target/helios-qt-37/`. The one-vCPU KVM
guest uses the previous edition's qualification traces and isolated disk
copies. Qalculate on the new auxiliary disk has SHA-256
`28654b15b6ff7cc1cec7e95f0aa7848dd2473f57cbdab819149807d4f68643ac`.

| Gate | Result | Evidence |
| --- | --- | --- |
| Independent SHM renderer | PASS | QMP pixel checks on both actual guest frames; hashes f2d6fd05 and 21373585. |
| Previously qualified regions | PASS | Original region scenarios, snapshot hashes, expected disconnects and reconnect passed; PID 39 exited 0. |
| Size requests and initial configure | PASS | Alpine libwayland-client, PID 40. Two simultaneous roles received 378×291 and 210×320 and acknowledged serials 1 and 2 (`guest/serial.log:2558`). Roundtrip before commit returned no configure. |
| Per-axis resets and reclamation | PASS | Subsequent setters observed prior committed pairs, including zero resets. Both roles and xdg/wl surfaces were destroyed. Three globals remained; a new connection repeated the sequence. |
| Invalid requests | PASS | Four separate connections verified EPROTO, the toplevel interface and object ID, and error code 2: negative minimum width, negative maximum height, crossed width bounds, crossed height bounds. |
| Floating resize policy | PASS | An Alpine libwayland SHM window with min 220×120 and max 256×160 received a physical corner drag. Guest scanout measured 256×160 → 220×120 → 256×160 with the same origin despite overshooting both bounds. See `drag-edges/drag-{start,minimum,maximum}.ppm`. The host test independently checked the opposite edges and unchanged backing dimensions. |
| Host checks | PASS | Both unchanged ownership guards, all 242 kernel lifecycle tests, 176 IPC unit and 9 integration tests, 291 UI unit tests, 3 region tests. |
| Full display suite | FAIL | Same six named failures as the isolated QT-36 baseline. The additional constrained drag test passed separately. |
| UI doctest | FAIL | Unchanged `sunlight-ui/horizon.rs:5` ASCII title-bar diagram is parsed as Rust; separate from display failures. |

To rebuild the client fixture, generate `xdg-shell-client-protocol.h` and
`xdg-shell-protocol.c` with `wayland-scanner client-header` and
`wayland-scanner private-code` from the stable xdg-shell XML. Add the output
directory to the QT-32 musl compiler include path and link the generated C
alongside `tools/tests/helios-wayland-roundtrip.c`. Stamp the resulting
Helios ELF as before. The guest driver takes `--session-wayland --regions
--sizes`; the last flag records the separate fixture exit in `guest/sizes.exit`.

The separate `--size-drag` gate measures the fixture's colored content in
QMP screenshots. It does not qualify calculator resizing or client redraw.
Earlier diagnostic runs are retained: `drag-guest` did not submit a frame
with the pool request batched; `drag-qualified` presented and exited before
the screenshot; `drag-measured` located the resize cursor but observed no
shrink when motion immediately followed button-down. The final fixture
flushes the FD-bearing request separately, holds the frame against the
monotonic clock, and leaves time between the physical press and movement.

Two lifecycle edge cases postdate the captured guest image: a bufferless
commit while the initial acknowledgement is outstanding, and destruction
of a role with a pending wl_surface frame callback. The callback remains
with the surface and is retired on surface destruction. The final Wayland
release binary built successfully; these two paths were not replayed in QEMU.
