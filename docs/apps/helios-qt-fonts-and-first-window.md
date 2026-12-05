# HELIOS-QT-46: guest execution and independent font qualification

## QT-46 resumed after CLIPBOARD-06

### First genuine Qalculate frame and readable Widgets

**First Qalculate frame passed.** The unchanged verified Alpine executable
displayed the calculator on the authenticated desktop.
`qal-kvm/qal-first.png` is the QMP scanout taken after the first commit.
The menus, expression instructions and number pad are readable. The
listener acknowledged configure serial 1, registered two 331560-byte
SHM pools, attached buffers 10 and 13 to surface 6, and committed two
270×307 frames with hash `dd3dbfbb` (`qal-kvm/serial.log:8439` and
`:8458`). The guest passed through calculator initialization to its
normal main UI. The capture does not establish a per-file XML parse
result. The two same-hash commits establish presentation and a second
submission. They do not establish an input-driven redraw.

**Readable Widgets passed.** The retained `qtframe` executable displayed
“Qt first frame” and “Change label” at 256×160. The listener accepted its
163840-byte SHM pool, attached buffer 11 and committed frame 1 with hash
`cfb2a354`. The client trace shows frame callback 12. The capture is
`widget-kvm/widget-first.png`. The QT-44 missing-glyph screenshot
and original frame evidence remain in their historical paths.

The keyboard sequence `2`, keypad `+`, `2`, Enter reached the native
Qalculate window, and the expression field stayed pixel-identical. A
physical number-pad sequence for `2+2=` in the census replay also left
the field unchanged.
The production listener advertises compositor, SHM and xdg-shell
globals. It exposes no `wl_seat` for keyboard or pointer delivery.
The census replay enlarged the native frame with a corner drag
(`qal-census/qal-resize.png`). The 270×307 client content stayed the
same size and the exposed right and bottom areas stayed black. The
listener recorded no new client configure or redraw. A native close
removed each window from the desktop without a normal Qt client exit.
Direct client dispatch of `wl_buffer.release` remains
unverified for both authentic clients. The small client qualifies the
release, callback and second-frame path independently.

The first Qalculate frame replay was ended through QMP after its
shutdown observer expired. In the Widgets replay an authenticated
TTY shutdown released both leases, reported zero VFS descriptions and
references, entered ordinary ACPI S5 and exited QEMU with status 0.
The UI closure and the storage shutdown are separate observations.

### Qalculate resource settlement

A separate release diagnostic image reused the QT-35 ledger trace and
PMM backing reference trace, with test-only memfd counters. It reproduced
both calculator frames. PID 43, VM generation 102, peaked at 475 of
512 live VM records. Authenticated desktop logout reaped the Wayland
listener and Qalculate exited -1 on connection loss. Qalculate dropped
its final 471 ledger records, leaving zero live, pending or allocated
slots. It reaped 77707 user frames and 176 page tables. The Wayland
listener reaped 2578 user frames and 15 page tables. The tracked
connection had surface 6, xdg surface 8, toplevel 9, two pools and
buffers 10 and 13. The trace establishes listener reap. It has no
per-object destruction count after session termination.

The five sealed plugin backing operations retained 5, 27, 10, 16 and 7
frames in sequence (65 acquisitions total, peak 27 live references).
Each PMM release returned to zero, and each matching VFS acknowledgement
had zero holds. The two Qt memfds peaked at 162 pages across two objects.
Qalculate's reap freed both and left zero live memfd objects and pages.
Both storage leases released, both storage parents were vacant, and
pre-S5 VFS descriptions and references were zero. Authenticated TTY
shutdown wrote ordinary ACPI S5 and QEMU exited 0. Evidence:
`qal-census/serial.log:7983` through `:8185`, `:16028` and
`:16388` through `:16518`. The diagnostic kernel edits were restored
after the build.

Forced transport EAGAIN, cancellation with a pending right, and
allocation rollback remain secondary qualification gates.

### Release boot, font diagnosis and recovery

The release kernel was rebuilt offline with its default features plus
`native_document_viewer`, using the CLIPBOARD-06 legacy-state boot setting
for the retained authenticated state disk. The BIOS image reused the
CLIPBOARD-06 release ISO layout. The first QEMU invocation failed before
QMP or guest execution because QEMU tried to create a snapshot under
read-only `/var/tmp`. Explicit qcow2 overlays resolved the host-side error.
The initial replays used two TCG vCPUs and the retained 4096 MiB
configuration. A later host-side QMP query confirmed KVM present and
enabled. The KVM replays used one vCPU, as in the QT-44 Widgets run.

The release desktop reached PMM, authenticated VFS registration and
namespace readiness, verified runtime publication, keyboard login,
the production listener at `/run/user/0/wayland-1-1` and clipboard
registration. Both VFS ownership guards returned zero findings and zero
growth. The first desktop replay released leases 1 and 2, reported
`pre-S5 descriptions=0 refs=0`, wrote ACPI S5 and exited QEMU with status 0.
Its terminal input did not deliver the Qalculate command before the
observer expired. A later replay used SunShell's script entry point to
set the environment and start the unchanged executable from the
auxiliary disk.
The final ordinary release was rebuilt after the listener correction,
with the Qt plugin qualification flag unset. It reached the same
authenticated desktop checkpoints, released leases 1 and 2, reported
zero VFS descriptions and references, wrote ACPI S5 and exited QEMU
with status 0 (`final-ordinary/serial.log`). Both ownership guards
still report zero findings and zero growth.

The independent guest font fixture used Alpine Fontconfig 2.17.1-r1 and
FreeType 2.14.3-r0. Both libraries match the retained Alpine root by SHA-256.
It found the font by enumerating `/mnt/qt/share/fonts` with errno 0, opened
`/mnt/qt/share/fonts/LiberationSans-Regular.ttf` as fd 3, obtained size
410712, read four bytes and verified the same bytes through a private
mapping. FreeType library initialization, face initialization and pixel
sizing returned 0. At 18 pixels, glyph A returned index 36 and 75 ink
pixels, and glyph 4 returned index 23 and 60 ink pixels. Both renders
returned 0. The guest default Fontconfig run printed
`Fontconfig error: Cannot load default config file: No such file: (null)`.
`FcInit=1` was followed by zero discovered faces and `FcFontMatch=1`
with no family or file. The default configuration is a demonstrated
font-discovery defect. The terminal captures are
`target/helios-qt-46/resume/font-release/default-outcome.png` and
`explicit-outcome.png`.

The same fixture with `FONTCONFIG_FILE=/mnt/qt/fonts.conf` found one face
and matched Liberation Sans at the same observed guest path.
`FcInit=1` and `FcFontMatch=0`. Fontconfig reported
`No writable cache directories` for `/tmp` and still returned the match.
This replay exited the fixture with status 0, released both storage
leases, reached S5 and exited QEMU with status 0. See
`target/helios-qt-46/resume/font-config/font-outcome.png` and
`font-config/serial.log`. The configuration override is confined to the
qualification launch environment.

For the application replays, the same release configuration used the
existing `SUNLIGHT_QT27_CASE=wayland` setting to publish the verified Qt
plugins under `/run`. Authenticated keyboard login and the production
Wayland listener were used with both clients. Each replay had its own
disk overlays. SunShell ran the original binaries with the staged Alpine
library path and the explicit Fontconfig configuration. Qalculate was
launched independently of the Widgets verdict.

The TCG Qalculate replay ended at the established 1200-second application
observation limit. PID 43 authenticated the staged musl interpreter and
recorded 246 private file mapping commits. The last was a writable
`liblzma.so.5.8.4` segment at `0x10066e4000`, 6008 file bytes from
offset 221184 (`qal-wayland/serial.log:3980`). The independent Widgets
replay ended in dependency mapping as well. Its last commit was
`0x10055c6000`, 5744 file bytes from offset 49152
(`widget-wayland/serial.log:3799`). Neither observer saw a client exit,
calculator XML initialization, configure acknowledgement or first
commit. Their subsequent shutdown gates expired before S5. Those
timeouts bound the observations and establish no application error.

The first KVM application replays reached a later, common failure. The
listener configured Qalculate at 270×307 and Widgets at 256×160, then
disconnected each with `FD outside create_pool`. The client terminal
captures show acknowledgement of configure serial 1, SHM pool and
buffer creation requests, nonzero attachments and commits sent by each
client. Qalculate requested two simultaneous 331560-byte SHM pools. The
listener had rejected the descriptor on an earlier request in the batch
and never registered either pool. Both main processes exited -1. Both
guests released both storage leases, reported zero VFS descriptions and
references, entered ordinary ACPI S5 and exited QEMU with status 0.
Evidence is in `qal-kvm-before` and `widget-kvm-before`.

The ring-3 listener now holds one pending descriptor until the next
`wl_shm.create_pool` request consumes it. It rejects a second unconsumed
descriptor or EOF with a descriptor still pending, and its teardown
closes the pending descriptor. Buffers retain the identity of their own
pool. The existing three-buffer limit and 1 MiB aggregate SHM byte
budget bound the connection. The Linux transport and kernel ownership
paths were left intact. The small client now has a 60-byte case that
places `ack_configure` before `create_pool` in the same descriptor-bearing
write and checks buffer releases and subsequent frame callbacks.
The prior listener accepted the 60-byte write and disconnected before
processing its `ack_configure` (client exit 1). The corrected listener
accepted the same write, acknowledged configure, mapped the pool and
presented both frames. The client received both releases and callbacks
and exited 0. Both replays settled before ACPI S5 and exited QEMU with
status 0. See `batch-before/serial.log` and `batch-regression/serial.log`.
The original 48-byte batch and the fragmented-descriptor client also
presented two frames apiece and exited 0 after desktop startup settled
(`rights-smoke-settled/serial.log`). An earlier 48-byte smoke run
registered its pool and presented frame 1 after the test client's
transfer deadline had elapsed.

### Earlier QT-46 evidence

**PARTIAL.** A later ordinary KVM replay on the retained release reached the
authenticated graphical desktop and launched Qalculate. No calculator frame
is established. The earlier QT-45 timeout remains a separate observation.

* Boot integrity: the ELF read directly from the boot FAT and the current
  release ELF both have SHA-256
  `856a4e588afd751eb5ff732b3b2127890872f7a753f515f64bbc29a596224150`.
  The QT-45 failed and successful four-CPU manifests differ only in output
  file locations. Both use KVM, host CPU, 4096 MiB, OVMF, QMP stdio, serial
  to file and snapshot drives. QT-44's Widgets run used one CPU. The
  180-second driver gate waits for resource publication, much later than
  kernel entry. The failing screenshot shows Limine loading the ELF; it
  does not identify a kernel or driver fault. At inspection the host had
  22 GiB available and 158 GiB disk free. An idle KVM check and two
  independently driven guests existed; neither a lock refusal nor resource
  exhaustion was observed.
* Checkpoints in `target/helios-qt-45/qal-kvm/serial.log`: PMM at line 28,
  verified runtime at 484, Wayland listener at 1204, graphical session at
  1292, terminal at 1442 and Qalculate process creation at 1644. The disk
  executable matches the previously packaged SunApp byte-for-byte
  (SHA-256 `28654b15b6ff7cc1cec7e95f0aa7848dd2473f57cbdab819149807d4f68643ac`);
  the seven differing bytes versus upstream are the existing personality
  stamp. The last recorded PID 38 mapping committed 25,538,560 bytes at
  `0x10036a2000`, offset 98,304, protection 5. No subsequent failed
  operation, configure acknowledgement, backing store, SHM pool, attachment,
  or calculator surface commit was identified. Interaction and closure
  remain NOT_RUN. Loss of a VM does not establish application exit.
* Independent fixture: `tools/tests/helios-fontcheck.c` uses musl,
  Fontconfig and FreeType without Qt. Linux used a read-only mount of the
  guest FAT font at the same absolute path. It enumerated the file, opened
  fd 3, obtained size 410712, read four bytes and matched them against a
  private mapping. FreeType initialization, face creation and pixel sizing
  returned 0. At 18 pixels, A and 4 had indices 36 and 23; rendering
  returned 0 with 75 and 60 ink pixels. FcInit returned 1; enumeration found
  Mono, Serif and Sans; FcFontMatch returned 0 and selected
  `/usr/share/fonts/liberation/LiberationSans-Regular.ttf`. Linux discovery
  and direct opening of the FAT font exercise distinct paths. Raw output:
  `target/helios-qt-46/linux.log`.
* Host regression checks: both unchanged ownership guards PASS (zero
  references, zero growth); all six retained geometry/region tests PASS.
  Listener EAGAIN, cancellation and allocation rollback remain NOT_RUN.
  No production change or font installation was made.

## QT-45 retained evidence

**Partial.** The only verified application frame remains the QT-44 Widgets
frame (surface 6, buffer 11, hash `10c4dd0f`). Its label and button have
missing glyphs. Before image: `target/helios-qt-44/qt-wayland/qtframe.png`.
There is no qualified after image.

The original four-CPU Qalculate process was no longer running. Its retained
serial log records the 3,248,352-byte executable and successful PID 38 file
mappings through line 2247, but no calculator pool, attachment, commit,
exit, or diagnostic that identifies an application failure. The QEMU drives
used temporary snapshots; there was no saved machine state in the run directory.

Replaying the QT-44 driver with the recorded boot, state and auxiliary disks
on four vCPUs timed out after 180 seconds waiting for runtime publication.
Serial stopped after UEFI started the boot disk, before the first kernel
marker. A separate boot screenshot at ten seconds shows Limine loading the
kernel. This is a replay boot failure; it does not identify the next
Qalculate startup failure. Evidence: `target/helios-qt-45/qal/command.json`,
`qal/serial.log` and `boot.ppm` under the QT-45 artifact directory.

In the retained Alpine root, an offscreen QApplication probe using
QFontDatabase, QFontInfo and QRawFont found Liberation Mono, Sans and Serif,
plus the three generic families. Qt selected Liberation Sans, and its raw
font supported both A and 4. Fontconfig's default configuration includes
`/usr/share/fonts`. The guest auxiliary FAT disk already contains
`/qt/share/fonts/LiberationSans-Regular.ttf` (guest mount prefix `/mnt`).
The native RAMFS inventory includes Material Symbols in the system font
directory. Disk presence alone establishes neither authorized reads nor Qt
discovery. The fixture log does not establish the guest's selected family,
FreeType open result, fallback or glyph index. No runtime correction was
made without that diagnosis.

Both unchanged VFS guards reported zero ring-0 references. The retained
geometry and region test binaries passed all six tests. These checks do
not establish listener rollback, client receipt of release, or post-exit
accounting. No clean application closure, storage release, S5 or successful
guest exit was observed in the replay.
