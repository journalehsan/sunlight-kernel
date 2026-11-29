# VFS-C2K7D protected boot and executable acquisition

**PARTIAL.** The documented ordinary storage contract provides one protected
first-parent mount. Simultaneous protected `/boot` and `/state` remains a
mandatory acceptance gate and is **BLOCKED** on a storage policy decision.

## Protected storage

The ordinary runner boots from the Limine ISO and attaches a FAT32 `SUNSTATE`
superfloppy and a separate auxiliary FAT32 superfloppy at VirtIO PCI slots
`00:0a.0` and `00:0b.0`. The first matching PCI device becomes the boot-block
parent. With `SUNLIGHT_TRUST_LEGACY_STATE=1`, the first-parent FAT superfloppy
label selects trusted `/state`. An ordinary untrusted FAT superfloppy on
that parent selects read-only protected `/boot`. The eligible single
partition path selects `/mnt`, subject to configured PARTUUID fencing.
Limine's immutable boot resources have separate provenance. See the
[first-parent storage contract](vfs-authoritative-trusted-state-publication.md)
and [boot-block selection](../../kernel/src/main.rs).

The bootstrap-only handoff obtains a single source and target, then uses
the existing protected prepare and publish protocol. Init waits for the
committed publication and applies fstab before admitting base services.
The default `bootfs` and `tmpfs` entries describe boot-owned mounts.
StorageCtl applies explicit FAT entries and the automatic auxiliary
`/mnt`; it does not create protected mounts from those descriptive rows.
The fstab parser excludes `/boot` and `/state` as generic FAT targets.
Moving `SUNSTATE` to the second slot removes trusted-state admission.
Adding another disk or partition does not provide a second protected
selection. See [init](../../services/init/src/main.rs),
[StorageCtl](../../sunlight-utils/src/bin/storagectl.rs), and the
[fstab parser](../../sunlight-fs/src/fstab.rs).

The missing attachment is the documented mutually exclusive selection
policy. The dual-attachment acceptance assumption exceeds the supported
topology. To require both, the storage contract needs to specify the trusted
identity or provenance of each independent parent or non-overlapping
extent, and authorize init to prepare, publish, and verify both receipts.
That decision must preserve read-only boot, trusted state, and independent
lease settlement. The current publication logic needs no correction for
its documented single-target contract. The runner retains the dual-mount
requirement.

## Executable acquisition

The bundled Btop ELF is **2,754,744 bytes** with SHA-256
`6632acc21bb187f692df3fe09c13a36ce97fe5775698bcc937342603801cce29`.
The original C2G source used a 1 MiB cap. The C2I2 change
(`ca772f3bf`) raised it to 2 MiB to cover the measured TLS and dialogd
artifacts while bounding temporary copies. The cap is now **3 MiB**
on the shared wire, service capture, and kernel admission paths. The
kernel build tracks the shared wire source as an input to the embedded
VFS service build. See the [C2I2 budget](vfs-scalable-executable-sources.md).

| Temporary payload | Btop | Maximum |
| --- | ---: | ---: |
| Ring-3 anonymous snapshot, rounded to 4 KiB pages | 2,756,608 bytes (673 pages) | 3,145,728 bytes (768 pages) |
| Kernel heap reservation requested by the loader input | 2,754,744 bytes | 3,145,728 bytes |
| Simultaneous snapshot backing and kernel reservation | 5,511,352 bytes | 6,291,456 bytes |

These are source-derived backing and reservation sizes. Allocator metadata,
page tables, bounded IPC staging, and destination ELF mappings are outside
the table. The existing copied transport uses 4,272-byte frames, one
4,096-byte service PREAD scratch buffer, and kernel completion payloads
of at most 4,096 bytes. Each PREAD completes before requesting the next
chunk, so staging does not scale with executable length. The service reads directly into its
snapshot mapping under the namespace lock and serves 673 positional
chunks for Btop. The mapping is outside the service heap. The kernel uses
a single fallible exact reservation in its existing 16 MiB heap. The
ordinary namespace has one shared snapshot slot, and the kernel has one
parked acquisition and one loader buffer slot. There is no added idle
payload allocation or increase to either heap. Live allocator overhead
and injected native low-memory measurements are **NOT_RUN**.

A single authenticated OPEN binds the retained description, captured stat,
and snapshot bytes. PREAD uses the same token and epoch throughout. On
success the kernel queues the reserved CLOSE before ELF image construction
and releases the input vector and slot after the existing eager loader
returns. Capture errors drop the mapping and slot and close the backend
handle. Reserve failures, invalid or short replies, canceled publication,
caller retirement, and registration withdrawal use existing settlement and
drop paths. Process admission and ELF validation continue through the
existing loader. The copied Native OPEN flag mask now accepts `O_NOFOLLOW`
for bundle validation, matching the copied Linux path. The current service
namespace has no symlink objects.

The hosted copied-channel test uses the actual bundled bytes, replaces and
mutates the source during acquisition, verifies the complete snapshot,
passes the bytes through the Linux ELF segment planner, and checks the
description and publication inventories. The same test covers the cap,
oversize input, injected reserve failure, bad input, cancellation and
withdrawal. The registration host fixture now supplies the production
auth-broker field with the unprivileged default.

## Actual Btop execution

Bundle lookup, authenticated executable acquisition, ELF loading, and
process execution **PASS**. The ordinary shell launched `btop` as PID 40.
Serial records show the service's `mmap` request for `0x2a08b8` bytes,
the four Linux load segments and entry point `0x433081`, and foreground
publication. The first replay exceeded the existing five-second TTY
reply budget while the shell was acquiring the ELF. The Enter command
reply now has a 15-second bound. The ordinary key and initial handshake
deadlines retain their existing budgets.

Dashboard rendering, Btop filesystem telemetry, and normal application
termination **FAIL**. The terminal captured the actual Btop exception
`directory iterator cannot open directory: Not supported [/root/.config/btop/themes]`.
The service's copied directory OPEN applies its Downloads-only check
even to this ordinary home path. Helios `getdents64` currently has a
synthetic procfs path only and returns `ENOTDIR` for an installed service
description. Extending only directory OPEN would therefore leave Btop
without authoritative directory enumeration. The existing path-based
READ_DIRECTORY request has no retained directory token. That runtime
work remains outside the acquisition and protected storage changes.
See [directory OPEN](../../services/vfs_server/src/directory.rs#L359)
and [Helios directory enumeration](../../kernel/src/arch/x86_64/syscall.rs#L8101).

Btop entered the alternate terminal screen and printed the error.
It exited with code 139 after a ring-3 general-protection fault at
`0x60a4af`, the ELF's `hlt` instruction after its abort-path syscalls.
The TTY recorded code 139 and the scheduler reaped the process.
The evidence preserves both the terminal capture and the serial trace.
This is a runtime failure after successful acquisition and loading.

## Ordinary one-vCPU qualification

The final replay passed ordinary startup, authenticated login, persistent
KV, and the Native and Helios shared workload. The shared workload ran
after Btop exited. Its three mutable executables acquired successfully
and exited zero, confirming the acquisition slots were available again.
It verified service-owned stdio, sync and append, private mappings, and
authoritative mountinfo and statfs for `/mnt` and `/state` independently of
Btop. The default fstab application and manual StorageCtl publication
and withdrawal passed. An explicitly required persistent PARTUUID
entry was **NOT_RUN** under the default configuration.

QEMU exited zero after ACPI S5. The final census recorded zero service
descriptions, references, active leases, committed attachments, pending
blocks, transport requests, flushes, DMA mapping users, and unresolved
parents. Each parent retained 20,480 bytes of device DMA and reclaimed
zero bytes. Independent read-only FAT checks passed on the closed images.
The KV parser verified the exact `public:c2k7c = integrated` record and
empty broker store. Independent byte comparisons matched all four
auxiliary seeds and the state payloads `users/0/SHARED.TXT = native+n+h`
and `users/0/RESULT.TXT = R`.

The qualification runner exited 1 for Btop runtime and protected
`/boot`. The pre-S5 census and subsequent acquisitions verify resource
settlement even though Btop itself terminated abnormally.

## Regression validation

The unchanged strict and no-growth guards passed before and after with
zero references and zero additions. The 122 registration and lifecycle
cases, all 21 parallel descriptor tests, and the focused ELF, filesystem,
block, FAT, VirtIO, IPC, VFS service, TTY, and compatibility tests passed.
The ordinary, isolated I/O, and service-loss releases built successfully.
The no-default-features check passed.

The runner maintains the protected boot assertion. The 2- and 4-vCPU
executions remain **NOT_RUN** because the complete 1-vCPU gate failed.
Earlier attempts and their closed images remain recorded under
`target/vfs-c2k7d` and in the [results ledger](vfs-integrated-acceptance-closure-results.json).
