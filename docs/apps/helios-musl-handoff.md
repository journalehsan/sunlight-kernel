# HELIOS-QT-04 · Authenticated musl interpreter handoff

**PASS for the release probe.** The unchanged QT-03 executable ran twice in
SunlightOS after an ordinary authenticated root login. Both runs printed
`musl dynamic baseline: symbol, data and BSS OK` and exited **42**. QEMU hardware
breakpoints confirmed CPL 3 at the interpreter entry and at the application
entry. The historical diagnostic lifecycle guest suite remains **BLOCKED** at
build time.

## Launch contract

The [QT-03 qualification](helios-qt-musl-interpreter.md) identified the missing
contract between acquisition and image construction. Native spawn received
one service snapshot, and the historical GNU path selected an embedded
interpreter only in a diagnostic build. QT-04 retains the authenticated
application snapshot while it reads the interpreter under the same caller
identity, VFS receipt and restartable spawn continuation. VFS settles the
application description before opening the interpreter. The kernel holds one
bounded launch buffer reservation across both reads and revalidates launch
authority before building the child.

This release binding accepts a Helios dynamic PIE declaring
`/lib/ld-musl-x86_64.so.1` through an absolute VFS launch path. Its interpreter
is acquired as an executable sibling using the same Ring-3 VFS admission. The
binding pins the byte length and SHA-256 of the staged Alpine musl 1.2.6-r3
artifact. The requesting process supplies neither the interpreter location
nor its expected digest independently of the binding. VFS applies its
existing permissions, namespace and descriptor rules throughout.

The historical handoff and release path share dynamic ELF classification,
bounded segment planning, the ELF page mapper, stack construction and
auxiliary vector setup. The release app and interpreter each have a 16 MiB
image window. The existing private child transaction builds the image before
requesting authenticated publication. In the successful guest it supplied
`AT_BASE=0x80000000`, `AT_PHDR=0x20000040`, `AT_PHENT=56`, `AT_PHNUM=13` and
`AT_ENTRY=0x20001050`. The initial RIP was `0x8006c185`. The stack also uses
the authenticated application path for `AT_EXECFN`. musl resolves and
relocates the existing DSO through ordinary Helios opens and private
service-backed mappings.

- [Executable acquisition](../../kernel/src/arch/x86_64/syscall_executable.rs)
- [VFS snapshot continuation](../../kernel/src/ipc/vfs_registration/executable.rs)
- [Image planning and mapping](../../kernel/src/process/elf_loader.rs)
- [Private image and initial stack](../../kernel/src/process/spawn.rs)

## First release attempt and correction

The first boot acquired and mapped both images, published PID 37 and ran
musl, which exited 127. The earliest reported error was
`Error loading shared library libhelios-baseline.so: No such file or directory`.
Musl's `fixup_rpath` reads `/proc/self/exe` to expand the kernel-mapped
application's `$ORIGIN`. The then-current readlink branch in
`syscall_procfs.rs` passed that path to `Node::lookup`, which returned ENOENT.
The follow-on RELRO diagnostic came from the ELF-segment exclusion in
`sys_mprotect`. That rejection returns EACCES. Musl's diagnostic used the
prior ENOENT string. The scheduler reaped PID 37 with 687 user frames and
12 page tables reclaimed. [musl 1.2.6 loader source](https://raw.githubusercontent.com/ifduyue/musl/v1.2.6/ldso/dynlink.c)

The correction gives `/proc/self/exe` the launched image's authenticated
path for this handoff. The mapper marks only validated, writable
`PT_GNU_RELRO` pages as sealable. The ledger and PTE transaction permit those
pages to change to read-only while rejecting restoration of write permission,
addition of execute permission and unmapping through that policy. Static
Native and Helios still use the original mapping policy.

- [Executable identity readlink](../../kernel/src/arch/x86_64/syscall_procfs.rs#L71)
- [RELRO range validation](../../sunlight-elf/src/lib.rs#L499)
- [Mapping protection policy](../../kernel/src/process/region.rs#L162)
- [PTE protection transaction](../../kernel/src/process/mmap.rs#L1601)

## Guest evidence and settlement

The default-feature release kernel was built with
`cargo build --locked --offline --release -p sunlight-kernel`. The replay used
OVMF, QEMU TCG with two vCPUs, no network interface and the ordinary
authenticated shell. FAT media carried the original 18,408-byte executable,
670,312-byte interpreter and 16,400-byte DSO. The executable SHA-256 is
`47b8a41f021508fe41b646810a6058af48793016239326cfbffa3fe4925851b8`.

| Gate | Status | Evidence |
| --- | --- | --- |
| App and interpreter acquisition | PASS | Ring-3 VFS delivered both snapshots and the interpreter digest matched. |
| Private image and publication | PASS | Both images and the initial stack were built before foreground publication as PIDs 38 and 39. |
| Ring-3 entries | PASS | The debugger observed interpreter RIP `0x8006c185` and app RIP `0x20001050`, both with CS `0x2b` and CPL 3. |
| Application output and exit | PASS | Both runs printed the expected line and the kernel and shell recorded exit 42. Each reap reclaimed 694 user frames and 14 page tables. |
| Missing and unauthorized interpreter | PASS | Missing sibling produced VFS errno 2. A same-size altered interpreter failed the pinned digest check. Both attempts ended before child publication. |
| Malformed ELF and allocation failure | PASS | Zero entry was rejected. In a separate instrumented release build, failure during interpreter mapping after three successful PMM allocations returned all frames, left zero VM regions, reclaimed the private root and left no published child. The malformed-input control showed the same cleanup. |
| Exact successful reap | PASS | The instrumented replay asserted zero owned frames and VM regions, reclaimed root, released kernel stack and cleared cleanup state for both successful children. |
| Static Native and static Helios | PASS | Native `stat` and embedded static Helios `/bin/hello-linux` exited 0 in the authenticated guest. |
| Release shutdown | PASS | The shell requested shutdown, VFS settled before ACPI S5 with zero descriptions and refs, QEMU exited 0, and both FAT volumes passed read-only checks. |

The two launches also reused the executable acquisition capacity after the
negative cases. The app snapshot slot had to be released before VFS could
allocate the interpreter snapshot, and the consecutive launches plus final
transport settlement exercised release of the interpreter descriptions.
The fault hook and rollback assertions were used only in the instrumented
replay.

## Regression results

Both unchanged VFS ownership guards passed with zero findings. The host
suites passed 14 ELF, 32 Helios ABI, 227 kernel VM and lifecycle, 123 VFS
registration and transport, and 21 descriptor tests. The release
no-default-features check passed. The kernel tests include a RELRO ledger
regression that rejects resealing as writable or executable and checks the
adjacent data region.

The historical diagnostic orphan lifecycle suite was **BLOCKED** at
`sunlight-fs/src/ramfs.rs:3460` by the compile-time
`INITRAMFS.len() <= RAMFS_MAX_ENTRIES` assertion. Its guest stage was
**NOT_RUN**. To rerun that suite, its fixture configuration needs enough
RAMFS entries for the debug fixture tree. The ordinary release and
instrumented lifecycle replays above both completed.

The first release attempt is recorded as **FAIL** and the corrected release
probe as **PASS**. Dynamic replacement via exec and the broader application
matrix were **NOT_RUN**. This implementation qualifies spawn of the pinned
musl runtime. It does not qualify a general runtime registry.

Evidence is under `target/helios-qt-04/`. The `final/` directory holds the
release serial log, QEMU command, Ring-3 trace, artifact digests and filesystem
check results. `run-1/` records the first failure. `fault/` and
`build-fault.sh` hold the instrumented lifecycle evidence and build recipe.
The [results ledger](helios-musl-handoff-results.json) records the exact
gate statuses and resource counts.
