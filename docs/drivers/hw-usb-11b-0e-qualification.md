# HW-USB-11B-0E — provider reservation across retirement

HW-USB-11B-1 remains BLOCKED. The original 11B-1 report and failed
preflight stand. No native writable FAT mount, filesystem mutation on
USB, repair, recovery authority or persistent quarantine was introduced.

## Reproduction

Evidence directory: `target/hw-usb-11b-0e/`. The unchanged probe is
saved as usb0e-original.rs; usb0e-before.log records the original run.
The original assertions remain as the unfenced control. Both hosted
timeouts followed the same controlled in-memory FAT trace: W1 W7 F W8
W9 W12 W12 W10 (60 bytes applied, uncertain). One synchronous notification,
no subsequent backend events, stale handle, successful close and rejected
withdrawal. IPC loss and removal of the slot are simulated.

| Timeout in original loop order | Before, all five operations | After, all five operations |
| --- | --- | --- |
| 1: handler ran, reply lost | Err(1) | Err(1) |
| 2: request never arrived | Ok(()) | Err(1) |

Operations: REQUEST_WRITE (14), REQUEST_FLUSH (15), ACQUIRE_EXCLUSIVE
(20), WRITE (9), FLUSH (10). The requested two baseline failures do
not exist: only scenario 2 violated safety. The added invariant first
failed at 14 in usb0e-red.log; usb0e-green.log records the first correction.
final.log repeats the five decisions with no slot, the retired key,
a fresh grant with reused lease, and a different grant and lease. Zero
successful admissions reached the hosted dispatch counter. This does not
inject faults into native IPC or measure physical transport.

## Ownership and withdrawal

The provider serializes BIND after authenticated manager binding and
exclusive reservation. Before issuing either diagnostic mutation scope
on writable media it retains (provider grant ID, lease) outside the slot.
IDs increase with checked arithmetic; the live slot authenticates Client,
incarnation and device. No port or serial match exempts another device.
Only the live matching exclusive owner passes the filesystem exclusion;
normal scope, issuer, range, quarantine and transport checks still apply.
The native VFS parent has READ only. Its two diagnostic scopes are
checked after commitment; they do not authorize FAT writes.

Revoke requires settled work and manager success. Retirement drops the slot
but retains exclusion. Reaping the owner or disconnecting removes the live
key without clearing the reservation. Ordinary release cannot complete it.
Quarantine independently denies even the matching owner. The existing
controller and DMA lifecycle is unchanged.

The only clean path is the read-only preflight: both committed scope
checks, exact read-only parent, settled revoke, VFS synchronization,
withdrawal finish and successful lease release, then COMPLETE_READONLY_PREFLIGHT.
The provider checks the retired client, grant, lease, original live issuer,
unchanged device including controller and connection generations, no active
request and no quarantine or mutation closure. Only successful IPC reply
delivery clears that retired key. Duplicate completion is harmless; a new
binding discards the old receipt. A missing completion or failed reply
retains exclusion. No filesystem FLUSH applies to this read-only adapter.
There is deliberately no clean path for a mutation-capable parent without
verified synchronization, successful applicable FLUSH and settled outcomes.

Issuer replacement cannot supply the old peer. A new provider cannot claim
the boot's single direct grant: kernel/src/usb_direct_grant.rs retains the
PID, incarnation and address space across exit; sys_block_peer checks it.
Server registration occurs once in main. No same-process reset or recovery
interface exists. No reboot persistence or physical qualification claimed.

## Results

| Gate | Status | Evidence boundary |
| --- | --- | --- |
| ORIGINAL-IPC-LOSS-REPRODUCTION | PASS | Both original outcomes; scenario 2 safety FAIL before correction |
| PROVIDER-SIDE-ADMISSION-FENCE | PASS | Production admission, hosted |
| FENCE-SURVIVES-ATTACHMENT-RETIREMENT | PASS | Retired key and absent live slot |
| IPC-LOSS-SCENARIO-1-WRITE-DENIAL | PASS | Hosted |
| IPC-LOSS-SCENARIO-1-FLUSH-DENIAL | PASS | Hosted |
| IPC-LOSS-SCENARIO-1-LEASE-DENIAL | PASS | Hosted |
| IPC-LOSS-SCENARIO-2-WRITE-DENIAL | PASS | Hosted |
| IPC-LOSS-SCENARIO-2-FLUSH-DENIAL | PASS | Hosted |
| IPC-LOSS-SCENARIO-2-LEASE-DENIAL | PASS | Hosted |
| FRESH-GRANT-BYPASS-REJECTION | PASS | Hosted substituted IDs and new reservation denied |
| AUTHENTICATED-CLEAN-WITHDRAWAL | PARTIAL | Read-only preflight only; writable FLUSH NOT_RUN |
| STALE-WITHDRAWAL-REJECTION | PASS | Hosted duplicate, wrong lease, stale key after new retirement |
| AUTHORITY-RESTART-SAFETY | PARTIAL | Direct grant tests and restarted issuer table; live paired restart NOT_RUN |
| RESOURCE-SETTLEMENT | PARTIAL | Hosted close and read-only guest release; physical DMA NOT_RUN |
| FAT-CONTAINMENT-REGRESSION | PASS | Hosted controlled faults and notification ordering |
| VFS-OWNERSHIP-GUARDS | PASS | --check and --no-growth: zero and zero new |
| HW-USB-11B-1-ADMISSION | BLOCKED | No writable FAT qualification |

Hosted command: `cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-usb-mouse -p sunlight-fat -p sunlight-fs -p sunlight-sm --lib -- --test-threads=1 --nocapture`.
25 FAT, 142 filesystem, 61 USB and 5 manager passed. Two standalone
rustc --test direct grant tests passed. Both tools/audit_vfs_cutover.py
checks passed. Native quarantine IPC injection NOT_RUN.

Archived 0D readonly.iso with tools/test_hw_usb_11a_1.py, A.img and
replacement B.img, one CPU: first mount and replace attempts omitted
--preflight and failed EIO; logs retained. Provisioned mount2 and replace2
passed including disconnected withdrawal and S5/0. Archived 0B read.elf
passed tools/test_vfs_protected_boot_poweroff.py with both closed-image
checks and guest poweroff. These replays do not exercise changed binaries.
The first rebuild failed on an unavailable VFS log function (build.log).
Earlier 0A/0D and 11B-1 failures remain in their original reports.

Rebuilt using the 0D §5 environment and command with one CPU, --preflight
--writable --contender (host backing writable, guest mount read-only).
First contender/ run FAIL: the fence returned DENIED instead of the live
lease's BUSY; the client's short circuit skipped the mutation checks.
Preserved that attempt. Restored live contention precedence; retired
reservations still deny acquisition. Rebuilt (build4.log), repeated all
233 hosted tests (final2.log), and used a fresh disposable copy.
final.iso SHA-256 8335c5615111fa453fa0bf4bd0d9e619f577560ac15d66714920d8c5f6c91140.
contender2/ PASS: independent authenticated acquisition BUSY, WRITE and
FLUSH DENIED, [USB-CONTENDER] result=PASS, [USB-ATTACH] readonly
withdrawal lease=1 delivered=true, successful guest shutdown. Both
disposable images retired from use, SHA-256 unchanged at
f48d7e01abe6ce9f3a71127cf9ff3aa45839ecae71c5189832352eb0870f2642.
Fresh ownership after clean confirmation is hosted evidence only.

Changed: ipc/src/usb_storage.rs; services/sunlight-usb-mouse/src/{lease.rs,
storage_ipc.rs,quarantine_tests.rs}; services/vfs_server/src/usb_volume.rs
and directory/attachment/native.rs under that source directory; this report.
