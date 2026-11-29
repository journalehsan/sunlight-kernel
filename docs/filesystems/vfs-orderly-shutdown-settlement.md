# VFS-C2J3B orderly shutdown settlement

**PASS** for the isolated native VirtIO shutdown path. Overall qualification is
**PARTIAL**: the unchanged ownership gates still fail and the wider native
regression matrix was not rerun.

In the protected candidate, the existing power syscall closes ordinary file RPC
admission and uses the existing authenticated file continuation to request
settlement. Previously admitted operations can complete; close and preparation
abort remain available. A busy admission can fail and needs a new shutdown
request after outstanding work drains. No success is returned on refusal,
timeout or uncertain settlement.

The service enumerates committed device attachments through its authoritative
owner. For each it uses the existing closing transition, checks live handles,
synchronizes the filesystem, obtains the covering transport release pin,
withdraws the attachment and confirms lease release. The internal shutdown
request alone permits protected attachment retirement. Ordinary unmount still
rejects it. The kernel waits for the authenticated completion, then requires
vacant authority and idle transport before entering S5. A fenced lease is not
accepted as vacant.

| Isolated VirtIO inventory | Before request | Final pre-S5 |
| --- | ---: | ---: |
| Open service descriptions / refs | 0 / 0 | 0 / 0 |
| Committed attachments | 2 | 0 |
| Active leases | 2 | 0 |
| Pending block requests | 0 | 0 |
| Mapping users | 0 | 0 |
| Pending required flushes | 0 | 0 |
| Parents with unresolved ownership | 2 | 0 |
| Retained DMA bytes | 40,960 | 40,960 |
| Reclaimed DMA bytes | 0 | 0 |

The fixture preserves native and Helios reads, protected writable OPEN denial,
eight close acknowledgements and independent non-boot mutation and withdrawal.
It remounts the non-boot image so shutdown must settle both parents. The delayed
variant yields in the VFS service after settlement while holding its reply. The
trace requires acknowledgement release before the kernel's final inventory
and guest S5. Both independent `fsck.fat -n` checks pass, the boot image is byte
identical and the non-boot image differs by exactly the expected payload.

Both unchanged ownership gates **FAIL** before and after: 71 references and
four historical findings, respectively. The latter are `storage::mount`,
`linux_procfs::mountinfo_snapshot`, `sys_linux_statfs` and
`process::mmap::sys_mmap`. Full inventories and failed native attempts are
retained under `target/vfs-orderly-shutdown-settlement/`. Historical C2C
checksum verification remains **BLOCKED** pending the original manifest.
Native USB shutdown, service loss, publication failure compensation and fresh
C1E10–C1E12 native regression runs are **NOT_RUN**.

Use the PCI selector and reproduction command in
[protected boot I/O](vfs-native-protected-boot-io.md), choosing a fresh output
directory. For the delayed run, build with `vfs_shutdown_delay_test` and pass
`--delayed` to the same runner.
