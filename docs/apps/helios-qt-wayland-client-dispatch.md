# HELIOS-QT-32: libwayland-client dispatch

The fixture in `tools/tests/helios-wayland-roundtrip.c` calls
`wl_display_connect(NULL)`, installs a registry listener and calls the real
`wl_display_roundtrip`. Its exit status checks that the roundtrip completed
and that the compositor, shm and xdg shell were advertised. The library owns
the sync callback. No wire encoder or Qt component is linked.

The candidate's Alpine package is wayland-libs-client 1.25.0-r0. On the Linux
host the candidate musl loader and libraries connected to the inherited
Wayland session. WAYLAND_DEBUG shows callback 3 done; the roundtrip returned
75 and the expected globals mask was 7. GDB caught x86-64 syscall 271 with
one pollfd (fd 3, POLLIN), null timespec, null signal mask and sigset size 8.
Linux returned 1 and wrote POLLIN. The host compositor advertises additional
globals, so its dispatch count is not the guest acceptance threshold.

In upstream tag 1.25.0, src/wayland-client.c:2058 calls ppoll. At line 2138
the read side calls that helper; a nonpositive result cancels the prepared
read and leaves the loop. In the shipped DSO, 0x7487 calls the helper with
POLLIN, and 0x7490 saves its nonpositive return over cancel_read. The wrapper
at 0x751c passes a null timeout. Its checks at 0x7525 and 0x752a accept -1
or a positive signed integer; 0x7548 calls __assert_fail with line 2216.

To build and exercise the same binary on the host, from the repository root:

```sh
out=target/helios-qt-32
alpine=target/helios-qt-02/alpine/root
lib=target/helios-qt-05/candidate/stage/lib
mkdir -p "$out"
musl-gcc -Wall -Wextra -Werror -Os -idirafter "$alpine/usr/include" \
  tools/tests/helios-wayland-roundtrip.c -L"$lib" -Wl,-rpath-link,"$lib" \
  -Wl,-rpath,/mnt/qt/lib -l:libwayland-client.so.0 -o "$out/wlround"
tools/stamp_helios_elf.sh "$out/wlround"
WAYLAND_DEBUG=1 "$lib/ld-musl-x86_64.so.1" --library-path "$lib" "$out/wlround"
```

The original QT-31 release, booted with snapshot disks and ordinary graphical
login, reproduced exit 134 in the small client after the server wrote the
registry and sync replies. The independent client had already passed both
pixel comparisons in the same session. Raw evidence is under
`target/helios-qt-32/`; see the adjacent JSON ledger for qualification status.

**First divergence.** In the traced release the socket (fd 3) had no readable
data at registration. PID 39 entered syscall 271 with arguments
`[0x7fffffffeb40, 1, 0, 0, 8, 0]`. Helios rewound RIP from 0x800698ca to
0x800698c8 but installed the empty ready count (0) in RAX. The service then
wrote the globals and callback. On wakeup the exact same instruction executed
syscall **0**, a zero-length read, using the pollfd address as the descriptor.
It returned 0 and left revents zero. Thus the value reaching line 2216 was
zero. The earlier normal and traced failures have separate serial logs and
terminal screenshots. The Alpine APKBUILD at aports revision
`5960a969742897aba03257e84f0aa40f3c1e84d6` uses the upstream release without patches.

**Correction.** Helios now checks the shared descriptor readiness and parks
under the scheduler lock. A parked call preserves its Linux syscall number,
rechecks descriptors on wake, and publishes a count and revents only when the
call completes. Finite waits preserve an absolute monotonic deadline. Poll
uses the signal context machinery shared with pselect for supported signals.
There are no new compositor or application rules.

**Native qualification.** The final authenticated KVM sessions on 1, 2 and 4
vCPUs each parked the actual Alpine client on an empty stream, received the
server response during the wait and replayed 271. Each returned 1/POLLIN and
completed the library roundtrip. The terminal capture shows the three
version-1 globals and a dispatch count of 5. The socket-pair probe separately
delayed a writer by 150 ms for both a finite and an infinite wait; it also
checked immediate readiness, two ready descriptors, a negative descriptor,
a closed descriptor, peer HUP/EOF readiness, a 50 ms expiration, zero timeout,
and SIGUSR1/EINTR. The probe and all three worker threads exited zero.

In every final fixture run the reaper recorded 713 user frames / 14 page
tables for wlround, 687 / 12 for pollwait and 2568 / 13 for the Wayland
service; each worker owned zero. Swap blocks and IPC entries cleared were
zero for each. Both pixel comparisons and same-UID unrelated-session refusal
passed. Logout retired the service and empty runtime directory. Both parent
leases settled; each retained its accounted 20,480 bytes of DMA. Pre-S5 had
zero descriptions and references; all three guests entered S5 and exited 0.

For the native run build `tools/tests/helios-poll-wait.c` with
`musl-gcc -Os -pthread`, stamp it and copy it as `/pollwait` alongside
`/wlround` on a copy of the QT-31 auxiliary disk. Build as in QT-31, adding
`SUNLIGHT_QT32_TRACE=1` to capture replay registers. Run the publication
guest driver with `--session-roundtrip --accel kvm --smp N` and separate
output directories. To exercise Qalculate use `--session-wayland`.

**Unchanged Qalculate.** Its pre-fix trace independently reproduced the
fixture's zero-length read and zero return, with pollfd address
0x7fffffffe180. On the corrected release the same client syscall replayed as
271 and returned 1 with POLLIN. Qt continued past dispatch into shell
integration discovery. Its terminal diagnostic identifies
`/mnt/qt/plugins/wayland-shell-integration/libxdg-shell.so`: mapping failed
with “Not supported”. The serial log records backing acquisition op 32
returning errno 95 for PID 39, request 160095. No shell integration loaded,
platform initialization failed and Qt exited 134. This is a different abort;
the capture is `final-qt/qt-stderr.ppm`. No individual Qt bind is proven by
the retained server log. No Qt surface, configure, buffer or visible frame
was observed. Arithmetic, keyboard, mouse, resize and close were not run.
The reaper recorded 76,653 user frames, 161 page tables and zero swap or IPC
entries. Both leases settled, pre-S5 refs and descriptions were zero, and
the guest entered S5 with QEMU exit 0.

The non-root session, nonempty runtime-directory retirement, historical
boot-root and dynamic exec-replacement gates remain open.
