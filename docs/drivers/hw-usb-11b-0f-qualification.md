# HW-USB-11B-0F — authenticated no-mutation withdrawal

Baseline: 0D, 0E and the stopped 11B-1 preflight. Preserve
target/hw-usb-11b-0e/{usb0e-original.rs,usb0e-before.log,usb0e-red.log},
the 0E worktree changes and all prior reports. Only the missing request
was unsafe originally; the delivered quarantine survived its lost reply.
Earlier build, contention, provisioning, boot_root_seed, TTY and cycle-14
failures remain recorded. Evidence below is under target/hw-usb-11b-0f/.

## Contract

The provider serializes BIND before issuing the two child scopes. The
provider grant ID identifies the attachment and the kernel lease token
identifies its generation. Neither a PID nor a device port is a key.
The server retains the exact IPC Client (PID, incarnation, address space),
parent Grant including manager peer, endpoint and generation, and full
StorageDevice including controller and connection generations. Provider
identity is implicit in the authenticated endpoint and its single boot
owner. VFS rechecks the endpoint before completion. CHECK now requires
the actual issued child ID for each right.

The registered VFS owns a writable reservation on disposable media.
Its filesystem adapter and parent remain read-only. No child scope can
submit filesystem I/O. Revoke requires settled requests and successful
manager revocation. Retirement alone retains exclusion. Only a parent
with exactly INFORMATION|READ and both committed checks can leave a
candidate. VFS synchronizes the read-only work, finishes withdrawal and
releases the exact lease before requesting completion. No filesystem
FLUSH applies. Any accepted mutation while reserved permanently rules
out this shortcut, even after result expiry. Dirty withdrawal must in
future synchronize and successfully flush before revocation; it has no
clear path here. Failed or indeterminate barriers cannot prove cleanliness.

The server compares the live identities again, rejects quarantine,
mutation closure and outstanding work, and atomically exchanges the
retired reservation for one receipt before replying. Status (26) can
only read that outcome. A lost request leaves the fence; VFS queries
on transport failure. A lost reply after commit can return the receipt.
Unknown outcomes stay unconfirmed; no retry releases the kernel lease.
The next bind invalidates the receipt. Reap, disconnect, owner loss and
manager replacement cannot mint a completion. No DMA release follows
from logical settlement. There is no reboot persistence.

0F edits: ipc/src/usb_storage.rs, services/sunlight-usb-mouse/src/lease.rs
and storage_ipc.rs, services/vfs_server/src/usb_volume.rs and this report.
The existing native.rs withdrawal call site and quarantine_tests.rs probe
are inherited from the uncommitted baseline.

## Execution

```sh
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-usb-mouse -p sunlight-fat -p sunlight-fs -p sunlight-sm --lib -- --test-threads=1 --nocapture
rustc --edition=2021 --test kernel/src/usb_direct_grant.rs -o target/hw-usb-11b-0f/controller
target/hw-usb-11b-0f/controller
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_USB_VFS_READ=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 SUNLIGHT_USB_VFS_PREFLIGHT=1 SUNLIGHT_USB_WRITE_TEST=1 SUNLIGHT_USB_VFS_CONTENDER=1 cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel target/hw-usb-11b-0f/test.iso
python3 tools/test_hw_usb_11a_1.py target/hw-usb-11b-0f/test.iso target/hw-usb-11b-0f/native.img target/hw-usb-11b-0f/native --preflight --writable --contender --cycles 2 --cpus 1
PYTHONPATH=tools python3 target/hw-usb-11b-0f/restart.py target/hw-usb-11b-0f/test.iso target/hw-usb-11b-0f/restart2.img target/hw-usb-11b-0f/restart2 --preflight --writable --cpus 1
```

Use a separate copy of 0D/A.img per boot and a fresh generated fw_cfg
record. Stock SeaBIOS, Q35, one CPU. ISO SHA-256
545524e75b2fe3a8bcec429027724abe28bea4bb67171556aa755b51bb0813b9.
Both native and restart2 complete image hashes before and after:
f48d7e01abe6ce9f3a71127cf9ff3aa45839ecae71c5189832352eb0870f2642.

native/serial.log and cycles.jsonl: VFS Peer(3,50,25), provider
Peer(9,56,36), contender Peer(43,92,102), controller 1 connection 3.
Independent grants 5/6 rejected (acquisition BUSY, WRITE/FLUSH DENIED)
on cycle one only; cycle two reuses the signal files, not independent
contention evidence. Parent generations 5 and 8, child generations
6/7 and 9/10. Mounts 9223372041149743107 and 9223372041149743115.

```text
released lease=1
clean grant=7 lease=1 committed=true
clean grant=7 lease=1 committed=false (status, then duplicate)
reserved lease=2 grant=70
stale withdrawal grant=7 lease=1
released lease=2
clean grant=70 lease=2 committed=true
clean grant=70 lease=2 committed=false (status, then duplicate)
[ACPI] Writing S5 0x2000 to PM1a_CNT 0x604
```

QEMU exit 0. commands.trace: 00 x127, 12/1a/25 once each, 28 x126;
no 2a or 35. No native dirty mount or failure injection.

restart.py is an evidence-local variant of test_hw_usb_11a_1.py.
First restart/ harness FAIL waited for committed preflight after plain
mount; corrected to committed parent. restart2/ mounted source 1 at
/mnt with lease 1, stopped sunlight-sm, ran sunlightctl usb future denied,
started sunlight-sm, observed new registration, repeated denied, attempted
storagectl unmount 9223372041149743107 (error -16), repeated denied.
All three probes rejected both scope requests. No release observed.
Harness terminated this unresolved guest; no S5 claim. Old grant CHECK,
ACQUIRE and REVOKE require original issuer and manager approval. No live
stale raw payload submitted. A fresh manager cannot discharge old debt.
VFS is a bootstrap service without a paired replacement in this harness.
Kernel usb_direct_grant retains the original process and address space;
no replacement gets the controller or inherits DMA. Losing provider RAM
therefore blocks further direct service for that boot, not safe recovery.

## Gates

| Gate | Status | Boundary |
|---|---|---|
| AUTHENTICATED-CLEAN-WITHDRAWAL | PASS | No-mutation reservation only |
| CLEAN-WITHDRAWAL-IDEMPOTENCE | PASS | Native duplicate and status |
| LOST-WITHDRAWAL-REQUEST-SAFETY | PASS | Hosted omitted completion, status cannot commit |
| LOST-WITHDRAWAL-ACK-SAFETY | PASS | Hosted ignored outcome, native authenticated query; actual packet loss NOT_RUN |
| STALE-WITHDRAWAL-REJECTION | PASS | Native replay; hosted wrong keys and changed identity components |
| UNCERTAIN-WITHDRAWAL-FENCING | PASS | Hosted unsettled, accepted mutation, quarantine and barrier failure; no dirty clear |
| STORAGE-MANAGER-RESTART | PARTIAL | Live denial passed; stale mutation dispatch and recovery NOT_RUN |
| USB-PROVIDER-RESTART | BLOCKED | Two direct grant tests PASS; live replacement prohibited |
| VFS-OWNER-RESTART | PARTIAL | Hosted missing owner, changed incarnation and fresh grant denial; live replacement NOT_RUN |
| NATIVE-CLEAN-WITHDRAWAL | PASS | Two cycles |
| FRESH-OWNERSHIP-AFTER-CLEAN-WITHDRAWAL | PASS | Same medium, distinct grants and leases |
| ORIGINAL-IPC-LOSS-REGRESSION | PASS | host.log: both cases deny 14/15/20/9/10 including fresh identities |
| FAT-CONTAINMENT-REGRESSION | PASS | 25 FAT, 142 FS, 62 USB, 5 SM passed; uncertain W10 after W1 W7 F W8 W9 W12 W12, no replay |
| EXACTLY-ONCE-SETTLEMENT | PASS | One logical commit and release per lease; physical DMA NOT_RUN |
| FIXTURE-INTEGRITY | PASS | Whole images identical |
| VFS-OWNERSHIP-GUARDS | PASS | Zero existing and zero new references |
| HW-USB-11B-1-ADMISSION | PASS | One isolated disposable experiment only |

Admission requires fresh opt-in QEMU media, a filesystem-scoped grant
instead of diagnostic LBAs, exclusive fencing before writable publication,
and no handoff or reuse. Stop and retire the fixture on authority loss,
uncertain I/O or lost confirmation. The existing controller prohibition
contains provider loss for that experiment. Keep dirty reservations fenced
unless a separate verified dirty protocol is implemented. Actual native
first mutation, synchronization, FLUSH ordering and dirty unmount are
experiment evidence still to obtain. Production and physical writable
readiness remain BLOCKED.
