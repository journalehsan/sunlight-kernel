# HW-USB-11B-2B-3 — SMP writable USB FAT qualification

**Matrix coverage PASS for the bounded QEMU 11.1.4 experiments. Repeatability
PARTIAL.** Each required SMP scenario has a successful native sample.
Two unexpected application failures left one unused cluster each before
withdrawal. Fresh passing runs do not explain them. Treat broader admission
as BLOCKED pending diagnosis. Production and physical writes remain BLOCKED.

The 65 writable attempts comprise 44 required SMP cases, eight focused
single-core cases, six supplemental probes and seven retries. All 52
stock scenarios and all six probes have passing results. Seven attempts
failed. Each passing clean base, matrix, stress or supplemental file-writer
run also passed a fresh read-only remount with unchanged SHA-256. HID uses
its own base workload and closed-image audit. The remount is a separate
guest boot. Same-boot writable readmission was NOT_RUN.

Results below refer to the passing fixtures. S and O identify SeaBIOS and
OVMF. The one-core columns combine [2B-1](hw-usb-11b-2b-1-qualification.md)
and [2B-1A](hw-usb-11b-2b-1a-qualification.md) with the focused retests here.
The attempt ledger preserves failures independently. PASS for replacement
means isolation on the permitted read-only replacement, including hosted
stale-authority checks. A second writable owner was never authorized.

| Gate | S1 | S2 | S4 | O1 | O2 | O4 |
|---|---|---|---|---|---|---|
| NATIVE-PCI-CONFIG-CONTENTION | NOT_RUN | PASS | PASS | NOT_RUN | PASS | PASS |
| SMP-SETTLEMENT-CONCURRENCY | NOT_RUN | PASS | PASS | NOT_RUN | PASS | PASS |
| ORDINARY-FILESYSTEM-MUTATIONS | PASS | PASS | PASS | PASS | PASS | PASS |
| 64-OPERATION-MUTATION-STRESS | PASS | PASS | PASS | PASS | PASS | PASS |
| FAT-METADATA-INTEGRITY | PASS | PASS | PASS | PASS | PASS | PASS |
| HID-DURING-WRITE-AND-FLUSH | PASS | PASS | PASS | PASS | PASS | PASS |
| CLEAN-WITHDRAWAL | PASS | PASS | PASS | PASS | PASS | PASS |
| REBOOT-PERSISTENCE | PASS | PASS | PASS | PASS | PASS | PASS |
| IDLE-WRITABLE-REMOVAL | PASS | PASS | PASS | PASS | PASS | PASS |
| OPEN-DESCRIPTION-REMOVAL | PASS | PASS | PASS | PASS | PASS | PASS |
| OUTSTANDING-MUTATION-REMOVAL | PASS | PASS | PASS | PASS | PASS | PASS |
| REPLACEMENT-ISOLATION | PASS | PASS | PASS | PASS | PASS | PASS |
| NATIVE-DEVICE-ERROR-CONTAINMENT | PASS | PASS | PASS | PASS | PASS | PASS |
| NATIVE-INDETERMINATE-CONTAINMENT | PASS | PASS | PASS | PASS | PASS | PASS |
| EXACTLY-ONCE-LEASE-SETTLEMENT | PASS | PASS | PASS | PASS | PASS | PASS |
| PROVIDER-FENCE-RETENTION | PASS | PASS | PASS | PASS | PASS | PASS |
| DMA-LIFETIME-PRESERVATION | PASS | PASS | PASS | PASS | PASS | PASS |
| TERMINAL-SHUTDOWN | PASS | PASS | PASS | PASS | PASS | PASS |
| INDEPENDENT-IMAGE-AUDITS | PASS | PASS | PASS | PASS | PASS | PASS |
| RESOURCE-ACCOUNTING | PASS | PASS | PASS | PASS | PASS | PASS |
| VFS-OWNERSHIP-GUARDS | PASS | PASS | PASS | PASS | PASS | PASS |

| Decision | Result | Scope |
|---|---|---|
| FULL-SIX-CELL-WRITABLE-FAT-QUALIFICATION | PASS | Scenario coverage under this emulator contract, including the earlier one-core grid |
| Clean workload repeatability | PARTIAL | Unexplained errors in S2 stress and O2 base |
| Simultaneous native settlement callers | NOT_RUN | Single authenticated service, hosted competing callers only |
| HW-USB-11C-ADMISSION | BLOCKED | Conservative recommendation until the two unexpected mutation failures are explained |
| PRODUCTION-WRITE-READINESS | BLOCKED | No general recovery or persistent quarantine qualification |
| PHYSICAL-WRITE-READINESS | BLOCKED | Emulator-only hardware contract |

SMP-SETTLEMENT-CONCURRENCY covers operation with scheduling enabled and
the hosted latch races. The native PCI contention row covers the two
boot readers. Neither is evidence for a concurrent second controller owner.
Resource accounting covers observable filesystem and hardware resources
on the completed runs. The aborted attempts lack final accounting.

## Failed attempts and timing differences

* **FAIL sea2-stress** after one completed round. During round two,
  WRITE 692 to LBA 2076 and READ 693 of LBA 2050 completed with outcome
  zero, then storagectl reported matrix error Failed and errno -5.
  **FAIL ovmf2-clean** after WRITE 112 to 2068 and READ 113 of 2050,
  before publication WRITE 114. HELLO write failed with errno -5.
  The successful block completions do not establish which higher layer
  failed. Neither trace shows the historical SYNC10 timeout. Both harnesses
  stopped without guest S5. Read-only fsck reported one unused cluster on
  each interrupted image. Both originals were retired. Their -b runs used
  new fixtures and passed. No repair or causal attribution to load.
* **FAIL sea4-open-new, ovmf2-open-new, ovmf1-clean** before a writable
  mutation. The detached client's reconnect signal timed out. The hosts
  missed remove-armed or contender PASS. **FAIL sea2-hid** before NBD hold,
  with storagectl errno -5. Each recorded two reads and no WRITE or FLUSH.
  These were host stops, not shutdown passes. Fresh -b runs are separate.
* **FAIL sea1-indeterminate** on the unchanged audit's shutdown-entry
  assertion. One live description and reference became zero before S5,
  QEMU exit 0. This distinction also matters on other boots with a nonzero
  entry inventory. No assertion was removed.
* The first protected controls could not bind QMP sockets under sandbox
  restrictions. Both -b invocations ran successfully with socket access.
  Probe build logs 1 and 2 (probe-build.log and probe-build2.log) record
  missing relative paths to services and hello-linux in the isolated
  copy. Adding those links allowed build 3 to succeed. The historical
  attempts, including the one-core FLUSH timeout, remain in their original
  evidence trees. No shutdown refusal was overridden.

## Scope and admission

The baseline is [2B-1](hw-usb-11b-2b-1-qualification.md), [1A](hw-usb-11b-2b-1a-qualification.md)
and [2B-2](hw-usb-11b-2b-2-qualification.md). The last report admits this emulator grid.
For each firmware and CPU count the preserved indeterminate experiment shows both
PCI fences, status 17, 16 pinned pages, unclean lease settlement and S5.
SeaBIOS/2 ran first. The remaining runner checks the prior Settled line and exit,
compares the archived ISO bytes, checks SeaBIOS and uses the harness's version and
OVMF checks. A private variable store is used for each OVMF guest. QEMU 11.1.4
defaults to TCG here. Q35, 1536 MiB, xHCI 00:04.0, mouse port 1, keyboard port 2,
storage port 3. Terminal cases use independent PS/2 for poweroff.

All new local evidence lives under `target/hw-usb-11b-2b-3/`. Each writable
run starts with mkfs.fat on a new 64 MiB image, two seed files, fsck -vn,
mdir and byte comparisons with mtype. The sibling .pre and .before.img preserve
the initial state. Replacement B is a separate checked copy on a read-only node.
The .log and .driver files record commands. Each run directory contains the
available command.json, serial.log, commands.trace, cpu.json, hashes.json and
shutdown.json. NBD cases add events.jsonl. Inventory extracts and .audit files
sit beside the fixtures. Failed and uncertain images are retired. No repair,
provider restart, controller recovery or DMA reclamation was used.

## Synchronization review

* The active Rust CF8/CFC constants occur in sunlight-virtio/src/pci.rs.
  Both pci_read32 and pci_write32 take the same acquire/release guard before
  selecting the address and retain it through the data access. The other
  literal matches are historical source snapshots. No participating interrupt
  handler accesses this pair. The spin guard itself does not mask interrupts.
  The terminal command read, bus-master clear and readback are separate port
  transactions. The terminal mutex and sole live writer for the reserved BDF
  serialize that sequence. BAR sizing and firmware setup precede takeover.
  There is no general atomic read-modify-write API for competing PCI writers.
* sys_usb_storage_client verifies the direct grant and current owner, then
  checks the registered, non-exiting VFS peer against the pending reply.
  Both process identities include incarnation and address-space generation.
  SCHEDULER is dropped before terminal_settlement acquires TERMINAL_SETTLEMENT.
  PCI_CONFIG is innermost during I/O and released before serial output.
  Neither syscall retains a lock across the user MMIO interval. These are
  two validation snapshots. The latch stores process identities, not the
  pending call token, and does not pin scheduler records after unlock.
* begin refuses competing identities while Active and all starts once Settled.
  Only a matching Active pair can advance to Settled. A duplicate confirm
  after Settled returns Ok even for another pair and can repeat readback and
  increment the attempt counter. It cannot change the stored pair or phase.
  confirm runs **before** the second PCI check. A phase label alone cannot
  prove hardware safety. The kernel returns the actual fence result and the
  driver requires independent register, interrupt and ring proof. The hosted
  failed-first-fence test does not simulate failure after confirm. No new
  stale-call or failed-second-fence native injection was performed.
* The initial terminal report can retain IMAN.IP. The final proof requires
  USBCMD=0, USBSTS=1, IMAN=0, message interrupts disabled and PCI command
  0x503 (SeaBIOS) or 0x403 (OVMF). The original status 17 remains authoritative.
  The 16 controller pages stay pinned independently of the VFS transport
  inventory. No lease receipt substitutes for this proof.

## Workload and interpretation

storagectl uses libc and the authoritative userspace VFS mount. The base case
creates, closes and reopens HELLO.TXT (41 bytes) and STRIDE.BIN (3073 bytes).
The matrix adds exclusive TEMP creation, 512+19 bytes, a seven-byte overwrite,
file synchronization, rename to MOVED, exact read and EOF checks, truncation,
reopen and deletion, then EMPTY creation. Stress repeats the eight mutation
steps eight times. The expected unsupported rmdir leaves EMPTY empty.
Directory sync is unavailable. The detached sunlightctl client races raw
authority against the mount. The stock command owns one mount lifecycle.
The additional instrumented client launches a separate writer through that
same mount, as described below.

The clean audit verifies both FATs, allocation, exact names and payloads,
original files, SCSI order and unique request correspondence. Final SYNC10
precedes sealing, grant revocation, lease release, receipt and provider
clearance. The separate readback guest verifies HELLO and STRIDE, checks
read-only denial and exits without changing the image. Stress establishes
bounded accounting through pre-S5 descriptions and references, lease and
transport inventories and ring diagnostics. No whole-system heap or
per-operation scheduler census is inferred.

The removal and fault audits compare closed bytes, journal and SCSI evidence.
Flight holds metadata WRITE 114 to LBA 2050 before detach. Device error
applies the directory sector before returning failure. Indeterminate holds
the reply through timeout. The two terminal paths (flight and
indeterminate) require reset, no restart or later submission and hardware
proof before S5. An unused allocation in a withheld directory update is
expected evidence of containment and must stay untouched. Replacement
tests use a new connection under the existing provisioning policy. Stale
authority against a new writable owner is outside that policy.

## Additional native evidence

An isolated copy under `probe/` used a rustc workspace wrapper, with
`probe.patch` recording all four source deltas. The qualification kernel
read 00:00.0 on the BSP and 00:04.0 on the first AP immediately after the
AP published readiness. Both used pci_read32, including the original
compare-exchange loop. A failed acquisition followed by a busy load increments
one global counter. No holder waits for another CPU and no delay was added
inside the guard. On SeaBIOS/4 both CPUs reported 0..5182 and on SeaBIOS/2
both reported 0..2196. These are shared retry counts, not counts per CPU or
distinct collisions. Each participant completed 2048 reads with zero mismatches
against 0x29c08086 and 0x000d1b36. This demonstrates real contention for
ordinary configuration reads. Simultaneous competing command-register
writers and contention specifically during terminal shutdown remain NOT_RUN.
Hosted mutex races in settlement_tests.rs exercise the latch separately.

In sea4-probe the authenticated USB service ran on logical CPUs 0,1,2,3.
After PID 44 spawned PID 45, the parent's TEMP write entered on CPU 1,
the child's OTHER.BIN write entered on CPU 2 and later entries ran on CPUs
0 and 1. The child synchronized, reopened, compared 512 bytes of 0x5a,
deleted its own file and returned success before the parent's truncate.
The parent waited for it before withdrawal. The independent clean audit and
readback passed. Syscall reentries may repeat these samples. SCSI and provider
IDs count actual device requests. This shows overlapping client lifetimes
and CPU scheduling, without asserting parallel execution inside VFS.

In sea2-indeterminate-probe PID 9 executed on both CPUs. Both fence snapshots
on CPU 1 printed owner (9,56,36) and reply (3,50,25), in PID, incarnation,
address-space order. On stock runs the direct claim and authenticated VFS
registration supply these identities. The stock phase messages contain only
CPU, verification, result and count. The ledger reports both CPUs in fence
order. A multi-CPU guest alone supplies no evidence of a race.

HID holds cover WRITE 75 and SYNC 105. The audit requires five completions
in slots 1,1,2,1,2 while each command is pending, mouse x +23 and button
0→1→0 with ack=true, and Shift press and release. Keyboard PUB is emitted
only after USB_SNAPSHOT_ACK in services/sunlight-usb-mouse/src/main.rs.
Subsequent lowercase shutdown tests cleanup. Direct modifier bitmap
inspection and compositor visibility are NOT_RUN. The text console provides
no frame evidence.

The terminal SCSI mutation sequence is W2050 W1 W7 F W32 W1041 W2068 W2068 W2050
with reads interspersed. Final WRITE CDB is
`2a 00 00 00 08 02 00 00 01 00`. SYNC is
`35 00 00 00 00 00 00 00 00 00`. The NBD logs can include denied
zero-length op 3 teardown requests labeled unexpected-mutation. They have
no corresponding guest CDB. No fault experiment authorizes a repair.

## Regression controls

Both one-core firmwares passed the read-only mount/withdrawal audit, two-volume
protected FAT control and ordinary PS/2 shutdown. Hosted controller ownership
3/3, FAT 25/25, FS 144/144, SM 6/6 and USB 82/82 passed, including delivered
and undelivered quarantine IPC timeouts, lost withdrawal messages and stale
authority checks. Both VFS guards reported zero references and zero growth.
VFS 102/103, **FAIL** on the historical
`boot_root_seed_precedes_registration_and_writable_service_publication`
at file_channel.rs:108. Historical clean SYNC10 timeout remains unresolved.
Shutdown-entry description counts can vary. The required final state is zero
descriptions and references. No ordinary or physical profile was opted into
the writable features. The ordinary offline kernel build was restored after
the probe. Physical tests were NOT_RUN.

## Commands and build identities

Dirty HEAD 4645bf4c8fcd4b4445be034b71e317370b944b89. The only repository
source-tree addition is this report. All wrappers, patched copies, kernel
artifacts and raw evidence are local ignored outputs. No commit or push.
The initial status is in baseline. Commands below describe the retained
wrappers. Use unused stems for reruns. The case wrapper selects the ISO,
creates a new fixture, invokes the harness and matching audit, and runs a
separate readback for clean, matrix and stress. NBD cases require local
Unix sockets. The socket group ran separately from the other cases.

```sh
d=target/hw-usb-11b-2b-3
bash "$d/run" sea2-clean 2
python3 tools/audit_usb_fat_clean.py "$d/sea2-clean" 0
CPU=2 bash "$d/reboot" sea2-clean
bash "$d/case" sea 2 stress
bash "$d/grid" | xargs -P4 -n3 bash "$d/case"
bash "$d/grid" | grep -E ' (indeterminate|flight|media-error|hid)$' | NBD=1 xargs -P2 -n3 bash "$d/case"
bash "$d/case" sea 2 stress -b
bash "$d/case" ovmf 2 clean -b
bash "$d/case" ovmf 1 clean -b
bash "$d/case" sea 4 open-new -b
bash "$d/case" ovmf 2 open-new -b
NBD=1 bash "$d/case" sea 1 indeterminate -b
NBD=1 bash "$d/case" sea 2 hid -b
bash "$d/hosted.sh"
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
for f in sea ovmf; do
  bash "$d/control" "$f" read
  bash "$d/control" "$f" protected -b
  bash "$d/control" "$f" ps2
done
bash "$d/build-probe.sh" fault-probe
ISO=fault-probe bash "$d/run" sea4-probe 4 --matrix matrix
python3 tools/audit_usb_fat_clean.py "$d/sea4-probe" 1
CPU=4 bash "$d/reboot" sea4-probe
NBD=1 bash "$d/probe-case" sea 2 indeterminate -probe
for c in 2 4; do
  for f in sea ovmf; do bash "$d/probe-case" "$f" "$c" stress -dual; done
done
cargo build --offline -p sunlight-kernel
python3 "$d/verify.py"
python3 "$d/seed-check.py"
python3 "$d/dual.py"
python3 "$d/ledger.py"
```

SHA-256 of archived inputs and new builds follows. The final ordinary
build is separate from the archived ordinary and read-only regression images.

```text
85a85daee380bea00560598cad7502b26ee54f81c86123a49bd9d31a8e9f9c06  target/hw-usb-11b-2b-2/write.iso
48737178d74f878f3178b1af931d92b40e068b081905cf5ae23a3053f78a675b  target/hw-usb-11b-2b-2/fault.iso
df90a4fe2529d58c04340bdb9d239206fd11d724882aa013cd28bace2bc4e357  target/hw-usb-11b-2b-2/current.iso
51500900364a9ba028dac11f24ce6e70a4aa1d05fc67167e8e79b1fe69dc17dd  target/hw-usb-11b-2b-2/read.iso
e0438f8785be80f15ec270e0a83cf63a57fd72e9f52435ffa065f6653ca9bd55  target/hw-usb-11b-2b-2/read.elf
a8668d2b6d7393aea4ea5c863313b4062742b8c1d2848d99eca563129f57ab35  target/hw-usb-11b-1-resume/readonly-final.iso
b7dea28b1ab93d43f427232f5f6ab07c828fd97765d9b1daaf1b1712b39946e2  /usr/share/qemu/bios-256k.bin
cbabb20bb33d960f9106e0d76cd0668000ffc5bbcc2de3717eb4db7806532801  /usr/share/OVMF/x64/OVMF_CODE.4m.fd
5d2ac383371b408398accee7ec27c8c09ea5b74a0de0ceea6513388b15be5d1e  /usr/share/OVMF/x64/OVMF_VARS.4m.fd
e933e13cc60c07959f95f2cf6679b445ffeee986ca1dcdff1eb796a1b4532873  probe.elf
f81a5f5bf19feafcaa9f8d435410f6ea672c9a222c009ead20c4e9569a382387  target/hw-usb-11b-2b-3/fault-probe.iso
cc14863de1fa04914eda631a0f44a4a5496bd00fa9b37a0d3fb67f5cd86b87fa  target/x86_64-unknown-none/debug/sunlight-kernel
```

## Additional two-process stress and contention

The -dual runs add OTHER.BIN to the eight-round stress case. CPU sets
come from authenticated storage syscalls and file write syscall entries.
All logical/APIC mappings were identity mappings starting at zero.
Busy counts are shared by CPUs 0 and 1. Each CPU issued 2048 guarded
reads with zero ID mismatches. The service and both clients share one
authoritative attachment. All four probes passed the eight-round checks,
sibling verification, independent audit and fresh readback.

| Run | Busy retries | USB PID 9 CPUs | PID 44 CPUs | PID 45 CPUs |
|---|---:|---|---|---|
| sea2-stress-dual | 1617 | 0,1 | 0,1 | 0 |
| sea4-stress-dual | 3821 | 0,1,2,3 | 0,1,2,3 | 1 |
| ovmf2-stress-dual | 1487 | 0,1 | 0,1 | 0,1 |
| ovmf4-stress-dual | 3507 | 0,1,2,3 | 0,1,2,3 | 1 |

## Attempt ledger

The runner names identify firmware, logical CPU count and scenario.
Base, one-round and eight-round stock runs end on SYNC requests 525,
744 and 1990 respectively. The -new variants are the two replacement
cases. The independent competitor is denied lease, WRITE, FLUSH and fresh
grants while the device is online after media error (WRITE 114 outcome 10).
After terminal removal the same controller cannot be reactivated. Both
replacement variants kept B unchanged at SHA-256
`2514f1f01736c491798499b44cbda7469efc09d2f7de5ce667c151efe0225766`.
Stale descriptions returned BadFd and closed before retirement.
The successful stock, instrumented and retry runs each show one lease
release and zero final references. SeaBIOS/1 indeterminate -b passed
the original audit. OVMF/1 read and clean -b, OVMF/4 flight and the
first SeaBIOS/1 indeterminate showed one live description on entry.

Across all 67 primary fixtures including the two read-only controls,
the original files matched byte-for-byte and both FAT copies agreed.
Mirror agreement alone does not exclude orphaned clusters. The clean
audit also requires a successful read-only fsck and exact contents.

The independent ledger checks accepted/completed IDs against trace counts,
claim, registration, DMA retention, exit and image hashes. A separate seed
check compares both mirrors and both original files. The read-only reboot
hash equals the corresponding final image hash. The two read-only controls
have their own hash records under sea-read and ovmf-read. R/W/F counts only
READ10, WRITE10 and SYNC10. A/D counts accepted and completed requests,
including terminal errors. The last column gives the actual Active and
Settled CPU IDs. A dash means no terminal fence. Missing guest exit means
host termination. A failed audit is still FAIL even with exit 0.

| Run | Result | R/W/F | A/D | Releases | Guest exit | Fence CPUs |
|---|---|---:|---:|---:|---:|---|
| ovmf1-clean-b | PASS | 462/56/2 | 520/520 | 1 | 0 | — |
| ovmf1-clean | FAIL | 2/0/0 | 2/2 | 0 | — | — |
| ovmf1-flight | PASS | 100/8/1 | 109/109 | 1 | 0 | 0,0 |
| ovmf1-indeterminate | PASS | 100/8/1 | 109/109 | 1 | 0 | 0,0 |
| ovmf1-media-error | PASS | 100/8/1 | 109/109 | 1 | 0 | — |
| ovmf2-clean-b | PASS | 462/56/2 | 520/520 | 1 | 0 | — |
| ovmf2-clean | FAIL | 100/7/1 | 108/108 | 0 | — | — |
| ovmf2-flight | PASS | 100/8/1 | 109/109 | 1 | 0 | 1,1 |
| ovmf2-hid | PASS | 462/56/2 | 520/520 | 1 | 0 | — |
| ovmf2-idle-new | PASS | 405/56/1 | 462/462 | 1 | 0 | — |
| ovmf2-idle | PASS | 405/56/1 | 462/462 | 1 | 0 | — |
| ovmf2-indeterminate | PASS | 100/8/1 | 109/109 | 1 | 0 | 0,0 |
| ovmf2-matrix | PASS | 648/84/7 | 739/739 | 1 | 0 | — |
| ovmf2-media-error | PASS | 100/8/1 | 109/109 | 1 | 0 | — |
| ovmf2-open-new-b | PASS | 415/56/1 | 472/472 | 1 | 0 | — |
| ovmf2-open-new | FAIL | 2/0/0 | 2/2 | 0 | — | — |
| ovmf2-open | PASS | 415/56/1 | 472/472 | 1 | 0 | — |
| ovmf2-stress-dual | PASS | 1762/254/44 | 2060/2060 | 1 | 0 | — |
| ovmf2-stress | PASS | 1698/245/42 | 1985/1985 | 1 | 0 | — |
| ovmf4-clean | PASS | 462/56/2 | 520/520 | 1 | 0 | — |
| ovmf4-flight | PASS | 100/8/1 | 109/109 | 1 | 0 | 3,3 |
| ovmf4-hid | PASS | 462/56/2 | 520/520 | 1 | 0 | — |
| ovmf4-idle-new | PASS | 405/56/1 | 462/462 | 1 | 0 | — |
| ovmf4-idle | PASS | 405/56/1 | 462/462 | 1 | 0 | — |
| ovmf4-indeterminate | PASS | 100/8/1 | 109/109 | 1 | 0 | 3,3 |
| ovmf4-matrix | PASS | 648/84/7 | 739/739 | 1 | 0 | — |
| ovmf4-media-error | PASS | 100/8/1 | 109/109 | 1 | 0 | — |
| ovmf4-open-new | PASS | 415/56/1 | 472/472 | 1 | 0 | — |
| ovmf4-open | PASS | 415/56/1 | 472/472 | 1 | 0 | — |
| ovmf4-stress-dual | PASS | 1762/254/44 | 2060/2060 | 1 | 0 | — |
| ovmf4-stress | PASS | 1698/245/42 | 1985/1985 | 1 | 0 | — |
| sea1-clean | PASS | 462/56/2 | 520/520 | 1 | 0 | — |
| sea1-flight | PASS | 100/8/1 | 109/109 | 1 | 0 | 0,0 |
| sea1-indeterminate-b | PASS | 100/8/1 | 109/109 | 1 | 0 | 0,0 |
| sea1-indeterminate | FAIL | 100/8/1 | 109/109 | 1 | 0 | 0,0 |
| sea1-media-error | PASS | 100/8/1 | 109/109 | 1 | 0 | — |
| sea2-clean | PASS | 462/56/2 | 520/520 | 1 | 0 | — |
| sea2-flight | PASS | 100/8/1 | 109/109 | 1 | 0 | 0,0 |
| sea2-hid-b | PASS | 462/56/2 | 520/520 | 1 | 0 | — |
| sea2-hid | FAIL | 2/0/0 | 2/2 | 0 | — | — |
| sea2-idle-new | PASS | 405/56/1 | 462/462 | 1 | 0 | — |
| sea2-idle | PASS | 405/56/1 | 462/462 | 1 | 0 | — |
| sea2-indeterminate-probe | PASS | 100/8/1 | 109/109 | 1 | 0 | 1,1 |
| sea2-indeterminate | PASS | 100/8/1 | 109/109 | 1 | 0 | 1,1 |
| sea2-matrix | PASS | 648/84/7 | 739/739 | 1 | 0 | — |
| sea2-media-error | PASS | 100/8/1 | 109/109 | 1 | 0 | — |
| sea2-open-new | PASS | 415/56/1 | 472/472 | 1 | 0 | — |
| sea2-open | PASS | 415/56/1 | 472/472 | 1 | 0 | — |
| sea2-stress-b | PASS | 1698/245/42 | 1985/1985 | 1 | 0 | — |
| sea2-stress-dual | PASS | 1762/254/44 | 2060/2060 | 1 | 0 | — |
| sea2-stress | FAIL | 598/84/6 | 688/688 | 0 | — | — |
| sea4-clean | PASS | 462/56/2 | 520/520 | 1 | 0 | — |
| sea4-flight | PASS | 100/8/1 | 109/109 | 1 | 0 | 1,1 |
| sea4-hid | PASS | 462/56/2 | 520/520 | 1 | 0 | — |
| sea4-idle-new | PASS | 405/56/1 | 462/462 | 1 | 0 | — |
| sea4-idle | PASS | 405/56/1 | 462/462 | 1 | 0 | — |
| sea4-indeterminate | PASS | 100/8/1 | 109/109 | 1 | 0 | 1,1 |
| sea4-matrix | PASS | 648/84/7 | 739/739 | 1 | 0 | — |
| sea4-media-error | PASS | 100/8/1 | 109/109 | 1 | 0 | — |
| sea4-open-new-b | PASS | 415/56/1 | 472/472 | 1 | 0 | — |
| sea4-open-new | FAIL | 2/0/0 | 2/2 | 0 | — | — |
| sea4-open | PASS | 415/56/1 | 472/472 | 1 | 0 | — |
| sea4-probe | PASS | 712/93/9 | 814/814 | 1 | 0 | — |
| sea4-stress-dual | PASS | 1762/254/44 | 2060/2060 | 1 | 0 | — |
| sea4-stress | PASS | 1698/245/42 | 1985/1985 | 1 | 0 | — |

## Fixture SHA-256

| Run | Before | Closed |
|---|---|---|
| ovmf1-clean-b | `08e3fc312f36813d2bc559f3054141e3b2eb5c46df5063940a2679bcbc466f1f` | `760ead6c30920cc73595bfa92be9ab627eccb22d2c30491bdc2975f067d23be1` |
| ovmf1-clean | `16e4789aa6b51c2b358123860633d6142cf7a5dbd103a917e2c64123749bb252` | `16e4789aa6b51c2b358123860633d6142cf7a5dbd103a917e2c64123749bb252` |
| ovmf1-flight | `d4a2fa65fbb925b8541e3ccbe63cba903ca1329f5d2612fd5aac37ead349dc79` | `ba48ffd9abf60f00ba2071851c37fe3ffb409e8a4331cf04d98b9f4c8c50357c` |
| ovmf1-indeterminate | `8020fd18ae52d55363bf3f0c11e4fadb5d0c5e97e3016ccab2eaa12ad83e676e` | `fbdd72ad7ffd86cfd5b354287ee79fdb8606ce2a76229a9e9e5433061967f521` |
| ovmf1-media-error | `fa97478701ddfc228ea3fc4dc3b8fdaa176d6b301446367b781a7ffda469494e` | `735a26ecf6a16bdf24a10ba16d2d7b610ea90880068699e387cd8eeb7e71fda4` |
| ovmf2-clean-b | `57adfb0b6e848be97735e2ce98d09980bdc1d56fcfe87e18b2059897b976fd0b` | `694ba5002c3c750c9809fa8c12da3f3a32e408fad5be66905f39ac4fcb172c4f` |
| ovmf2-clean | `fe202163c8fec171dd3e99790577e80e137fafe89b9f1d5018a56da70fa83923` | `7c5189bf7619469755442a2a22c76f51b47b6d312ea4d110892a1d6353707182` |
| ovmf2-flight | `1e92c06c32b784a4d705b8d05e72d4c6043ddf0eee173f57595aba581b788408` | `7d5c770f5ff3659d4a9b6ddfd36f80242d535f3d5a6332bde831306fe6425797` |
| ovmf2-hid | `64ac4ac768ad8b9c489bce65f1e43814aad3da83e3ddb2f3dbd7aa3f56fd85b8` | `c83ba384e2f2a80d0ecd3c2e788e6c1d66fdbca4c74e1b45121f406890b4470a` |
| ovmf2-idle-new | `402def8b27ff04ce2d129f88a832869e04d4e9d9a4f58847d20048f784795882` | `5dc43c0e26d7acd811c0992fc0bfd6ba134eff9e0b7add378899082fd7bdb131` |
| ovmf2-idle | `d9df24d42a63ce5e03fbe73ae68443d4574020146f178338ef53a9784d792110` | `086f64921c6c8d590aae44993c78077addc3c0e372295dae693845b94317b3b4` |
| ovmf2-indeterminate | `90bc7fbbe0374044c1fceb8ad54af68f2587960dd68fd84983a51b2407e95a57` | `cc78d36b15ed6caa6754f592d3cb0f7b28d9e1b76ff6d486385d755d0c612212` |
| ovmf2-matrix | `b31973c927c87198f3d3683dbdcce127481ff3640f4ae84229bb030ca3c3b344` | `abad8b27cfc9c1fd43adc1f4392c63c433800d436a7ef847d48d265f72869fed` |
| ovmf2-media-error | `01c91cf6ca84c2f8eb53ab833321713379ac1f8a9222da66dcdbe3e50c0b71e6` | `415724fc9ab787f22d6f51c97811bb16f15b4e94304808fd526957b74372dd70` |
| ovmf2-open-new-b | `59a529e68e99712b07981e03ce0c93c0f7e906e03ff31ecd888160bba79cf5ca` | `c72f4561dfb63dacebb618f6a23092ecd4c90eec1f8c6fac6751070d457fc0d1` |
| ovmf2-open-new | `528eca982110fa15a7a6d4d0e40d15849cafb19b4dbf1c064462bcb0e1a369cf` | `528eca982110fa15a7a6d4d0e40d15849cafb19b4dbf1c064462bcb0e1a369cf` |
| ovmf2-open | `60b6279584f6f3d0a964eadaf542984110127900daf6cfae7e25dd014cf27a75` | `4af6cfd906c537e9e829f650c39f6139216ea7c1396a97c9d4b25f03343135db` |
| ovmf2-stress-dual | `bbe77910c579d4716dba65c4a64486f0ad89d44b4ed053b9ca90d396d7ab80da` | `8bf045cdd16b1cf11479a0ff481b81c89a3768a0ed1d5e067d3d51a132c805e5` |
| ovmf2-stress | `c8f57e9392812aaa971ac93ced5246ad29cdefadc2982484952f0ebfc3f51530` | `3f3069db47d11560cb0a724fba5c6c0e9450771647a5d679d6529355e2af9ae2` |
| ovmf4-clean | `b4db9ee36cb71e55773b68abd77a1f718aa503d0c33cd993540d9f7a31fb58e6` | `bc73c3f97c05c8374899a1ebe131902ae1bfe8b4939711f5c294b71d9cfbef6e` |
| ovmf4-flight | `030f0ec74b18435045aafe62849ab1b06f6515ee124ab62cb4e808c29794a90e` | `b8ce6460bc1421c3bdaa51296bf6f52b0c06628923ede1e88ee4b103bfaf642d` |
| ovmf4-hid | `33594bc13120ffcbb4357f33d98e53312635ff473900d331dcd6467f3aa6b708` | `f1bf4d38f3d63187552de4989b639dd323f814d923b45b30680367c0a7c211eb` |
| ovmf4-idle-new | `3f6277d3670fe8cd46a6855406624ec075b99fe7e79db61a0740298235683afc` | `a5f1b7824bdf48fa73fe0c97cf31d9b1ba9c53632d83e7ca47954166bc8ac7e1` |
| ovmf4-idle | `a57c56a6a3ac11808393b0cd12fef3445054c296496bbbc56449aacfd51d9417` | `dbb60c285b730b49a5bb2aed703674a2f1f76e5a338510a8701ed55251028bfe` |
| ovmf4-indeterminate | `00aefd46c3cfd977c7e917e6f7e80a2fe1de8cd0ed85fbee3fa71ef578d23195` | `20596d69f11a39d61f6de4f64e537bdf5f2a6c02e61da00e336066d4044fdabe` |
| ovmf4-matrix | `8ee31643d3fcaadbe80dba4b2fabde776a5db338f22321f48d25afd49f093d9c` | `c7fe253453002f293e8b3a0f68bf3896662021ea927fd698e99404e45896dd7f` |
| ovmf4-media-error | `2c845f61e181570a177f98c3fd404b54fcc8a4ae19c64d9c6eb17f6b24951c96` | `d518caf63cdab8609608390bb1fe08f43b64193e338849cba293be1337ae24ee` |
| ovmf4-open-new | `da1aedcf907a01e2a04b1069815783c40a13a9c16d391745f721048bd4515cdb` | `6c4bd8c3c1079c8c168105dc68d711b4c47f1d666a0f7c7b39ea8463d7515b99` |
| ovmf4-open | `bcebb8c21a44906f339dc6c346397d5586b49eb20a6d567d2dbb2dfa9635014b` | `e5cb73066c003c454ab05ca4f23ba579b20617fc387196186744e89a07dafc56` |
| ovmf4-stress-dual | `bd805167cc95616a96a440222d10b3ba6394b3d3ecddef1960c4784cfa765d3c` | `43cff3e56ac4ee96507aeb41b28ea88738289e8e698497c0f867dbdf1a168e1b` |
| ovmf4-stress | `ef995c5f2636dcfbe3e89b27127e6f7a2a6057e988b82adacd8c39fc892de0da` | `0eab5f6f9ca892f9d7dfd900962985e9acb2103166dea75e2cd640c08d896d26` |
| sea1-clean | `8506f83bdd558a4e6c1a56c8922733d5c198a720762289893ab9b7c0d0298931` | `b3cc42caef0435143608fb0c429f83e4c0de131da9570f611238d0ff08a72be0` |
| sea1-flight | `6f7890754c4cc68a3599c9c49b50d26d37c4e1185ed725918c82ae31906f319e` | `a82b5dfc5aa51ed9eaab64429465093859364bca6e3163a0dd143ceece8d21ec` |
| sea1-indeterminate-b | `1d0d7ebbf209f69b8a3a9b87108db4f53177c05001bb92d610d607bb3186019c` | `beff9e13967ade4a33a4cbc6f2cde42e81a07c42f81e98d9ead938ca6cf3a4d4` |
| sea1-indeterminate | `6d07690f416c2edce434055d4f7a771bf0ba28662ceb9bbefbef59b1b4d16fd3` | `ac2d20e3667e110f88f5daf6ed78d5bf121796372bd7dbb753b29c86d7ce17f7` |
| sea1-media-error | `989ae83a5998eea827fd42ba4a980899125969db855dadb63f5fb8d6ec540548` | `b714f018a6ebd9a16a4d5e9afca95b4fc0a37129ae8ccb165502449cf4ae7ee8` |
| sea2-clean | `3c4bfb3b8b8d05113a210c8409444b0429a5acdc1a8061d2fa770a1060220786` | `48ef750fb05bee84402c47128a2e91b92f6b15330f18a7b7632609f7eab0e6af` |
| sea2-flight | `68df38e0009675f7da86d267d756bb93857a7818cd2495a9973d86dd131bd861` | `24febe164ca4491cacd3b787da74f5f4aad5c17999f7cc13a0c5eeab47c9b209` |
| sea2-hid-b | `93acf0256f08b859001d205246e4c779d710c99d622daf5b1ccd4513985905cf` | `469a4f55f16c9c68b38f78f75851f9a07342f5fa56c48b5b1502d5f079d92bbb` |
| sea2-hid | `a6b841e138f116d26ca497779f9e2ec3952549a8275b16254bd7c9ea49d513ab` | `a6b841e138f116d26ca497779f9e2ec3952549a8275b16254bd7c9ea49d513ab` |
| sea2-idle-new | `02e193d14dcbf8207e0a9e9340dea53be093dcd427338b8c844b0d71ff57220f` | `d769315de9323a0e8cffdc9d92176f18e7f79eb531914a8bae3b993077f13fc4` |
| sea2-idle | `a1a05ad03eec829f653027a354646d88c9aa851093473d814010b5585eebabb3` | `78020c1bec410ea5fa431228b0f93afc07484369863dd3cd571cf6387bde6b5a` |
| sea2-indeterminate-probe | `1aea20231cfc2fbe4000ce170a945f1dcbc4167bebc87b443c4bc550d7b04458` | `9974e976d24d203cecfd2d2516caf89233c93a02902ee60b8f727bdb17faf1f4` |
| sea2-indeterminate | `0aa2c97eefa03d2e46f5ffaba7d1253142b7422eaae2d5679d0e3c455bdc4044` | `59a447a2be781529a2b744b2ccf949af2603fc5abd05f6c5df4c768113fd90b6` |
| sea2-matrix | `f3d905c64fdf7c745edb4f778843c171be81c1d0d575b35b283f38e26391c42a` | `bea0b7e95a7e7008e226facc40666e997d33f6751be40674023eadad65ee046b` |
| sea2-media-error | `9f9adad135bd8680ce16a70ed71fb1d2c8ff3f577796151464fdf1d46c6e928c` | `8f811c07c926900bbdf490e93def0252d90545626920a18597d0a855243f226f` |
| sea2-open-new | `f4f8f37e90187952a2399c8aae244511f49eaaf6817aab16037aea3a1d01369d` | `ac176e356407da14f95d6a27e4930f7be3ace1fe92ce751009caa3cce20c808f` |
| sea2-open | `c31297b3def80239c55b54c7f924e9db4eb433d54abdfd8bd82e5b20da050291` | `3989fc3b82e1dc52d522deb4cba048927689cc0b7f548e0319fd84af18f5ec91` |
| sea2-stress-b | `1dcf91b970c725bc6b6036d6a1e1b071d34ee541893ca0a17cad6df19b606514` | `83be31bec25aa90737ac439a2cdef4bfcda629af99f7e6836b03250be15e28ed` |
| sea2-stress-dual | `ff2922f7adaf39312deb42ef652557c4c0649a4da6d35799e7f072356d3d03b1` | `38a5b30b4f8b2bc95c44783e280724df0d738272ffc7151a3f53f35595aafaed` |
| sea2-stress | `404c887a4f03316f17c92512accb66f4e960f04fd9efce3a8b0f26e1f679cd3f` | `3eee1f1e456cc857800c2f98cbb3beae1990fe0d0e323ee8de522274b6160762` |
| sea4-clean | `88a8414b7f31ac1c7b38c85dd8fca524a92430561f56350919951e32743eb046` | `2c304267b8831eac77a41f091497a4b1529c5975782c63ff0ea9b7eddb16a5f8` |
| sea4-flight | `a1512af629905ae2db5e7982973910ec93e065d42eb9d4ff8042a70c61e57c18` | `0c600817a86293883426d65ddc896181b1870f2bc6b411f20aa10bee47372dd8` |
| sea4-hid | `61fe4adc82871a0d5f3902417cd01e58bc02dba1ac65d67ac9c92c99b1ee7281` | `ecac6511ab5044dab3e6fda327415f6218b93ac32a14ee6eb96b02baa74d47d0` |
| sea4-idle-new | `585173d27e35eb459994f902cbd9e9f71abafc3c7a216eb94ee2759d3ed911fb` | `0cc61694cf652df1eda478d67927dd388840fd4ed1bd8f0b6efda9e0dd10a21d` |
| sea4-idle | `56d372f5a4cf2cf9b9b3e0c6d33536da49ee14d9765bea07f12c6dd65c355922` | `767bfb1ca97ebd980b7f721a9617e9e7925dda639597edd905cd51802eb8f966` |
| sea4-indeterminate | `15d5c0c0ce59173131dc8becaff2c98eaca64db1bd88ff89ae425797e100751c` | `04fd13eddd4fcdb21ce3d914e09d8bcd3ceb6abd231c23b7ff48e36c399dcfd3` |
| sea4-matrix | `6ad5e57a32f4164420d3a7101a8fc11c3281e253db375bd8df69626bccc82155` | `44e9d9af8b4046b7508c94afccd06d8e7271f6b405800b3f1df07799b492963b` |
| sea4-media-error | `43e9522e68f10b99a96a7190cd7679f4e671951d30c5bdf40f4292f7983ded6f` | `e42442f27b2b8de8f1a919a3bac7c07c46488c70d7412a5e8493940643f2dbe4` |
| sea4-open-new-b | `57424fea470c317524b7dd1caa421787ea48ec3bdb1ca90981f9527afa517de4` | `831094367df44ca4d044228f13a570045e27e52c3414d7ad8a389155e504f3ef` |
| sea4-open-new | `ef3a260974961c02e0f3da78fabf98061aa43c61a5e77b35bd6d6e8328a5b29b` | `ef3a260974961c02e0f3da78fabf98061aa43c61a5e77b35bd6d6e8328a5b29b` |
| sea4-open | `b762bd6dca19b21a4aef16d948c3d747e23fe97aa2965b217f78e0c12c8fefad` | `549b48b4a07242f3168bc6cf5a9840666c85c2fe96d99c8bb2575221dc8dff5f` |
| sea4-probe | `2ebaa7f1796a0d843cec4c53d172a72c953f22c890fc5fcab7e30b7a462b3e13` | `738d684ee8bfe0b9438f64789651763803dcb1d13c84466b5844d97592214a1e` |
| sea4-stress-dual | `4f86456f3b36bc28e847d6520d752f945544385587c250b0341c2402ad1893ff` | `76b178458b44202b8d9326dad948e814addce9a79426bbf215db9a162022cd01` |
| sea4-stress | `422674ee3191569f72bc82b7084069a2b85cdb16ca94c3fb519bc456a161cc26` | `dcef8ff77676bd7a0c47938d3d2b8624a2bf56e83fcf90040d8a8b9f06947a8c` |
| sea-read | `aa71d8f2f94cdb780d8766825325823f08055604072b3b6ca5aeb3d6b560a5f8` | `aa71d8f2f94cdb780d8766825325823f08055604072b3b6ca5aeb3d6b560a5f8` |
| ovmf-read | `f43167fd89bbee116c06411597e10a69ec524b6bf2c81a98769352cb4c7959e7` | `f43167fd89bbee116c06411597e10a69ec524b6bf2c81a98769352cb4c7959e7` |
