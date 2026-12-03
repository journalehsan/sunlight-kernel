# HELIOS-QT-41: first Qt backing store

The QT-40 calculator did attempt to paint. Its own stderr, captured in
`target/helios-qt-40/fix/qt-stderr.ppm`, reports a runtime directory permission
failure, “QWaylandShmBuffer: failed: Not supported”, a null paint engine,
and inactive QPainter operations. The failed operation precedes Wayland pool
creation. Waiting for a further configure cannot repair that backing store.

The packaged libQt6WaylandClient.so.6 is byte-identical to the Alpine 6.11.1
control (SHA-256 d3ed00a4876e9e62911e7936c00e523a34d5baa7efda7b855ef40d97907c9623).
At ELF address 0xada43 its constructor loads flags 3 and syscall 319:
`memfd_create("wayland-shm", MFD_CLOEXEC | MFD_ALLOW_SEALING)`. The old
Helios handler rejects bit 1 with EINVAL before allocating an FD. In Qt's
6.11.1 qtbase/src/plugins/platforms/wayland/qwaylandshmbackingstore.cpp,
failure selects QTemporaryFile in RuntimeLocation. The observed error is
the shared open/resize failure branch, before mmap or wl_shm.create_pool;
the screenshot does not discriminate the failing fallback syscall.

The generic change accepts the sealing flag, stores seals with the existing
shared memfd description, and supports adding/querying SEAL and SHRINK.
Other seal bits are rejected. Existing backing limits remain in force.
No compositor event or surface lifecycle change was made.

## Chronology and controls

QT-40 fix/serial.log:10600 records configure(378,291), serial 1. Line 10668
acknowledges it. The geometry request precedes attach(NULL), damage and
commit (10678). Before the second NULL attach the surface still has serial
1 acknowledged, no window, no bounds, no pending geometry and no buffer.
Qt requests frame callback 7, damages (0,132,378,6) and commits (10705).
Neither commit is a mapped detach. PID 39 enters ppoll with two descriptors,
first fd 4 POLLIN, timeout pointer 0x7fffffffe720; sampled returns include
readiness and timeout. PIDs 40/41 poll two fds with infinite timeout;
42 uses ppoll on fd 14. These samples do not identify both fds, every
callback delivery, or a blocked rendering thread. The poll is downstream
of failed painting. A complete guest wire and thread trace is unavailable.

The genuine fixture in tools/tests/helios-qt-first-frame.cpp installs a
passive event filter. In the cached Alpine root build with g++ and
`pkg-config --cflags --libs Qt6Widgets`; mark the packaged ELF with
`elfedit --output-osabi Linux` as for the calculator. It uses the Wayland
platform and xdg-shell integration. In target/helios-qt-41/linux.trace the
Alpine client on the host Wayland compositor acknowledged serial 10271,
received Expose, created pool 45 (4173600 bytes), created buffer 46, painted
both label and button, attached and committed, and received release (line
260). There was no NULL attach before that frame. Host global versions,
output size and decoration policy differ from those of Helios.

## Shutdown boundary

QT-40 fix/serial.log:12937 confirms logout; the test subsequently scanned the
entire log for an assertion requiring the service to still be alive. That
assertion cannot establish a shutdown failure. In QT-41 corrected/serial.log
the fixture was interrupted during startup; the ordinary logout/shutdown
path reaped 11108 application frames and 34 tables, reached zero VFS
descriptions/references, released both leases, and entered ACPI S5 with
20480 retained DMA bytes per parent. This is not settlement after rendering
or calculator settlement. Ledger peak/final, complete protocol and SHM
census, immutable holds and PMM reference totals remain unmeasured.

Both unchanged ownership guards passed. The six cached focused geometry
and region tests passed. Both independent Wayland pixel captures passed in
the corrected guest. The historical six display failures and geometry-offset
input qualification remain outstanding. No changes to Qalculate.

In the longer frame/ replay the fixture ELF started, but at the capture
boundary the desktop still showed the terminal. No fixture SHM pool was
observed before capture. The two earlier pixel frames belong to wlclient.
The capture does not establish the corrected fixture reached its backing-store
constructor. Qalculate replay and interactive qualification remain gated.
The separate error/ guest presented a nonzero toplevel ID as a buffer; the
service disconnected it with “unknown attachment” and the client exited 0.
