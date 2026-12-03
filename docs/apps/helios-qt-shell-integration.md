# HELIOS-QT-33: Qt shell integration

The test uses the unchanged Qalculate executable on the QT-32 auxiliary disk,
the ordinary authenticated graphical login and the production Wayland endpoint.
Raw serial logs, QMP commands, screen captures and host test output are under
`target/helios-qt-33/`. The independent client's two pixel comparisons are
separate from the Qt window gate.

The installed Alpine package database identifies `qt6-qtbase-wayland
6.11.1-r0`. Its shell plugin, the staged candidate, and the file extracted
from the FAT test disk are 109,640 bytes with SHA-256
`1e80054d48c8d213d8173463656d5678e123ecc6fd53cfd606f757944772510b`.
The bundle provenance records the source as
`usr/lib/qt6/plugins/wayland-shell-integration/libxdg-shell.so`.

The runtime manifest pins an artifact ID, source, destination, size and
digest. Init copies exactly the declared bytes and checks EOF. The Ring-3
VFS independently verifies length and digest on the staging description
before its existing authenticated seal-and-rename operation. Retirement
resolves the named generation by mount and object identity. The existing
platform search path remains `/run`; `QT_PLUGIN_PATH=/run` also enables Qt's
ordinary class-directory search. A first deployment attempt using ordinary init mkdir did not
publish. VFS now prepares the root-owned class directory from the manifest
when it constructs the release test namespace.

To reproduce, build with `SUNLIGHT_QT27=1 SUNLIGHT_QT27_CASE=wayland
SUNLIGHT_QT32_TRACE=1 cargo build --release -p sunlight-kernel`, replace
`/boot/sunlight-kernel.elf` on a copy of the QT-32 boot image and run
`tools/helios-dynamic-elf/runtime-publication-guest.py` with that image,
the QT-12 replay state disk, QT-32 fixed auxiliary disk, firmware variables
and a fresh output directory. Use `--accel kvm --session-wayland` for the
application or `--session-roundtrip --smp N --accel kvm` for the regression
matrix. The current driver uses disk snapshots and captures Qt stderr on the
guest display. An intermediate driver tried copying stderr onto the auxiliary
FAT volume and received permission denied; no filesystem permission was relaxed.

**Observed rejection.** The baseline Qalculate process (PID 39) requested
`mmap(NULL, 109640, PROT_READ, MAP_SHARED, 5, 0)`. FD 5 named service
description 4086, handle 12583042, mount 4, object 95. VFS reported
`tmpfs=false`. Authenticated acquisition 167333 reached
`Vfs::retain_sealed_file_range` in `sunlight-fs/src/vfs.rs`; the FAT arm
returned `FsError::Unsupported`, which the service translated to 95.
There was no provider hold. The separate initial rejection of the platform
plugin occurred on FD 4.

**Two-plugin replay.** In `final-qt/serial.log` the same 109,640-byte request
used FD 5, token 3776, mount 1, object 627. Acquisition 165991 mapped 27
provider frames at 0x300005000, read-only, user, NX. Qt's own diagnostic
identifies the loaded library as `/run/wayland-shell-integration/libxdg-shell.so`.
The FAT duplicate still fails as designed. The application then probed the
platform theme, SVG icon engine and SVG image plugin on FAT; these failed
backing acquisition. It exited 1 after reporting missing global definitions
from `/usr/share/qalculate`. The identical two-plugin replay in `qualified-qt`
retired both successful acquisitions, reaped PID 39 (76,746 user frames,
162 tables, zero swap and IPC) and both workers (zero each). Both storage
parents settled and the guest entered S5 with QEMU exit 0.

**Final deployment.** The same manifest now also pins the candidate's two
Alpine qt6-qtsvg 6.11.1-r0 plugins and the existing workspace platform-theme
plugin. No theme selection is forced. The documented Qalculate environment
variable `QALCULATE_DEFINITIONS_DIR=/mnt/qt/share/qalculate` selects the
already packaged definitions in place. At boot the VFS census changed from
627 inodes, 3 data pages and 3 index frames to 632, 68 and 8 respectively.
The five files occupy 65 data pages (266,240 bytes) and five additional index
frames (20,480 bytes); four root-owned class directories precede that census.
Qt, LLVM, Gallium and the XML definitions remain on FAT.

**Final application result: xdg shell initialized; no Qt surface.**
In `plugins-qt/serial.log`, Qalculate bound wl_compositor, wl_shm and
xdg_wm_base as objects 4, 5 and 3. All five plugin metadata maps acquired and
released their sealed backing. Metadata mapping alone does not prove dynamic
loading: Qt separately reported “No such device” loading the SVG image DSO.
The application went on to read the packaged XML definitions. Its first failed
anonymous mmap was `mmap(NULL, 20480, 3, 0x22, -1, 0)`: NoMemory with 409
regions, 750,892 free physical frames and 9,843,840 free kernel heap bytes.
There were 41 such failures. The count matches the current region ledger
ceiling: 16 KiB divided by a 40-byte MappingRegion is 409. The guest trace
does not identify the precise failed reservation branch. No limit was raised.
The guest stderr capture shows libxml2 running out of memory reading
functions.xml, datasets.xml and variables.xml, followed by an uncaught
std::bad_alloc. Qalculate exited 134 before creating a wl_surface.

There was no Qt xdg_surface, toplevel, configure, acknowledgement, submitted
buffer or visible calculator. The earlier two frame captures belong to the
independent wire client. Arithmetic, input, resize and normal close were not
run. The reaper recorded 78,011 frames and 166 tables for PID 39; both workers
owned zero. All three had zero swap blocks and IPC entries cleared. All five
provider holds settled; both leases settled, pre-S5 descriptions and refs
were zero, and each parent retained its accounted 20,480 bytes of DMA. The
guest entered ACPI S5 and QEMU exited 0.

The final image also passed the independent pixel checks, authentic Alpine
roundtrip and socket/ppoll regression on one, two and four vCPUs; each guest
settled and exited 0. The immutable-generation turnover guest independently
reported zero backing obligations, mapped regions, PMM references and child
frames. Both unchanged ownership guards passed. The known boot-root host
failure and the earlier capture and TTY handoff failures remain recorded;
the successful one-vCPU final run is `plugins-repeat-1`.
