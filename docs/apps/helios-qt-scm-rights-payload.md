# HELIOS-QT-43: descriptor-bearing Unix stream payloads

**PARTIAL.** The guest reproduces the 16-byte rejection on a socketpair.
The authentic Qt connection has a different peer; its rejection has not yet
been captured. There is no qualified production correction or first frame.

| Evidence | Result |
| --- | --- |
| Alpine Qt, QT-42 syscall trace | fd 3, socket inode 3753033, one 292-byte iovec, null destination, flags 0x4040 (DONTWAIT and NOSIGNAL), 20-byte SOL_SOCKET/SCM_RIGHTS control, one fd 13 (wayland-shm memfd); return 292 |
| Authenticated release socketpair, 1 vCPU | PID 38, connected AF_UNIX/SOCK_STREAM fd 3, handle 33554432; donor fd 5, handle 3145729. Flags 0x4040, one iovec, control length and cmsg_len both 20, level/type 1/1, one descriptor. At 15 and 16 bytes the native-listener lookup fails; at 17, 292 and 4096 the payload check rejects first. Both paths return EOPNOTSUPP (95). |
| Two send iovecs | The pre-change syscall rejects iovcnt other than 1 before the payload diagnostic. |
| Alpine musl fixture on Linux | PASS for all five sizes and two iovecs at 292 bytes, byte comparison, coherent mapped contents after fd closure, consecutive and mixed messages, EBADF, short send (219264), EAGAIN, retry, and peer closure. No host resource census. |
| Authentic guest Qt | Earlier run queued pool 10 and buffer 11 and painted. The first instrumented QT-43 attempt started qtframe but its 150-second exit wait expired; no Qt rights trace in that capture. No server receipt, attachment, frame screenshot or release qualified. |

The ordinary pipe ring holds 4096 bytes. The 16-byte ceiling is a syscall
staging limit for ordinary bytes accompanying a descriptor. Independently,
the parser accepts one descriptor (20 bytes of control or 24 with padding);
the destination pipe has one pending descriptor slot. Raising that staging
constant alone would leave socketpair admission, recvmsg delivery, multiple
iovecs, queueing and partial progress unresolved.

Evidence: `target/helios-qt-43/before/serial.log`,
`before-driver.log`, `alpine-current.log` under the same directory, and
`target/helios-qt-42/alpine.syscalls`. The current host fixture includes
more checks than the archived guest ELF. The captured guard logs have zero
findings; descriptor tests report 21 passes and IPC reports 176 unit and nine
integration passes. These are not guest transport or frame settlement tests.
Two- and four-vCPU qualification, complete application/FD/socket/SHM/VM/
Wayland accounting, both storage leases, S5 and QEMU exit zero are not
established. Qalculate first frame and interaction were not run.
