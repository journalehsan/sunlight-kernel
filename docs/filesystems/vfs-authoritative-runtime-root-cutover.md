# VFS-C2K authoritative runtime root cutover

**PARTIAL.** The existing isolated protected-boot candidate now checks the
original namespace inconsistency through ordinary native syscalls. The
production cutover was not implemented. No mutable kernel root or persistent
FAT constructor caller was retired.

The guest fixture creates a directory under `/tmp`, immediately stats and
enters it, then creates, writes, renames, reopens, reads and unlinks a relative
file. It checks that OPEN installs a service description. The same caller
then reads protected boot FAT. The existing Helios reader and independent
nonboot mount probes remain in the same boot. The harness accounts for both
added descriptions and their CLOSE acknowledgements.

The ordinary boot starts embedded init, VFS and independent TTY after
[kernel namespace initialization](../../kernel/src/main.rs#L2736). The VFS
image uses immutable seed resources and publishes a retained root through the
authenticated registration. [Init](../../services/init/src/main.rs#L145)
drains registration messages until it can read that root, then invokes
StorageCtl fstab before launching base services. The existing candidate
uses [private child staging](../../kernel/src/ipc/vfs_registration/ordinary.rs#L37)
and a publication receipt; shared workers require independent credentials and
shared cwd generation validation.

The production blockers are concurrent:

| Boundary | Dependency still present |
| --- | --- |
| Root and cwd | [Native launch](../../kernel/src/arch/x86_64/syscall.rs#L4926) selects file/stat routing by caller and applet; [chdir](../../kernel/src/ipc/vfs_registration/chdir.rs#L239) can still resolve in the legacy namespace. Root metadata alone does not activate generic OPEN or mutation routing. |
| Admission and execution | The same native launch path rejects inherited service-owned stdio. The legacy executable path remains for sources outside the copied acquisition contract. Immutable embedded binaries and read-only boot inputs remain required for bootstrap. |
| Trusted state and persistence | Early `/state/users` setup still follows the legacy persistent attachment in `init_kernel_vfs`. The protected boot fixture establishes boot ownership; it does not establish equivalent trusted state publication. The legacy KV open check also remains in [OPEN dispatch](../../kernel/src/arch/x86_64/syscall.rs#L6389). |
| StorageCtl | [Legacy dispatch](../../kernel/src/arch/x86_64/syscall.rs#L6196) still reaches the persistent producer in [storage.rs](../../kernel/src/storage.rs#L234). The candidate's successful on-demand mount does not establish ordinary fstab and manual visibility for unselected callers. |
| Mount observation and mappings | Kernel topology still serves `mountinfo_snapshot`, kernel capacity still serves `sys_linux_statfs`, and legacy regular-file descriptions still supply `process::mmap::sys_mmap`. |

The coordinated activation must publish required boot and trusted state mounts,
run fstab through the same owner with a bounded bootstrap exception, and bind
ordinary callers and workers to that retained namespace before dispatch. It
must carry trusted file policy, executable provenance and stream inheritance
across that boundary before removing the legacy producers and readers. Neither
ownership guard was changed. See the [results](vfs-authoritative-runtime-root-cutover-results.json)
for separate hosted, guest, and release build evidence. Historical C2C checksum
verification remains **BLOCKED** without the original manifest.
