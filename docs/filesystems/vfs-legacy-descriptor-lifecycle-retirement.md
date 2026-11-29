# VFS-C2K6B legacy descriptor lifecycle retirement

**PARTIAL.** Three kernel namespace references were removed from Helios
descriptor consumers. The unchanged strict guard reports 39 references,
down from 42. No-growth passes with zero additions. Normal guarded boot
remains **BLOCKED**.

## Removed dependencies

| Previous source site | Retirement |
| --- | --- |
| `linux_at_path`, line 8323 | Removed legacy directory-handle stat and pathname reconstruction. Retained service directory operations still submit the authenticated directory token and epoch. The pathname adapter keeps absolute, cwd-relative and procfs resolution. |
| `sys_linux_getdents64`, lines 8642 and 8684 | Removed legacy directory metadata lookup, pathname enumeration and the associated kernel cursor mutation. Procfs keeps its synthetic enumeration. The fallback preserves EBADF for an absent descriptor and ENOTDIR for an installed regular descriptor. |

The last generic legacy OPEN producer is gone. The remaining protected staging
constructor creates only private regular files and grants WRITE and FSTAT
with CLOEXEC in builds without `vfs_c2e_candidate`. The opt-in Native C
fixture constructs regular stdio captures. Immutable executable and boot
resource acquisition does not install a legacy descriptor. The partition and
tmpfs fixtures do not install one either. The tree contains no publisher for
the legacy global namespace slot. The Native C fixture still expects that
slot to be populated, so its capture path needs a fixture migration before
the descriptor type can be removed safely.

## Lifecycle boundaries

| Path | Ownership and remaining dependency |
| --- | --- |
| READ, WRITE, SEEK, FSTAT and CLOSE | Native and Helios ordinary syscalls resolve an opaque service token with caller identity, rights and epoch. VFS owns file data and the shared cursor. Legacy regular-file dispatch remains in source for the protected staging and Native C producers. |
| Duplication, replacement and stdio inheritance | The existing kernel table retains the same description, rights and shared cursor. Replacement releases the displaced reference; a final service release carries the opaque token and epoch. Staged service stdio retains the description before publication. Retained publication still rejects legacy descriptors. |
| Worker inheritance, CLOEXEC, exit and exec | Existing descriptor incarnation checks, reference release and file-owner retirement remain in place. The legacy final backend close remains in syscall and scheduler cleanup while regular-file producers are present. |
| Failed publication and outstanding operations | Existing registration compensation and cancellation use the original caller and token identity. Service withdrawal invalidates the binding while leaving the local references available for explicit close or retirement. |
| Private mmap, other descriptors and boot storage | Private file population uses the existing retained service continuation. Procfs, TTY, pipes, sockets and other kernel descriptor classes retain their dispatch. Protected staging and early FAT discovery are outside this slice. |

The no-default-features check required two configuration corrections. StorageCtl
preserves target validation and drops the parsed target in configurations
without a consumer. The uncompressed bootstrap seed is bound only when
persistent boot mount configuration consumes it. Kernel diagnostics remain
enabled.

The [results ledger](vfs-legacy-descriptor-lifecycle-retirement-results.json)
records the exact before and after inventories, raw evidence, and the status
of each qualification.

## Qualification

| Check | Status | Evidence |
| --- | --- | --- |
| Ordinary, isolated I/O and compressed release configurations | PASS | Fresh kernel builds and ELF hashes. |
| No-default-features check | PASS | StorageCtl and bootstrap bindings corrected. |
| Host descriptor, filesystem, IPC, VFS service, registration and scheduler regressions | PASS | All 21 descriptor tests ran in parallel. The registration suite passed all 122 tests. |
| Isolated Native and Helios shared namespace, descriptor I/O and private mappings | PASS | 1, 2 and 4 vCPUs. The guests reached ACPI shutdown after exact service and lease settlement. Both closed FAT images passed payload, whole-image and filesystem checks. |
| Service stdio, mixed descriptors and failed child publication | PASS | Native and Helios inherited service stdio. A pipe-gated child used the file after parent close with TTY and socket I/O. Three published child owners and one refused child owner retired at zero service rows and references. |
| Native exec and exit | PASS | The replacement image lost its CLOEXEC description and used its surviving description at the original cursor. One surviving token transferred. Both image owners retired at zero final service rows and references. |
| Outstanding private mapping operations | PASS | D2B on 1, 2 and 4 vCPUs. Each guest recorded seven exact caller settlements, including caller retirement with a late reply, normal completion and service withdrawal. Every caller settled with zero service references and owned frames. |
| Native and Helios binding loss | PASS | The 2-vCPU guest retired VFS at exactly three descriptions and four references. Helios rejected stale READ, FSTAT and SEEK and new OPENAT and NEWFSTATAT. Both aliases closed and a repeat close failed with EBADF. The guest returned to zero descriptions, references and unresolved storage ownership. Both FAT images were byte-identical and passed fsck. |
| Exec while the same image has a parked private mapping operation | BLOCKED | The existing single-executor fixture cannot execute that overlap. |
| Native C capture execution and normal integrated startup through shutdown | NOT_RUN | The isolated workload covers the service-owned runtime paths. |
| Strict ownership / no-growth | FAIL / PASS | 39 strict references remain and zero additions were found. |
| Normal guarded boot | BLOCKED | Strict ownership still fails. |

The Helios loss probe records the existing ABI behavior. The native result
translation maps the raw service EIO to EBADF for stale descriptor calls
and OPENAT. NEWFSTATAT reports EAGAIN during failed stat admission. The
initial assertion failures, the shared-namespace invocation that omitted
`--busy`, and the D2B attempt with the ordinary default init remain in the
evidence directory.
