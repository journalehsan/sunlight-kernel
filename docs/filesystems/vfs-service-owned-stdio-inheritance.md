# VFS-C2K1: service-owned standard I/O inheritance

The protected candidate uses ordinary native spawn to launch either a native
or a Helios ELF with explicit standard I/O redirections. The production root
cutover remains blocked.

The old native adapter rejected service descriptors outright. Removing the
check alone would pass an opener-scoped token to a different caller; the
service indexes tokens by PID, incarnation and image generation, and the
opener's retirement would invalidate the token. Local dup and dup2 retain a
kernel row within one owner; they cannot give a different caller a service
reference. Linux process-form clone/fork is outside the supported ABI.
Supported Helios threads share their group's table. Helios executable launch
uses the same native spawn adapter before switching to the Linux syscall ABI.

The existing retained spawn now stages separate child rows for redirected
service descriptions. After authenticating the exact delivered retain, the
service obtains the three tokens from the kernel and installs aliases to the
same Ring 3 open description under the child's exact identity. Aliases for
repeated streams share one child row and preserve the backend cursor. The
kernel preserves source rights, revalidates the parent snapshots, and clears
close-on-exec on the explicitly mapped child entries as it does for ordinary
redirection. TTY defaults and pipe wiring finish under the scheduler lock
before enqueue. The existing dup, replacement, close, exec transfer and
retirement paths continue to own their respective operations.

If publication fails after retain, the existing abandonment path releases the
namespace receipt and sends the child's file-owner retirement barrier. The
private child drops its kernel references. On successful launch the child's
separate service aliases survive parent close and are removed on final close
or owner retirement. Parent and child acknowledgements are keyed by full
process identity even if the child never executes and its PID is reused.

The focused QEMU runner checks exact input and output bytes, the shared
stdout/stderr cursor, a pipe rendezvous that delays the child's file write
until the parent has closed the file, one injected post-retain publication
failure, exact child retirement acknowledgements, and zero remaining kernel
service descriptions and references. It does not qualify the runtime storage
cutover. Earlier full-boot runs hit an unrelated nonboot StorageCtl mount
failure; those logs remain separate.

All six historical saved-ELF failures remain in the C2K evidence. C1E10
populated and both C1E11 runs have empty serial logs; C1E10 unknown stops
during early ELF loading. The C1E12 logs have intermediate lease settlement
and publication ENOENT, but lack terminal fixture attestation. The saved
logs alone cannot distinguish artifact mismatch from fixture orchestration.
Fresh matching C1E10, C1E11 and C1E12 builds passed settlement and
closed-image checks for both unknown and populated FSInfo. The saved replay
failures did not reproduce with those source-built fixtures.

See the [results ledger](vfs-service-owned-stdio-inheritance-results.json)
for scoped verdicts and evidence.
