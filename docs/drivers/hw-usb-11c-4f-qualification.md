# HW-USB-11C-4F — Bounded enforcement qualification

2026-12-16 · 4645bf4c8 plus the existing working tree

**Milestone 3 remains BLOCKED.** The bounded refusal tests passed.
The full VFS suite still has one historical failure. Live route coverage,
ordering and independent media qualification are incomplete. The
[owner decisions](hw-usb-11c-4f-enforcement-architecture.md#owner-decisions)
authorize negative enforcement only. [Observation](hw-usb-11c-4e-5h-architecture-closure.md)
stays closed. Decisions 10–12 are deferred. M4 has not started.

## Implementation and scope

The existing mode-only root open bypasses the create/truncate callback
by design. An existing writable description could therefore reach the FAT
mutation primitive with only mode and device checks. Source inspection
identified this gap. No successful USB write was attempted to reproduce it.

[Native attachment staging](../../services/vfs_server/src/directory/attachment/native.rs)
uses the existing lease connection and bound USB Volume, after checking
controller, extent and geometry. Before publication it sets a one-way
mutation denial on that [FAT backend](../../sunlight-fs/src/vfs.rs).
The restriction applies even under the gated writable transport ceiling.
The binding suffices to restrict the backend. It cannot certify disposable
provenance or authorize a trial. Path spelling, user identity, observation
and descriptor ownership cannot remove the restriction.

The adapter checks the restriction before creating entries, allocating,
removing, renaming, writing or truncating. Descriptor operations preserve
the earlier device read-only and handle checks. The namespace lock already
covers resolution and mutation. The check adds a local boolean test on FAT
mutation paths, with no new lookup, allocation, remote wait or polling.
There is no new check on ordinary reads or tmpfs writes. No performance
benchmark was run.

The device retains its real mode. Existing sync, quarantine, busy withdrawal,
last close, original provider outcome and lease settlement paths remain in
place. Refusals create no accepted operation to settle. They supply no
fenced or drained acknowledgement. No new service, coordination protocol,
kernel policy, RPC, mask, credential mapping, client exemption or grant
was added. All three delegation masks remain zero.

## Evidence by route

The pre-change hosted run reproduced 146 FS passes and 106 VFS passes
with the historical failure below. Before changing runtime code, the
extended [baseline](../../sunlight-fs/src/vfs/storage_tests.rs) measured
the parent in addition to the file. The read-only and writable-capable
in-memory FAT fixtures both reported 0:0 and 0755 for each. Root reached
EROFS on immutable creation and truncation. UID/GID 1001 reached EACCES
first. Existing root WRONLY and RDWR opened, RDWR read the original
bytes, and read-only writes at zero and EOF returned EROFS. Local save,
shorter overwrite and reopen worked for both users before and after the
existing status lookup. The baseline skipped writes on writable-capable FAT.

| Route | Evidence and limits |
|---|---|
| Native and Helios opens | Both route through the common flag parser and coordinated copied VFS dispatch. Hosted parser and service tests cover mode-only, create, exclusive and truncate. The copied channel returned 30 for root and 13 for 1001 on immutable mutations. These are service errors. Native wrappers may collapse errors. |
| Descriptor effects | [Description tests](../../services/vfs_server/src/directory/attachment/device/tests.rs) exercise WRONLY, RDWR, duplicate, transfer to a different incarnation, opener retirement, append, zero-length I/O, writes at zero and EOF, resize, busy withdrawal, last close and vacant lease. Denied writes preserved bytes, size and cursor. Ordinary FAT append and remount still pass. |
| Copied requests | [Wire tests](../../services/vfs_server/src/runtime/tests/file_channel.rs) decode the retained request and exercise the service with a hosted device. WRITE, append and TRUNCATE returned 13 on the restricted writable-capable fixture. Read still returned all nine original bytes. Absolute mkdir, unlink and rename retained 30/13 where dispatched. |
| Directory tokens | Kernel default vfs_c2k2b2_candidate builds VFS with c2e, c2i1 (including c1e2) and persistent KV. Either c1e2 or c2e enables namespace dispatch. Without c2e, directory open returns 95. With c2e alone the Downloads check also returns 95 here. Together with c2i1 the directory opens, then the Downloads restriction yields 38 for relative mkdir and 18 for anchored rename. |
| Other effects | The direct FAT tests cover missing creation, case collision, mkdir, unlink, directory removal attempt, rename and replacement, unchanged unsupported metadata behavior and allocation-free advisory reserve. Both profiles had zero device writes or flushes during refusals and byte-identical images. After separate withdrawal and republication, the stale handle returned BadHandle and the new handle remained restricted. |
| Alternate routes | In [syscall dispatch](../../kernel/src/arch/x86_64/syscall.rs), service writev uses WRITE, positional Linux writes end in ESPIPE or EBADF for nonempty valid requests, and shared service mmap rejects write protection at creation. [Legacy write](../../services/vfs_server/src/main.rs) restricts the handle path to /etc/localtime. Legacy namespace calls reaching this FAT adapter encounter the same denial. These are source traces. Live alternate-path, protection upgrade, raw-provider and deferred I/O coverage remains incomplete. |

## Results and retained failures

Offline hosted tests used x86_64-unknown-linux-gnu. Local logs and failed
attempts are under `target/4f/`. Reproduce the main run with
`cargo test --offline --target x86_64-unknown-linux-gnu --lib --no-fail-fast -p sunlight-fs -p sunlight-vfs-server`.
Use the VFS filter `removable_policy` with each feature set below.

| Check | Result |
|---|---|
| FS / VFS libraries | 147 passed / 108 passed and one historical **FAIL** |
| Two focused VFS tests per configuration | Both passed with vfs-c1e2-test, vfs-c2e-candidate, vfs-c2i1-candidate plus vfs-persistent-kv, and the latter pair plus vfs-c2e-candidate |
| Registration host harness | 155 passed |
| IPC, FAT, compat-linux, Edit | 188, 26, 33, 4 passed |
| sessiond, UAC, SM, USB owner | 27, 18, 6, 83 passed |
| Files native-svg and targeted libc | Files 35 passed and one ignored. file_ops 9 and volume_access 1 passed |
| Both VFS ownership guards | python3 tools/audit_vfs_cutover.py --check and --no-growth passed with zero references and zero growth |
| Offline kernel build | Ordinary and both gated configurations passed. Build evidence only |

The gated builds set SUNLIGHT_USB_VFS_READ, SUNLIGHT_USB_VFS_PREFLIGHT
and SUNLIGHT_USB_VFS_WRITABLE_FAT to 1. The full gated build additionally
set SUNLIGHT_USB_WRITE_TEST, SUNLIGHT_USB_RUNTIME and SUNLIGHT_USB_PROVISION
to 1 for the existing usb_write_test build gate. No guest was launched.

The VFS failure remains
`boot_root_seed_precedes_registration_and_writable_service_publication`
at file_channel.rs:111 (None unwrap), before and after the change. Initial
new test attempts included a cached versus direct disk type mismatch,
a READ frame length in the wrong field, an incorrect assumption that c2i1
implies c2e, and an expected 95 where the dispatcher maps unsupported mkdir
to 38. Corrected the fixtures and assertions after checking the relevant
interfaces. No production error translation changed. Retain all earlier
[4E-2](hw-usb-11c-4e-2-qualification.md), [4E-3](hw-usb-11c-4e-3-qualification.md)
and [4D](hw-usb-11c-4d-qualification.md) evidence at original scope,
including the incomplete libc run, prior binary and Persian failures,
and retired unsettled seaw attempt despite its clean hash.

## Remaining qualification limits

* No native libc, Rust and Helios guest matrix or independent fresh-media
  hash, namespace and offline fsck audit was performed. A hosted image
  comparison cannot qualify QEMU media.
* No decision can exist in M3. The bounded denial needs no interactive
  coordination. Live submitter, Account, foreground, session, provisioning
  and attachment guards, parent continuity through reuse and loss-detecting
  acceptance ordering remain unproved. No positive path was introduced.
* Existing descriptor and USB settlement tests exercise their respective
  owners separately. The live acceptance-first race, dropped events,
  owner death and end-to-end reconciliation of original terminal outcome
  with release remain open. Unknown results must stay fenced.
* Independent coverage review remains outstanding. No issuance, prompt,
  successful USB mutation, formatting, writable admission or M4 work
  was performed.
