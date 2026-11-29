# VFS-C2K6E: Final residual ownership retirement

**Ownership PASS; qualification PARTIAL.** Strict ownership fell from 14 to
zero references. No-growth passed before and after with zero additions.
Both checks and their inventory baseline are unchanged. See the
[results ledger](vfs-final-residual-ownership-retirement-results.json) for the
literal C2K6D findings and `target/vfs-c2k6e` for fresh logs.
The normal guarded Phase 3.0 boot passed after both ownership checks passed.

| Original location in the kernel | Disposition |
| --- | --- |
| `arch/x86_64/syscall.rs:6471` | Removed the unused kernel resolver behind native ResolvePath, Chdir fallback and legacy cwd publication. Authenticated directory transitions are retained. |
| `arch/x86_64/syscall.rs:8405` | Removed dead Helios faccessat stat fallback. Synthetic procfs remains; ordinary paths return the existing EIO. |
| `arch/x86_64/syscall.rs:8694` | Removed dead Helios readlinkat stat fallback. Synthetic procfs remains; ordinary paths return the existing EIO. |
| `arch/x86_64/syscall.rs:11804` | Removed dead native DirSync fallback; argument validation and existing EIO remain. |
| `arch/x86_64/syscall.rs:11847` | Removed dead native Chmod fallback; user-copy validation and legacy failure remain. |
| `arch/x86_64/syscall.rs:11888` | Removed dead native Chown fallback; user-copy validation and legacy failure remain. |
| `main.rs:2233` (symbol) | Deleted the empty global namespace slot; no initializer remained. |
| `main.rs:2233` (namespace type) | Deleted the type reference and the unused KernelDisk backend wrapper; kernel block transport remains. |
| `memory/tmpfs.rs:41` | Deleted the kernel tmpfs construction and unused PMM allocator registration. Hosted quota, zero-fill and reclaim checks remain; native replacement not run. |
| `storage_partition_test.rs:2` | Deleted import in an unlinked historical partition fixture. |
| `storage_partition_test.rs:17` | Deleted empty kernel namespace lock in an unlinked historical partition fixture. |
| `storage_partition_test.rs:71` | Deleted historical FAT mount; service-owned authenticated attachment/reopen and bounded transport have independent coverage. |
| `storage_partition_test.rs:73` | Deleted historical secondary namespace construction; protected I/O exercises the existing authoritative namespace. |
| `storage_partition_test.rs:74` | Deleted historical RAMFS mount; required immutable bootstrap image and archive paths are unchanged. |

The obsolete syscall arms were reachable, but no producer initialized their
namespace. Retirement preserves their existing fallback failures and keeps
authenticated VFS operations and synthetic procfs in place. Neither fixture
provided bootstrap resources. Init, VFS and TTY image provenance, the Limine
archive, block extents and authenticated device publication remain unchanged.

The historical partition source was never linked at this baseline. Its host
recipe and expected markers are retained as historical evidence. Protected
boot tests exercise the service-owned mount, file bytes, close and sync
settlement, and closed images; hosted tests cover superfloppy, MBR and GPT
boundaries and authenticated service attachment/reopen. The exact three-layout
guest rewrite and restart workload was not ported or rerun. The retired
native tmpfs fixture used a kernel allocator; hosted tmpfs tests cover its
quota, sparse zero-fill and reclamation semantics. A corresponding native
quota and memory accounting gate is not qualified by those tests.

Both historical compressed logs reached archive acquisition, namespace
readiness, required fstab completion and swap policy. The first missing
marker was `[SESSION-FOUNDATION] SERVICE_READY PASS`. The supervisor logged
failure to resolve `User=root` for `uac_service`, a required sessiond
dependency. Credential lookup sends GETPWNAM to VFS. VFS opened the account
file in its own namespace, closed it and tried reopening it through libc.
That delegated read depended on a kernel filesystem route for the VFS process
itself. VFS now reads public account records from its existing local handles.
Fresh optical-only BIOS and UEFI guests both applied fstab, admitted and
loaded sessiond, reported both readiness markers and reached eligible bundles.
No archive format or session service changes were needed.

Protected boot passed on BIOS and UEFI at two vCPUs, including Native and
Helios I/O, busy and clean shutdown settlement, and exact closed FAT image
checks. The initial invocations omitted `--busy` with `--shared-namespace`;
the serial showed successful settlement but the harness rejected the wrong
expected first marker. Those failures are retained alongside the corrected
runs. Binding-loss settlement passed at two vCPUs. Persistent KV passed
two-boot recovery, orderly shutdown, FAT integrity, and closed-image record
comparison. Release builds and the
no-default-features check passed. Hosted filesystem and IPC tests, 100 VFS
tests, 122 registration tests and all 21 parallel descriptor tests passed.

The previous [94-case Native C/C++ matrix](vfs-native-c-cpp-regression-closure.md)
remains separate evidence, as do the unresolved broader hosted libc failures.
These bounded runs do not establish integrated production qualification.
