# VFS-C2K6C1 Native C capture regression closure

**PARTIAL.** The spawn regression is corrected and feature-off staging
passes. All 94 guest cases ran and settled on 1, 2 and 4 vCPUs; 91 met
their complete assertions on each configuration. The C stdout and stderr
probes and the C++ two-stream output probe passed exact byte comparison.
The unchanged full C stdio case exits 30 at append OPEN, which the service
route explicitly rejects. Both C++ runtime cases exit 0 but emit only the
exception line. Full fixture acceptance therefore remains **FAIL**.

The preserved 2-vCPU runner reached `spawn_with_stdio_env("/tmp/native-c.elf", ...)`
after creating its capture files and writing and reading back the ELF through
service-owned descriptions. Native syscall 39 returned `u64::MAX` (`-1`),
which libc reported as `Errno::Failed`. The admission retry explicitly logged
`[SYSCALL] spawn: path not found: /tmp/native-c.elf`. This is a source
selection failure, before fd lookup, ELF construction, or child publication.

The runner's authenticated boot root admitted ordinary file operations. But
the kernel's C2E executable selector only selected Downloads in that build;
`/tmp/native-c.elf` fell through to immutable embedded lookup and was absent.
The Ring 3 C2E service independently restricted executable OPEN to Downloads
without C2I1. Enabling only the kernel route therefore could not fix the
pairing. The fixture now selects the existing coordinated kernel and service
configuration together. Ordinary boots retain their existing feature selection.

The existing executable continuation opens the image under the caller's
retained receipt and execute permissions, reads the bounded snapshot, and
settles the executable token. The spawn adapter constructs a private child,
installs stdout, stderr and stdin through the existing service stream
derivation, and publishes only after the authenticated retained child
receipt and stream derivation are valid. Failure follows the existing
rollback and release paths. Neither executable loading nor stdio inheritance
has a second implementation.

Two intermediate failures are retained: a successful first child followed by
an attempt to unlink an absent work file (the native mutation ABI maps the
error to `-1`), and completed suites marked failed by an unrelated Linux
fixture's tagged getpid in the Native VFS service. The runner now checks the
work path before unlink and the Native service seed skips that Linux actor
probe. The fault gate is unchanged.

The feature-off staging probe boots the isolated runner with the coordinated
kernel features disabled and the service that implements private staging.
It uses synthetic bytes, checks rejection without HostKeyAdmin, checks the
mode and write-only descriptor, publishes and reloads exact bytes, refuses a
create-only collision, and checks close compensation by recreating the same
staging name. Its descriptor row and reference counts must return exactly to
baseline. Both configurations use the same service description path.

See the [results ledger](vfs-native-c-capture-regression-closure-results.json)
for gate verdicts and raw evidence. Historical C2K6B and C2K6C evidence
remains in its original directories. The unchanged strict guard leaves
normal guarded boot **BLOCKED**.
