# HELIOS-QT-11: Wayland plugin isolation

**PARTIAL.** Two operations can produce the same Qt diagnostic. The first
failure occurs before a file mapping reaches the kernel. A subsequent,
independent read-only shared file mapping also fails.

The unchanged application on the original ordinary release reached a
191,827,968-byte LLVM reservation but exhausted the 900-second watchdog.
The separate 3,000-second release run with diagnostics enabled reached plugin
discovery, printed the libqwayland mapping error and missing xcb message,
exited 134, reaped 76,348 user frames and 161 page tables (zero swap blocks
and queued IPC cleared), and shut down. See
`target/helios-qt-11/{ordinary,full}/{serial.log,driver.log}`. The latter
uses the ordinary authenticated VFS/exec path, with an instrumented ELF.

**Metadata.** On the same plugin path, QtCore's QFile successfully opened
fd 4 but returned size zero. Linux syscall 332 (statx) is unsupported.
The staged musl's statx at +0x44a97 handles ENOSYS by calling fstatat with
the original flags. The descriptor request has an empty path and flags
0x1800 (AT_EMPTY_PATH | AT_NO_AUTOMOUNT). In sys_linux_newfstatat the
exact-equality empty-path check missed it; the unsupported-flags branch
returned linux_errno(22). QFile's zero-length map failed before syscall 9:
there is no failed mmap address, overlay or protection to report for this
step. The correction masks the no-automount hint before existing flag
validation; metadata still comes from the retained VFS description.

**Mapping.** With that correction the independent QFile test sees size
18,664. Its default file map issues Linux mmap(0, 18664, PROT_READ,
MAP_SHARED, 4, 0). In `sizefixed/serial.log`, PID 36, description 204,
epoch 1, the service mapper rejects flags 1 in
`kernel/src/process/mmap/service.rs::preflight` before address selection.
No existing interval intersected the logged hint range; a zero hint does
not select virtual page zero. `mmap_syscall_error` maps InvalidFlags to
-22. Alpine reads the same file and obtains plugin metadata. An eager
private copy cannot implement shared mappings of mutable files. No VM
exception, budget change, or kernel filesystem fallback was introduced.

**Actual application after correction: FAIL.** The ordinary release now
logs the mapper's InvalidFlags, the same Qt diagnostic, and exit 134.
With Wayland explicitly selected in a separate traced launch, Qt inspected
libqwayland.so and PID 37 issued syscall 9 with exactly the probe's six
arguments. Its authenticated fd 4 was description 3325, epoch 1,
incarnation 86, address-space generation 90. The rejection is at
`kernel/src/process/mmap/service.rs:153`; the raw syscall return is
`0xffffffffffffffea`. The loader did not reach Wayland initialization.
Both runs reaped 76,348 frames and 161 page tables, with zero swap blocks
and IPC entries cleared; release shutdown confirmed zero VFS descriptions
and references before S5. See `after/serial.log` and
`wayland2/serial.log:3442`. A read-only protection on this mapping does
not make its backing file immutable. Crossing this boundary requires
coherence with ordinary VFS writes, truncation and backing lifetime.

**SIGABRT (PASS for default, blocked and ignored initial dispositions).**
The trace shows self-tkill queued signal 6 while masked; restoring or
unblocking the mask made it deliverable. After resetting an ignored
disposition to default, the second tkill and unblock succeeded. The
syscall-return delivery list skipped SIGABRT; only scheduler-side fatal
delivery could win the race to musl's HLT. Baseline fixture exits were
134, 139, 139. The separate correction checks SIGABRT at syscall return,
honors masks and shared dispositions, and leaves a user handler pending.
All three corrected cases logged signal 6 termination and exited 134,
matching host SIGABRT (-6); each guest fixture reaped 687 frames and 12
page tables. Caught SIGABRT frame construction is not qualified. HLT and
the protection-fault handler are unchanged.

**Controls.** Both unchanged ownership guards passed; 228 host kernel tests
passed serially. The parallel rerun failed one accounting assertion (0 vs 4);
the failure is retained in host-final.log. The signal-only ordinary release completed native stat, static ELF,
musl (42), shared DSO (42), missing DSO (127) and ACPI S5 settlement.
QT-09's first and instrumented large-mapping fixtures remain PASS; its
second consecutive fixture timeout remains FAIL. The allocator census is
PARTIAL, both boot-root variants remain FAIL, and the historical 659-entry
RAMFS payload exceeds its 647-entry limit (BLOCKED). See the
[results ledger](helios-qt-plugin-isolation-results.json) for evidence.
