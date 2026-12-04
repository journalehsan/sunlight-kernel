# HELIOS-QT-46: guest execution and independent font qualification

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
