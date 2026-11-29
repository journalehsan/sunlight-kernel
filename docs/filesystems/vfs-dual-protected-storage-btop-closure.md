# VFS-C2K7E: dual protected storage and Btop

**PARTIAL.** The ordinary copied directory OPEN now uses the Ring 3
namespace outside Downloads. Full Btop and dual storage qualification
remain open. The [machine-readable ledger](vfs-dual-protected-storage-btop-closure-results.json)
separates fresh host checks from the preserved C2K7D guest record.

## Protected parents

**BLOCKED.** The integrated fixture loads the executable from a Limine ISO
and attaches separate VirtIO FAT disks. The immutable bootstrap provenance
does not identify either VirtIO FAT disk as a verified boot-volume parent.
The executable address request supplies addresses; it cannot bind a block
parent to verified boot media. The existing build opt-in plus first-parent
`SUNSTATE` policy authorizes the legacy single-target state layout. It
cannot independently identify a second parent as boot media, and a second
disk's label, PCI slot or fstab row cannot authorize it.

The missing contract is a trusted bootstrap input binding a verified boot
volume to the discovered physical parent and validated extent. The fixture
also needs a trusted state authorization that binds its writable extent to
a distinct physical parent without deriving authority from enumeration
order. A GPT identifier alone is a locator, not evidence of provenance.
Once both bindings exist, resolve and validate each extent, reject a
shared parent, and pass each through its existing authenticated parent
lease and Ring 3 prepare/commit path. Readiness must cover both live
receipts before admitting dependent services; withdrawal and settlement
must remain per parent. The existing first-parent policy and readiness
checks are unchanged. No dual attachment was authorized or implemented.

## Btop failure

The preserved terminal names the failed directory iterator open:
`/root/.config/btop/themes`, “Not supported”. Source tracing maps a
read-only Linux directory OPEN to the copied request's `OPEN_DIRECTORY`
bit and the Ring 3 Download fence's `Unsupported` response to errno 95
(`EOPNOTSUPP`). The historical trace does not record raw open flags or
associate earlier stat responses with pathnames; it cannot establish the
first unsuccessful filesystem call in chronological order. The root
login exports `HOME=/root`. The embedded namespace seeds
`/root/.config` but neither Btop directory; live existence after Btop's
configuration setup and the historical XDG environment were not captured.

The failure message precedes a genuine CPL 3 general-protection fault,
vector 13, error code 0, PID 40, RIP `0x60a4af`. Disassembly of the
unchanged bundle shows abort-path syscalls (including tkill with signal 6)
followed by the privileged `hlt` at that address. The historical trace
does not record the abort syscall returns. The fault handler marked the
process finished with code 139; this was not a normal exit or a page fault.
See `target/vfs-c2k7d/ordinary-1-final/serial.log` and the preserved
terminal captures in that directory.

The corrected OPEN retains the existing root and cwd handles, traversal
and read checks, and exact close behavior. The Downloads cwd and
dirfd-relative fences still apply. The hosted copied-channel test verifies
a successful directory OPEN, ENOENT for a missing child, and return to
the pre-open handle count after CLOSE. Helios service-backed
`getdents64` remains unimplemented and would still return ENOTDIR after
a successful service directory OPEN. No fixture directories or executable
budget changes were made.

## Evidence boundary

Both unchanged ownership guards passed before and after. Fresh host
checks passed 103 VFS service, 122 registration/lifecycle, 21 parallel
descriptor, and 277 focused storage/filesystem/compatibility tests.
The ordinary, isolated I/O, and service-loss release builds passed,
as did the no-default-features check.
There is no fresh Btop dashboard, Btop telemetry, normal Btop exit,
dual-parent settlement, closed-image FAT check, or ACPI S5 evidence for
this change. The one-vCPU acceptance gate is blocked; two and four
vCPUs were not run. C2K7D guest evidence remains unchanged.
