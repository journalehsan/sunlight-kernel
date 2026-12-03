# HELIOS-QT-29: Immutable backing VM mapping lifetime

**PASS on 1, 2 and 4 vCPUs.** All three final-image runs reached zero backing
obligations, immutable mappings, retained references and child-owned frames.
Both storage leases settled before ordinary S5; each QEMU exited 0.

The VM maps the original retained frames of a sealed VFS range into user
address spaces. The existing shared-region installer supplies present, user,
read-only, non-executable leaves. The kernel checks each installed leaf against
the retained frame and flags. The acquisition keeps its authenticated caller,
service registration, request ID, file offset and length. Its installed view
records the original VA and the generation-checked ledger handle. A short
last page is admitted only if the bytes beyond the authorized length are zero.
No backing pages are copied.

**Implementation.** An acquisition can transfer once. The file publication
changes to Mapped only after the PTEs, ledger and VA cursor commit. Closing
the description, cancelling the original acquisition, retiring the caller or
withdrawing its registration cannot release a live view. The original
publication retains the complete physical batch, including unmapped pages,
until its last range disappears. This trades finer-grained reclamation for one
bounded owner per acquisition. No per-split reference or new SHM object is
allocated. The region ledger reserves split capacity before PTE changes.

The ordinary munmap journal withdraws leaves and waits for TLB acknowledgement.
An immutable leaf does not own a private frame to free. Only after ledger
commit can the last range become invisible to the file channel. Exit and exec
use the existing inactive-address-space reclamation path: shared leaves are
cleared before destroying the generation's ledger. Matching both its slot and
generation prevents a reused slot from extending or ending the wrong view.
Pull readiness and timeout processing recognize a settled view, drop the PMM
batch and queue the original authenticated release. The publication remains
until the matching acknowledgement. No teardown path waits for VFS IPC under
a scheduler, VM or PMM lock.

Existing shared-area policy rejects fixed replacement over a live view and
protection changes. An explicitly unmapped hole can be reused under ordinary
VM rules. This milestone adds no Linux MAP_SHARED syscall route.

**Host integration.** The kernel host suite includes a middle split, denied
replacement and escalation, and unmap across both survivors and the hole. The
registration suite exercises failed transfer, stale caller generation,
withdrawal while mapped, rejection of explicit release, frame release and
old-epoch acknowledgement. Its VM lifetime signal is modeled; hardware PTE
and shootdown evidence comes from guests. Both unchanged ownership guards,
the serial kernel VM/SHM/PMM/lifecycle tests, IPC tests and ordinary release
type check are recorded in the results ledger.

**Native qualification.** The release fixture maps the 18,664-byte artifact
in init and a storagectl process. Another storagectl maps the replacement
while both old views are live. Readers close source descriptions and compare
all bytes against the corresponding verified publication input after retirement.
Init checks a rejected writable mprotect and a rejected read into the mapped
address, removes the second page, checks bytes on every surviving page, then
unmaps across the hole. The children leave live mappings to exec and exit.
The write test exercises a syscall output buffer; no deliberate ring-3 store
fault is claimed. The fixture also fails the third install after two real PTE
writes and checks absence of all five leaves, unchanged VA cursor, region
count, free frames and retained references before retrying the same acquisition.

The final census checks backing publications, immutable regions, retained PMM
references and private frames owned by each child PID. Init and VFS continue
to own unrelated live VM resources. The checker correlates request IDs, VM
generations, installed and retained physical frames, provider slots, PMM
release and accepted VFS acknowledgement. It also checks tmpfs returns to
(622 inodes, 3 data pages, 3 index pages), both leases settle, and QEMU exits
0 after ordinary S5. The historical QT-28 logs and disk remain untouched.

Build with `SUNLIGHT_QT27=1 SUNLIGHT_QT27_CASE=vm cargo build --offline --release -p sunlight-kernel`.
Replace the kernel ELF in a copy of the qualified boot disk. The
[results ledger](helios-qt-vm-backing-lifetime-results.json) identifies the
serial logs, disk hash, process exit records and per-run mappings. Run
`python3 tools/helios-dynamic-elf/check_vm_backing_guest.py DIRECTORY 1 2 4`
against the recorded runs.
