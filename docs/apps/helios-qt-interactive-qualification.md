# Helios Qt interactive qualification

## HELIOS-QT-48

The release was rebuilt with the existing four-slot listener correction. The
QT-47 Qalculate keyboard QEMU configuration was retained with a new release ISO,
fresh overlays and `-accel tcg -cpu max` in place of `-accel kvm -cpu host`.
KVM is **BLOCKED**: this host has no `/dev/kvm`. The archived executable hashes
to `28654b15b6ff7cc1cec7e95f0aa7848dd2473f57cbdab819149807d4f68643ac`.
[Replay checkpoints](../../target/helios-qt-48/tcg-approved-checkpoints.log) ·
[Serial](../../target/helios-qt-48/qal-tcg-approved/serial.log)

Both unchanged ownership guards passed with zero ring-0 VFS ownership
references. Both listener variants checked successfully. Geometry and region
tests passed (3 each), as did keyboard (6), IPC (176), Helios ABI (32) and UI
library tests (278). Display passed its two library tests and nine metrics
tests. Its compositor suite remains **FAIL**: 88 of 94 passed, with the same
six failures as QT-47.
[Host tests](../../target/helios-qt-48/host-tests.log)

The retained QT-47 keyboard trace gives the following pre-correction census.
The first three pool/buffer pairs were admitted. The client requested the
fourth pair but the listener rejected the pool on bytes before creating its
buffer. All four requests used a pool size of 331,560 bytes.

| Pool ID | Buffer ID | Committed frames | Server releases published |
| --- | --- | --- | --- |
| 8 | 13 | 1, 4, 8 | 1, 4, 8 |
| 15 | 16 | 2, 3, 5, 7 | 2, 3, 5, 7 |
| 17 | 18 | 6 | 6 |
| 19 | 20 | None | None |

Peak admitted occupancy was three pools and three buffers (994,680 bytes
mapped). The fourth would have brought the total to 1,326,240 bytes. Client
dispatch and later reattachment confirm actual reuse, including buffer 16.
The client used FD number 22 in each request; that number does not identify
the underlying memfd. No pool or buffer destroy was observed before the
disconnect. The listener can keep an object live after releasing the sampled
pixels; the historical trace alone does not establish sustained occupancy or
a backing leak.
[Pre-correction trace](../../target/helios-qt-47/qal-keyboard/serial.log#L8626)

The production listener copies SHM pixels before publishing the native frame
and sending release. A pool marked destroyed remains mapped while a live
buffer or a pending attachment needs it. These are source observations; they
do not qualify the guest retention and reclamation gates.

The TCG replay is **PARTIAL**. It reached the authenticated desktop, the
production Wayland listener, and the Qalculate interpreter. The last
observed Qalculate checkpoint before the 1,200-second application deadline
was the 246th committed file mapping, at `0x10066e4000`. A loader read
returned `Busy` during shutdown, before another mapping committed.
There was no post-correction Qalculate frame or SHM request in this evidence.
This observation does not establish an application incompatibility.

Guest shutdown **PASS**: both storage leases were released, the pre-S5 VFS
census showed zero descriptions and references, and QEMU exited 0 after
ordinary ACPI S5. Qalculate exited 127 during shutdown, reaping 27,829 user
frames and 66 page tables. This is shutdown evidence only.

Fourth-pool acceptance and the full backing and compositor census,
sustained Widgets redraw and reclamation, Qalculate arithmetic and result
screenshots, menu interaction, Qt resize, normal closure, and exact
application settlement are **NOT_RUN**. No new peak or final VM ledger,
frame, page-table, immutable backing, memfd, Wayland, input, or window
counters are qualified. The forced transport EAGAIN, cancellation with a
pending right, and allocation rollback gates remain **NOT_RUN**.

## HELIOS-QT-47 retained evidence

## First missing boundary

QT-46 delivered physical keys to Qalculate's native window. Its expression field
stayed pixel-identical. The run also recorded an enlarged native frame with the original
270×307 client content. The first missing boundary for both paths was the
production Wayland connection handler. It processed client requests and copied
surface commits into native windows, but never polled those windows for input,
resize or close. Its version-one registry advertised `wl_compositor`, `wl_shm`
and `xdg_wm_base`. The production `wl_seat`, `wl_keyboard`, and `wl_pointer` interfaces were
unavailable. Capability flags, focus notifications, keymap delivery, motion,
keys, modifiers, buttons, timestamps, and serials were absent on the wire. The
compile-time pointer fixture used a separate seat and a scripted click.
[QT-46 report](helios-qt-fonts-and-first-window.md)

The keyboard IRQ reaches the kernel PS/2 handler, the keyboard service decodes
Set 1, and display routes physical transitions to its focused native window.
Display also hit-tests the pointer against the window's committed input region.
The native window poll is where the Wayland service now receives these routes.
Display checks the IPC caller owns the window before it reads or consumes the
snapshot. The listener advertises `wl_seat` version 1 with pointer and keyboard
capabilities. Each bound object inherits version 1. Surface IDs in enter and
leave refer to the connection's associated `wl_surface`. Pointer coordinates
add the window-geometry origin to native client-local coordinates and serialize
as Wayland fixed-point values. Key events translate physical Set 1 codes to
evdev and carry the native depressed modifiers. The listener sends a standalone
US XKB keymap in an anonymous descriptor and emits monotonic millisecond
timestamps and connection-scoped serials.
[Wayland core protocol](https://wayland.freedesktop.org/docs/html/apa.html)

The native frame uses display's established size hints and resize-generation
path. The listener sends `xdg_toplevel.configure` followed by
`xdg_surface.configure` and coalesces newer native sizes until the pending
serial is acknowledged. SHM-backed redraws still copy the client's pixels.
Display forwards the close request while the window remains attached, using
its existing authenticated Wayland owner check. The client can act on
`xdg_toplevel.close` and detach the window through ordinary destruction.
[Stable XDG Shell protocol](https://wayland.app/protocols/xdg-shell)

The listener sends `wl_buffer.release` after snapshotting the SHM bytes and
publishing the native frame. A destroyed pool keeps its mapping while any
buffer or pending attachment references it. A pending attachment keeps its contents when the client destroys the buffer
object. The listener suppresses release events for retired IDs.
A server-side release trace records publication. An incoming release in the
client trace records authentic dispatch.

The incoming tree assigned native descriptor send and clipboard credentials
the same syscall number, 186. This prevented IPC from compiling. The native
descriptor-send dispatch now uses 188. Two independent Alpine probes then
isolated the new outbound keymap path. First, native libc rejected the service's
shared mapping before issuing the syscall. The listener now uses the same
shared-descriptor mapping call as SHM pools. Second, the accepted Unix stream
carried rights only from the client to the listener. The authenticated listener
can now send one bounded shared descriptor on the return ring, and Linux
`recvmsg` can dispatch that right through the existing descriptor table.
Native access to anonymous-keymap creation, sizing, and sending is gated to the
authenticated Wayland listener.
[Ownership inventory](../architecture/ownership-boundaries.md) ·
[Mapping failure](../../target/helios-qt-47/seat/serial.log) ·
[Return-ring failure](../../target/helios-qt-47/seat-shared/serial.log)


## Validation

- PASS. Both unchanged VFS ownership guards reported zero findings and zero growth.
- PASS. The ordinary and pointer-fixture Wayland binaries and display type-checked.
  The release kernel with the published Alpine plugins built successfully.
  Its embed list now refreshes the display service and retains the
  `helios_wayland_test` feature for the feature-gated fixture build.
- PASS. The host keyboard, IPC and UI library suites passed 474 tests. The
  six geometry and region tests, 32 Helios ABI library tests, and three new
  display lifecycle/input tests passed.
  The XKB library resolved the expected plain, shifted, editing, and keypad keys.
- FAIL. The full display run passed 88 of 94 compositor tests and both library
  tests. Its six failures match the retained pre-task display test executable
  (`sunlight_display-402010a0451820d9`). See `display-tests-final.log` and
  `display-tests-baseline.log` under `target/helios-qt-47/`.
- PASS. The first two authenticated release boots reached ordinary shutdown,
  vacated both storage parents, reported zero VFS descriptions and references
  before ACPI S5, and exited QEMU with status 0. Both launches stopped in
  SunShell with a native I/O error when the script attempted stderr redirection
  to the auxiliary FAT disk. The later scripts use guest `/tmp` for authentic
  client traces.
- The QT-46 screenshots and logs remain in their original paths. The executable on
  the new auxiliary disk has the QT-46 Qalculate SHA-256
  `28654b15b6ff7cc1cec7e95f0aa7848dd2473f57cbdab819149807d4f68643ac`.

## Guest results

PASS. The Alpine seat client negotiated version 1 with capability bits 3.
It received the XKB V1 keymap descriptor, mapped it, checked its terminator,
parsed it with libxkbcommon, and exited 0. Both storage leases settled before
ordinary ACPI S5 and QEMU exit 0.
[Seat probe serial](../../target/helios-qt-47/seat-transport/serial.log) ·
[Terminal capture](../../target/helios-qt-47/seat-transport/keymap-dispatch.ppm)

The updated small clients accepted the extra registry global and still bound the
original three globals. The 60-byte descriptor-bearing batch and fragmented
descriptor both passed. Each client presented two frames, received releases
and callbacks, and exited 0. The independent Alpine libwayland-client
`attach` case exited 0 after asserting two dispatched releases of buffer 10,
with a detach and remap between the commits. Each replay settled both storage
leases before ordinary S5 and QEMU exit 0.
[Small clients](../../target/helios-qt-47/smoke/serial.log) ·
[Libwayland dispatch](../../target/helios-qt-47/libwayland/serial.log)

A 150-second idle observation ended while each authentic application's loader
was still active. The last Qalculate and Widgets mappings were logged at lines
2299 and 2170. The subsequent ordinary shutdown caused each loader's VFS read
to return `Busy`; both applications exited 127 during that shutdown. The
following replay restored QT-46's 420-second idle window inside the 1200-second
application observation limit.
[Qalculate loader replay](../../target/helios-qt-47/qal-load-aborted/serial.log) ·
[Widgets loader replay](../../target/helios-qt-47/widget-load-aborted/serial.log)

PASS. On the final release, the Alpine lifecycle probe received physical
pointer motion, press and release with increasing serials, and Shift-modified
keyboard input. Its geometry offset was (8, 4). Motion at client-local
(61, 44) arrived as surface-local (69, 48). It left keyboard focus when
the terminal took focus, received none of the terminal's X key, and received
a second enter on focus return. The probe's earlier out-of-region chrome
entry led to the shared pointer-target filter for motion, buttons, and wheel.

PASS. Physical resize moved the same client from 256×160 to 330×234 through
six XDG configurations. The client acknowledged each configure, replaced
its SHM buffer after release of the prior buffer, and presented a new frame
at the final size. The native Ctrl+W gesture sent `xdg_toplevel.close`.
The client received it, destroyed its objects, exited 0, and reaped 715 user
frames and 14 page tables. All 11 submitted frames had authentic release
callbacks. Display detached the last hosted window. The same guest reran the
inbound descriptor regression clients, then released leases 1 and 2, reported
zero VFS descriptions and references, wrote ordinary ACPI S5, and exited
QEMU with status 0.
[Input, configure, release and shutdown trace](../../target/helios-qt-47/lifecycle-close/serial.log) ·
[Before resize](../../target/helios-qt-47/lifecycle-close/before-input.png) ·
[After resize](../../target/helios-qt-47/lifecycle-close/resized.png) ·
[After close](../../target/helios-qt-47/lifecycle-close/closed.png)

PASS. A separate physical titlebar-button click sent the same
`xdg_toplevel.close` event after native focus returned to the Wayland window.
The client received it and exited 0 after five frames and five release
callbacks. Display detached the last hosted window.
[Before clicking close](../../target/helios-qt-47/close-button/before-close-button.png) ·
[After closure](../../target/helios-qt-47/close-button/closed.png) ·
[Close delivery and process reap](../../target/helios-qt-47/close-button/serial.log)

Qalculate (PARTIAL). The unchanged executable rendered the readable 270×307
first frame. Its client debug trace records `wl_keyboard.key` for `2`, Shift,
Equal, `2`, and Return, followed by physical pointer button transitions and
received `wl_buffer.release` events. The keyboard capture still shows the
initial expression prompt. The listener then received an XDG surface creation
for a second surface and rejected opcode 1 on `xdg_wm_base` at line 8771.
The client trace identifies the opcode as `create_positioner` and shows its
subsequent `get_popup` request. The main process exited −1 on connection loss.
Its 78,241 user frames and 178 page tables were reaped. This replay supplies
first-frame, input-delivery, and release-dispatch evidence. Arithmetic, menu
interaction, actual resize, and ordinary closure remain separate gates.
[First frame](../../target/helios-qt-47/qal-transport/qal-first.png) ·
[Keyboard outcome](../../target/helios-qt-47/qal-transport/qal-keyboard.png) ·
[Server and client traces](../../target/helios-qt-47/qal-transport/serial.log)

Widgets (PARTIAL). The rebuilt Alpine fixture rendered a label, button, and
editable field. The first interaction replay changed the label to
“Button clicked” and submitted updated surfaces. The field sits near the
bottom of the window, below that replay's edit-click position. The
qualification driver was corrected using the captured coordinates.
[First frame](../../target/helios-qt-47/widget-transport/widget-first.png) ·
[Changed label](../../target/helios-qt-47/widget-transport/widget-text.png) ·
[Serial trace](../../target/helios-qt-47/widget-transport/serial.log)

The corrected Widgets replay passed physical pointer motion, press, release,
and field editing. The Qt fixture logged `a → aB → aBc → aB → B`
after plain input, Shift, Backspace, Home and Delete. Keyboard focus left
for the native terminal; its X did not enter the field, and after focus
returned the fixture logged `Bd`. Qt dispatched buffer releases during
redraw. Resize and ordinary close did not qualify: the last Qt request was
a surface commit and Qt reported a fatal connection error. The listener
logged `event write`; that trace did not preserve the write errno. The
main process exited −1 and reaped 71,014 user frames and 154 page tables.
[Widgets trace](../../target/helios-qt-47/widget-keyboard/serial.log) ·
[Field capture](../../target/helios-qt-47/widget-keyboard/widget-text.ppm) ·
[Focus returned](../../target/helios-qt-47/widget-keyboard/widget-focus-return.ppm)

The separate Qalculate keyboard replay reached eight native presentations
and authentic pointer, key, modifier, and buffer-release dispatch. Qt
requested a fourth live 331,560-byte SHM pool while the original three
were still owned; the cumulative size exceeded the 1 MiB connection
budget. The listener disconnected before the trace recorded the second
digit or Return, and the main process exited −1 (77,733 frames and 177
page tables reaped). This is distinct from the earlier popup rejection.
[Qalculate trace](../../target/helios-qt-47/qal-keyboard/serial.log) ·
[Expression attempt](../../target/helios-qt-47/qal-keyboard/qal-expression.ppm)

The follow-up permits four live pools and buffers, each pool still capped
at 1 MiB, and logs the errno and partial byte count on event write failure.
The ordinary and pointer-fixture listener checks and both ownership guards
passed on this source. Post-change accelerated replay is BLOCKED:
QEMU could not initialize KVM because `/dev/kvm` is absent. No post-change
guest result is claimed. Both retained keyboard replays released leases
1 and 2, reached zero VFS descriptions and references before ordinary S5,
and exited QEMU with status 0.

The current release traces identify reaped process frames and page tables,
client-side buffer releases, and detached Wayland windows. The QT-46 ledger
peak of 475/512 and its zero final ledger, immutable backing, and memfd
counters were measured during the prior logout census. QT-47 has no
per-process census for those counters.

## Secondary transport gates

Forced transport EAGAIN, cancellation with a pending right, and allocation
rollback remain explicit qualification items.


## HELIOS-QT-49 — focused native SHM qualification (PARTIAL)

The existing Alpine libwayland fixture includes four-pair smoke, 104-cycle
lifecycle, separate pool/buffer exhaustion, and outstanding-disconnect modes.
The retained `target/helios-qt-49/focused-tcg-9/serial.log` demonstrates four
simultaneously admitted pools and buffers on the authenticated production
listener, nonzero backing offsets, commits and authentic release dispatch.
The four initial captures are [slot 0](../../target/helios-qt-49/focused-tcg-9/initial-0.ppm),
[slot 1](../../target/helios-qt-49/focused-tcg-9/initial-1.ppm),
[slot 2](../../target/helios-qt-49/focused-tcg-9/initial-2.ppm), and
[slot 3](../../target/helios-qt-49/focused-tcg-9/initial-3.ppm).
Pixel hashes are recorded by client and listener; screenshot pixel matching
has not been independently completed.

PASS: fourth-pair native acceptance. PARTIAL: lifecycle and exhaustion.
Pool destruction with a live buffer, buffer replacement, pending replacement,
and reuse after release are traced. Separate fifth-pool and fifth-buffer
clients disconnect with `pool limit` and `buffer limit`; a subsequent smoke
client presents four frames and dispatches four releases. This establishes
subsequent admission, not concurrent-client isolation or exact leak freedom.

FAIL: sustained redraw stops after 31 completed cycles, with 37 frame callbacks
and 36 dispatched releases. Sequence 31 reports `FAIL cycle (errno=95)`.
The exact failure cause and retained owner are unresolved; this is not yet
evidence of a production leak. Peak client census is four pools, four buffers,
four descriptors and four mappings. Protocol pool destruction does not itself
prove backing reclamation: buffers retain pool slots in the listener. Exact
memfd references, object-table occupancy and compositor ownership were not
measured. No production capacity or lifecycle change was made in this review.

FAIL: the resize driver times out awaiting `resize begin`. The guest continues
through exhaustion, outstanding disconnect and final smoke, but the driver
then terminates QEMU. Final focused-run ordinary shutdown and exact resource
settlement are NOT_RUN. The earlier `tcg/` run records both storage leases
released, ordinary S5 and QEMU exit 0; that result cannot settle the later run.

KVM is BLOCKED because `/dev/kvm` is absent. Actual execution uses TCG, CPU
`max`, 4096 MiB, one vCPU, virtio VGA at 1280×800 and isolated disk overlays;
see `focused-tcg-9/command.json` and `checkpoints.log`. Both unchanged ownership
guards were rerun and pass. The retained host suite reports the historical
88/94 compositor result with six failures; those failures remain preserved.

Overall PARTIAL. The 100-cycle gate, exact resource accounting, concurrent
client isolation, resize and final settlement remain open. Qt Widgets repeated
editing/resize and Qalculate arithmetic/normal closure remain NOT_RUN for
post-correction qualification. No full Qalculate TCG startup was repeated.
All historical QT-47, QT-48 and existing QT-49 evidence remains in place.

## HELIOS-QT-50 — sustained redraw and resource census (PARTIAL)

The last completed QT-49 cycle was sequence 30 (zero-based). Buffer 14
was presented as frame 37. The client dispatched release 36 and frame
callback 37. It then queued destruction of buffer 9, creation of buffer
16, and the attach, damage, frame and commit requests for sequence 31.
The first incomplete operation was the libwayland flush of that batch.
On the unchanged QT-48 image, a TCG replay reproduced the failure at
the same cycle. The instrumented `sendmsg` recorded `EOPNOTSUPP` (95),
two vectors of 20 and 84 bytes, flags `0x4040`, and zero ancillary bytes.
The first vector starts with the destroy request. The client received
neither the new buffer release nor the new frame callback. The listener
had no protocol rejection for the batch because the kernel rejected
the vector count before enqueueing any bytes. The socket was still
connected when the send failed. The client exited 1 and was reaped
(721 user frames and 17 page tables in QT-49). The listener continued
serving later clients. The resize timeout occurred after the client
failure. [QT-49 serial](../../target/helios-qt-49/focused-tcg-9/serial.log#L2987) ·
[QT-50 syscall replay](../../target/helios-qt-50/trace-tcg/serial.log#L2998)

The transport now accepts the two-element vector used by a wrapped
libwayland output ring. It sends the first nonempty span using the
existing stream path and returns its byte count so libwayland can send
the remainder. The existing rights path still transfers one descriptor
with the first accepted byte. Pool and buffer capacity stays at four.
The failure boundary came from bytes accumulated in the client output
ring. The QT-49 client census stayed at four pools, buffers, FDs and
mappings immediately before the failure.

The focused fixture has independent `reuse`, `buffers`, `pools`,
`callbacks` and `slots` workloads selected with `SUNLIGHT_SHM_MODE`.
It samples before and after each cycle using a Wayland roundtrip and
reports dispatch errors separately from an exhausted wait budget.
An opt-in listener build with `SUNLIGHT_WAYLAND_CENSUS=1` logs the live
object bitmap and interface identities, pool mappings and their buffer
references, pending attachments, frame callbacks, windows, copied
pixels and pending incoming rights at sync. This census is PARTIAL.
It needs kernel backing identities and reference counts, socket queue
occupancy and display IPC ownership to settle the full resource gate.

Both unchanged ownership guards passed. Linux ABI tests passed 32/32 and
IPC passed 176 unit and nine integration tests. The six historical
compositor failures remain recorded.
