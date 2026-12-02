# HELIOS-QT-13: immutable runtime objects

**PARTIAL. Mapping and deployment are BLOCKED.** The release runtime path
has no Ring 3 operation that can attest that a regular file belongs to an
immutable generation and retain that generation for the lifetime of a view.
The existing FAT attachment remains writable. QT-13 makes no runtime change.

| Candidate authority | Source finding |
| --- | --- |
| Trusted SunApp and executable provenance | The bundle resolver selects the program and its runtime configuration. Executable acquisition can snapshot a particular executable description; it does not freeze ordinary opens of the libraries or plugins. See [candidate staging](../../Qalculate.sunapp/README.md) and [description state](../../services/vfs_server/src/open.rs#L45). |
| Authenticated FAT object | [Attachment construction](../../services/vfs_server/src/directory/attachment/native.rs#L113) supplies a pinned object identity. The backend still supports [write and truncate](../../sunlight-fs/src/vfs.rs#L615). Pinning prevents premature object disposal but does not prevent changing its bytes. |
| Native, Helios and other authorized clients | VFS resolves the ordinary open and authorizes operations; [path policy](../../services/vfs_server/src/directory.rs#L500) includes private owner and StorageAdmin cases. [Description access and the private-publication seal](../../services/vfs_server/src/open.rs#L404) do not prevent another authorized open from writing or truncating the same object. A FAT attribute, alias check, or caller lacking write permission is not an object-wide guarantee. |
| Block transport | The [runtime attachment adapter](../../services/vfs_server/src/directory/attachment/native.rs#L70) issues sector writes. The [lease adapter](../../kernel/src/vfs_n1j_test.rs#L793) admits read/write authority; the [write opcode](../../kernel/src/vfs_n1j_test.rs#L850) authorizes the LBA against that lease, bypassing pathname permissions by design. The source file's historical test name is not evidence that the build route is read-only. |
| Replacement and withdrawal | [Existing withdrawal](../../services/vfs_server/src/directory/attachment/native.rs#L619) synchronizes and retires the storage lease. It does not expose an immutable generation that can outlive its mount and remain pinned by VM views. |
| Bootstrap, SHM and memfd | Seed bytes are immutable input; writable imports and ordinary runtime opens do not inherit that property. SHM and memfd retain memory objects, not authenticated file identities. Copying a mutable file into either cannot implement regular-file MAP_SHARED. |

**Required admission contract.** First provide a versioned runtime source
published by Ring 3 VFS. For a dedicated FAT image, this means validating a
new generation on a separately provisioned extent whose transport
authorities cannot mutate it while published or retained: the attachment
must be read-only and overlapping write-capable leases, raw transport routes
and in-place replacement must be excluded. An alternative is a VFS-owned
sealed object backend with no surviving writable alias and no writable
storage dependency. Authenticate provenance after excluding writers and
before publication. VFS must reject all write and truncate operations
against that generation, including existing descriptions and independent
aliases. Replace by publishing a distinct generation; withdrawal closes
admission and keeps old backing alive until admitted views settle. A
digest, mount flag alone, or repurposed protected storage policy cannot
provide this contract.

VFS must issue a bounded mapping reference after authenticating the exact
regular-file open. Its identity must bind service epoch, mount incarnation,
backend object and immutable generation; it must include the fixed file
size. Independent opens of that identity resolve the same physical backing
page for each file offset. The kernel can then reuse
`AddressSpace::map_shared_region_protected` and the region ledger to install
read-only, non-executable PTEs with a protection ceiling. Retain separately
from the FD. Check offset and length arithmetic, zero the tail of the actual
last file page and provide Linux file-EOF faults for whole pages beyond EOF.
The 18,664-byte input spans five pages, with 2,280 bytes in the final page
if EOF is 18,664. Admit bounded pages, objects, regions and references before
commit; rollback provisional resources on any failure. Unmap and process
exit must retire translations before releasing frames. Service retirement
must close admissions and settle pending operations and retained views
without rebinding them to a successor epoch.

**Qualification boundary.** The unchanged strict and no-growth guards
passed; the serial kernel host suite passed 228 tests. No QT-13 guest or
immutable fixture ran. The [QT-12 report](helios-qt-shared-file-mapping.md)
remains the guest baseline: mutable shared mappings returned errno 22;
Qalculate inspected the Wayland plugin but rejected the exact shared mmap
pattern and exited 134. Plugin load, platform initialization, Wayland
connection, surface creation and first frame have no QT-13 result. QT-12
settlement, ordinary release shutdown and independent memfd/Wayland,
private mapping, dynamic linker and SIGABRT controls do not qualify
immutable views.

After admission exists, extend the generic musl fixture to compare frame
identities across overlapping opens, close both FDs while views remain
live, exercise all mutation paths and protection escalation, and check
the last page and beyond-EOF faults. Inject allocation failure and compare
exact frame, region and reference totals across rollback, unmap, exit,
replacement and service retirement. Keep the mutable rejection as a
negative control, then run the unchanged candidate in the authenticated
release session. See the [results ledger](helios-qt-immutable-runtime-mapping-results.json)
for current and carried evidence.
