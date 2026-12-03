# HELIOS-QT-28: Authenticated physical backing acquisition

**PASS on 1, 2 and 4 vCPUs.** Requests 53 and 54 retained identical five-frame
lists within each guest. Request 99 retained five different replacement frames
in different provider slots while both old acquisitions remained live. PMM
references followed 5, 10, 15, 10, 5, 0. All three releases were acknowledged,
tmpfs returned to (622 inodes, 3 data pages, 3 index pages), and no backing
obligations, holds, descriptions or references remained. Both leases settled
before ordinary S5; each QEMU exited 0. An earlier firmware timeout produced
no kernel evidence and is excluded.

The kernel retains the original private physical frames of a sealed VFS range. The existing acquisition ID names a bounded kernel publication; the caller receives no physical addresses. Ring 3 still selects the inode, checks descriptor rights and the byte range, and owns the independent inode hold. This stage does not install any consumer mapping.

On acquisition, VFS reads the original page addresses through its retained handle. The successful copied reply now includes one little-endian virtual address per page (at most 64). The kernel checks the response against the dispatched request, the active registration and its endpoint owner, caller, request ID, and expected range length. The scheduler lock covers the live service image lookup, region and PTE checks, and PMM retention. The kernel accepts distinct resident user pages in readable, non-executable private anonymous mappings of that service. QT-23 checks the physical owner and allocation class on every retain. Sealing and slot stability remain VFS responsibilities; the kernel does not infer file authority from an address.

The publication owns its PMM batch until release. A partial retain rolls back under the PMM lock. A failed acquisition with a successful remote hold, or a late success for a departed caller, queues release on the original publication. Explicit release, cancellation and retirement consume the batch once before making the VFS release pullable. The release record survives until its matching acknowledgement. Neither translation nor rollback sends blocking IPC.

The host registration suite exercises the production service exchange, kernel reply path and actual PMM with modeled host page translations. It covers five pages, duplicate completion, wrong VM generation, a retiring service, registration withdrawal, missing, misaligned and aliased pages, a short vector, and a wrong-owner fifth frame after four valid frames. It checks zero PMM references before the release is pulled and an outstanding record until acknowledgement. A lock-contention probe at entry to PMM retention tests retirement ordering; it is a host test, not a guest race injection.

The native driver uses the ordinary release kernel with the opt-in QT-27 workload, the sealed 18,664-byte artifact, the phase-a boot disk, and snapshot state and auxiliary disks. It acquires the old generation twice, closes its source descriptors, acquires the replacement while the old frames are retained, retires the published generation, then releases all three acquisitions. The serial checker compares exact kernel physical addresses, provider slots, request identities, counts, final tmpfs inventory, both storage settlements and S5. QEMU process status is recorded separately.

Build with `SUNLIGHT_QT27=1 cargo build --offline --release -p sunlight-kernel`, leaving `SUNLIGHT_QT27_CASE` unset. Check a serial log with `python3 tools/helios-dynamic-elf/check_backing_guest.py LOG physical`. See the [results ledger](helios-qt-physical-backing-acquisition-results.json) for per-run identities, hashes and verdicts.
