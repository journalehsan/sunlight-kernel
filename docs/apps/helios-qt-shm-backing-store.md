# HELIOS-QT-42: Qt SHM backing store

The Alpine Qt 6.11.1 QWidget fixture requested **SHRINK | SEAL before
ftruncate**, then mapped its file shared and writable. It did not request a
write seal or call F_GET_SEALS in the captured backing-store sequence.

The fixture was the QT-41 ELF (SHA-256
533febb17efbe8e946bed95718861ed97221e7b314ee806a33a1019cb636c1c5).
The control used the cached Alpine root and the host Wayland compositor.
In `target/helios-qt-42/alpine.syscalls`, the first buffer followed this sequence:

| Operation | Alpine result |
|---|---|
| memfd_create("wayland-shm", CLOEXEC \| ALLOW_SEALING) | fd 10 |
| fcntl(10, ADD_SEALS, SEAL \| SHRINK) | 0 |
| ftruncate(10, 4173600) | 0 |
| mmap(NULL, 4173600, READ \| WRITE, SHARED, 10, 0) | 0x7f174be00000 |
| fcntl(10, DUPFD_CLOEXEC, 0); SETFD on duplicate | fd 13; 0 |
| close(10); sendmsg with SCM_RIGHTS containing fd 13; close(13) | 0; 292 bytes; 0 |

The corresponding `alpine.wire` records configure acknowledgement 10397,
pool 45, buffer 46 (940 × 1110, stride 3760), paint events for both children,
and buffer release. These dimensions come from the host compositor and do
not predict the guest allocation. The existing Helios per-file limit is
1 MiB.

The static Alpine musl probe in `tools/tests/helios-qt-shm-probe.c`
replays the syscall order and additionally checks the seal mask before and
after transfer, EPERM on shrink and further sealing, and coherent pixel
access after closing all descriptors and unmapping the writable view.
It passed on Linux at the observed allocation. This functional lifetime test
does not count physical frames.

Both unchanged ownership guards passed. The descriptor suite passed 21
tests, IPC passed 176 unit and nine integration tests, and the retained
geometry and region binaries passed three tests each. The sunlight-mm host
target ran zero tests. QT-41 artifacts remain separate and unchanged.

In the authenticated release desktop, both independent pixel checks passed.
The ET_EXEC probe exited 21 at the host-sized ftruncate. Its successful
preceding checks establish CLOEXEC, initially empty seals and successful
ADD_SEALS(3). At 65536 bytes it exited 40: sizing, writable shared mmap,
duplication and close passed; sendmsg on an ordinary Unix socketpair failed.
Helios rights_stream selects the native-listener channel, which differs from
the probe's socketpair. This failure does not establish that descriptor
transfer to the production Wayland server failed. The return codes identify
the failed expressions; they do not encode errno. The two applications
reaped 523 user frames each and 8 and 10 page tables respectively. These are
process counters, not a census of the memfd's physical backing.

The terminal capture `native/fixture.ppm` records errno 27 (EFBIG) for the
large probe and errno 95 (EOPNOTSUPP) for socketpair sendmsg. On Linux both
operations succeeded. In the real guest Qt path, `native/stderr.ppm` shows
configure/ack serial 1, Expose, client-side pool 10 (fd 13, 163840 bytes),
buffer 11 (256 × 160, stride 1024), and QWidget, label and button Paint.
Serial records a successful 0x28000-byte mmap and server-side geometry
and opaque region assignment. Qt then reports a fatal Wayland connection
error, “Not supported”. The server never logged this pool or a nonzero
attachment. The client exited -1, reaping 70818 user frames and 153 tables;
client teardown counted seven objects, zero regions and one surface.

This is an application exit after painting, not a capture timeout. One
candidate transport limitation is the 16-byte rights payload in
sys_linux_sendmsg; the Alpine trace sends 292 bytes. The guest trace lacks
the failing sendmsg arguments, so this is not a proven rejection branch.
No transport change or capacity increase was applied. First visible frame,
release, normal close and interaction did not pass. Qalculate remains gated.
The shutdown driver encountered a failed TTY shell capability lookup;
there is no post-application settlement or S5 pass in this capture.
