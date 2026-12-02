# HELIOS-QT-12: read-only shared regular files

**PARTIAL. The shared-file implementation is BLOCKED.** The admitted FAT
attachment has object identity, but no authenticated operation binds a shared
VM backing to the object's contents. Read-only describes what the process may
do through its mapping. Another description may still change the file.
The release mapper continues to reject both read-only and writable shared
regular-file requests before it reserves any address. No kernel or VFS runtime
change was made.

| Existing mechanism | What can be reused | Where its guarantee ends |
|---|---|---|
| Native SHM: `kernel/src/memory/shared.rs`, `shared_lifetime.rs` | Quota admission, capability-checked sharing, distinct owner/view lifetimes, final reclamation and exit cleanup | Allocation creates a memory object. A SHM token conveys no authority over a VFS file or later changes to it. |
| Helios memfd: `kernel/src/process/fd_table.rs`, `mmap.rs` | A bounded frame vector, view references independent of open FDs, page offsets and final frame drain | The memfd frames are the object's backing already. Filling a new memfd from a regular file creates a second object. |
| VM: `AddressSpace::map_shared_region_protected`, `MappingRegion` | Maps the same physical frames into several views with read-only PTEs, preflights ledger capacity, tracks backing and disallows generic shared-region protection changes | No regular-file backing variant, mapping lease, truncation invalidation or file-EOF fault classification. Existing memfd unmap/accounting cannot discharge a VFS reference. |
| Authenticated file transport: `kernel/src/process/mmap/service.rs`, `services/vfs_server/src/{runtime,open}.rs` | Authorizes READ, binds a description to caller and registration epoch, checks aligned offset and overflow, retains the description across positional reads, cancels pending work on image retirement | The private transaction stages bytes, checks epoch/placement and installs anonymous owner frames. Its retain ends with the transaction. Registration epoch is not a content version. |
| Attached FAT: `services/vfs_server/src/directory/attachment/native.rs`, `sunlight-fs/src/vfs.rs` | `new_attachment` interns identities, tracks handle generations and updates identity on supported renames. Pinned unlink returns Busy. | Pinning an open entry does not serialize subsequent writes with mapped memory. Busy is not Linux's successful unlink followed by last-reference deletion. |

**Required contract for this mount.** VFS must authorize the exact open
description and pin its object independently of that FD. Key the backing by
registration epoch, mount incarnation and backend object lifetime; key pages
by checked file offset. Independent opens and overlapping ranges must share
the same physical page. A replacement at the same path must get a distinct
identity. Neither a path hash, FD, description token nor first FAT cluster is
an adequate key. For the demonstrated call the five pages start at offsets
0 through 16384; 2280 file bytes occupy the last page.

A bounded read-through implementation needs a VFS-owned admission and
mutation barrier **only for live mapped objects**. It must order initial
population against every ordinary writer, including append and truncate on
independent opens. A completed write must be visible through every affected
view. Shrink must clear the partial tail, invalidate whole pages across address
spaces and complete TLB retirement before reclamation; subsequent access past
the final page must fault with the file-EOF result (SIGBUS on Linux). Growth
must not expose stale tail bytes. Merely checking a generation at mmap return
cannot update subsequent loads. A general writable page cache or msync is
unnecessary for this read-only milestone.

VFS must also own rename, replacement and unlink decisions. To match Linux
unlink, retain a detached object until the last description and view release.
The kernel should enforce a read-only, non-executable mapping ceiling, verify
view ownership on unmap/exit, and account separately for physical frames,
ledger entries and backing references. Bound objects, resident pages, views
and pending admissions; reserve before publishing. On failure release all
provisional resources without advancing the VA cursor. Service withdrawal
must stop new admissions and settle or invalidate existing views before
reusing the epoch or frames. These are acceptance conditions, not behavior
that this release implements.

**Immutable alternative.** The boot seed supplies immutable input, but the
writable root can import it into tmpfs. Executable acquisition snapshots and
the candidate private-publication seal are description-specific. None
certifies an ordinary open on the application's FAT volume as immutable for
the lifetime of its mappings. Backend metadata capabilities do not issue such
a lease. Applying an immutable contract to this file would require a
service-issued object-wide guarantee covering old and future writers,
truncate and namespace replacement. Rejecting writes simply because a Qt
process chose a read-only mapping would change ordinary file semantics.

**Qualification.** Build `tools/helios-dynamic-elf/shared-file-map.c` with
the retained QT-02 Alpine root's gcc (`-O2 -Wall -Wextra -Werror -fPIE -pie`).
Run `./mapcheck --create` in a scratch directory. It uses a separate writable
description and issues the exact six-argument request on fd 4; checks all
18,664 bytes and an overlapping independent open at offset 4096; closes the
read descriptors; renames and unlinks; writes through the retained writer;
checks both views; rejects write escalation; verifies SIGSEGV on store and
SIGBUS on two views after shrink; then unmaps both. **PASS** on matching Alpine
userspace on the Linux host. The guest input mode takes a prepared regular
file containing byte `(i*31 + i/4096) & 255` at index `i` (integer division).
No intentional fault is needed in the guest to demonstrate the rejection.
Successful guest view operations, allocation-failure rollback and final
shared-file accounting are **NOT_RUN** because no backing can be admitted.

**Independent controls.** Both unchanged ownership guards returned zero.
The full kernel host suite passed all 228 tests serially and in one parallel
run. The original 0-versus-4 failure remains in
`target/helios-qt-11/host-final.log`. Running only the eight accounting tests
with eight workers reproduced the same assertion on repetition 74 (20 versus
4). In `kernel/src/memory/accounting_host.rs` each test resets the same static
atomics; the cache test also puts 20 in UserPrivate. Atomic increments do not
isolate a test's reset/modify/read sequence. This demonstrates a host fixture
isolation defect, not guest frame loss. Neither assertion nor accounting was
changed. Both VFS host variants still fail their boot-root test. The separate
KVM memfd pool gate returned to zero objects/pages and the Wayland fixture
presented two verified frames. Neither frame belongs to Qalculate.

**Actual Qalculate: FAIL.** With the QT-11 ordinary release kernel on a
FAT boot volume, an authenticated shell on two KVM CPUs launched the
unchanged staged candidate with Wayland requested. PID 41 passed the Gallium
and LLVM private mappings, inspected `libqwayland.so`, hit InvalidFlags,
and exited 134. The independent musl fixture hit errno 22 at its first mmap.
The six arguments and description token for the application itself are from
QT-11's diagnostic trace; QT-12's ordinary kernel logged the rejection,
not the six registers. No platform connection, registry, surface, toplevel,
buffer submission or first application frame was reached. The guest reaped
76,348 application frames and 161 page tables, zero swap blocks and zero
queued IPC entries. Static ELF, musl, external DSO and missing DSO controls
exited 0, 42, 42 and 127. Both storage parents had zero mapping users before
S5; VFS had zero descriptions and references. The 20,480 retained DMA bytes
on each parent are not reclaimed application frames.

Raw evidence is under `target/helios-qt-12/`. See the
[results ledger](helios-qt-shared-file-mapping-results.json) for application
results and the independent historical failures.
