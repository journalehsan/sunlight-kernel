# HELIOS-QT-44: native listener descriptor-bearing stream writes

**PARTIAL.** The existing QT-43 replay identifies the failure on the authenticated
Wayland connection. In `target/helios-qt-43/qt-replay/serial.log:4908`, Qt PID
39 used fd 3 (handle 33554432) on destination ring 1 of the native listener
published at `/run/user/0/wayland-1-1`. It sent one 48-byte iovec, flags
0x4040, and one 20-byte SOL_SOCKET/SCM_RIGHTS cmsg (donor fd 13, handle
3145729). The payload-length branch returned -EOPNOTSUPP (95) before
descriptor retention. The 292-byte trace was Alpine. Neither trace is a
socketpair diagnosis.

The syscall stages at most one existing 4096-byte ring's worth of bytes,
using fallible allocation before descriptor retention. Under the pipe lock,
the sender publishes the retained reference at the current write position
and copies the prefix that fits. A positive return counts exactly that
prefix; its suffix is an ordinary stream write. An occupied marker or full
ring returns EAGAIN without adding another reference to the ring. The
existing receiver stops at the marker and installs the descriptor before
consuming its first byte. Socketpair descriptor delivery remains unsupported.

Build the small musl client with `musl-gcc -static -O2 -DSUNLIGHT_SESSION_CLIENT
-DSUNLIGHT_RIGHTS_BATCH tools/tests/helios-wayland-client.c -o batch`, then
run `tools/stamp_helios_elf.sh batch` before installing it on the auxiliary
disk. From the authenticated desktop terminal, run it with one of 48, 16,
17, 292 or 4096 as argument. It sends a pool request and buffer request,
padding larger batches with valid surface damage requests. Its 48-byte
case matches the guest call shape; the diagnostic did not dump Qt's bytes.

On one vCPU the first four sizes returned their full length. The 4096-byte
case returned 4084; the client continued without resending the descriptor.
For each case the server logged a pool with fd_mark=0, rendered two frames
from the memfd after the client closed the descriptor, and produced hashes
f2d6fd05 and 21373585. All five clients observed releases and exited zero.
Evidence: `target/helios-qt-44/stamped/serial.log`. These are protocol and
pixel checks, not a byte-for-byte receiver dump or an exact resource census.

The release build, both unchanged ownership guards, 21 descriptor tests,
176 IPC unit and 9 integration tests, and 6 Wayland geometry/region tests
passed. The first unstamped fixture failed before sendmsg (unknown native
syscall 218, page fault); its run is excluded. Allocation failure, forced
EAGAIN, pending-right cancellation and exact resource counts are unqualified.

The same stamped 48-byte fixture on the unchanged QT-43 kernel returned -95
on native ring 1 (`target/helios-qt-44/baseline/serial.log`). On 2 and 4
vCPUs all five corrected cases passed. The 4096-byte case returned 4096
and 4084 respectively. Both runs ended with zero VFS descriptions and refs,
two vacant storage parents with inactive leases, ACPI S5 and QEMU exit 0.

**Authentic Qt first frame: PASS.** The release built with
`SUNLIGHT_QT27_CASE=wayland` published the Qt plugins. The server accepted
a 163840-byte pool with fd_mark=0, attached buffer 11 to surface 6 and
committed frame 1 (hash 10c4dd0f). The desktop reported the window visible.
`target/helios-qt-44/qt-wayland/qtframe.png` shows the actual label and
button, but their text renders as missing-glyph boxes. The authentic
client's receipt of the release event has not been independently captured.
The earlier 150-second timeout during loading and a replay built without
Qt plugin publication do not qualify application or transport behavior.

**Qalculate startup: PARTIAL.** A fresh four-vCPU authenticated desktop
launched the unchanged 3248352-byte `/mnt/qt/qalculate-qt` and began
mapping its libraries as PID 38. See `target/helios-qt-44/qal/serial.log`.
An earlier command typed while the Qt window held focus did not launch
Qalculate or reach S5. That Qt capture has no clean-exit claim.
