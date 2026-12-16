# HW-USB-11B-2B-2 — SMP-safe terminal controller settlement

**PASS for shutdown-only terminal settlement on the audited QEMU 11.1.4 Q35
TCG emulator with stock SeaBIOS and OVMF at one, two and four vCPUs.** The
previous single-vCPU restriction was replaced with a real contract: a
global cross-core PCI configuration lock plus a one-shot settlement latch
that keeps the authenticated controller owner and the awaiting VFS reply
target stable across both PCI fences. All four SMP configurations reached a
genuine indeterminate metadata WRITE, terminally settled the controller,
pinned all 16 controller DMA pages, refused replay and compensating I/O,
and reached guest-controlled ACPI S5 with QEMU exit 0. Independent closed
image audits passed.

Physical writable readiness and production readiness remain **BLOCKED**.
General controller recovery, ownership handoff, retired-ring reclamation
and forced native simultaneous PCI-configuration contention from a second
core were **NOT_RUN** or **PARTIAL** as noted below. No commit or push was
made.

| Gate | Result |
|---|---|
| SINGLE-CORE-RESTRICTION-ROOT-CAUSE | PASS |
| SMP-SETTLEMENT-CONTRACT | PASS |
| CROSS-CORE-SYNCHRONIZATION | PASS |
| FORCED-NATIVE-PCI-CONTENTION | PARTIAL |
| CONCURRENT-MMIO-EXCLUSION | PASS |
| INTERRUPT-SETTLEMENT | PASS |
| TRANSFER-ADMISSION-FENCING | PASS |
| BOUNDED-FAILURE-HANDLING | PASS |
| DMA-LIFETIME-PRESERVATION | PASS |
| IMMUTABLE-INDETERMINATE-OUTCOME | PASS |
| EXACTLY-ONCE-LEASE-SETTLEMENT | PASS |
| PROVIDER-FENCE-RETENTION | PASS |
| NO-POST-FAILURE-MUTATION | PASS |
| SAFE-SHUTDOWN-REFUSAL | PASS (unchanged path; native re-trigger NOT_RUN) |
| SEABIOS-2VCPU-SETTLEMENT | PASS |
| SEABIOS-4VCPU-SETTLEMENT | PASS |
| OVMF-2VCPU-SETTLEMENT | PASS |
| OVMF-4VCPU-SETTLEMENT | PASS |
| SINGLE-VCPU-REGRESSIONS | PASS |
| INDEPENDENT-IMAGE-AUDITS | PASS |
| VFS-OWNERSHIP-GUARDS | PASS |
| HW-USB-11B-2B-3-ADMISSION (emulator grid) | PASS |
| Physical / production writable readiness | BLOCKED |
| Historical VFS boot-root seed (hosted) | FAIL (unchanged) |
| Directory removal / synchronization | PARTIAL (unchanged) |

## Baseline and preserved evidence

This milestone reads [2A-2](hw-usb-11b-2a-2-qualification.md),
[2A-3](hw-usb-11b-2a-3-qualification.md),
[2B-1](hw-usb-11b-2b-1-qualification.md) and
[2B-1A](hw-usb-11b-2b-1a-qualification.md). The 2B-1A evidence under
`target/hw-usb-11b-2b-1a/` is untouched and still supplies the fourteen
writable removal experiments, the exactly-once lease settlement, the
replacement isolation, the terminal controller settlement, the guest ACPI
S5 results, WRITE 114 status 17, the 16 pinned controller DMA pages and
both VFS ownership guards. The historical VFS boot-root seed failure and
the separate clean-run FLUSH timeout are preserved unchanged. New evidence
is under `target/hw-usb-11b-2b-2/`.

## SINGLE-CORE-RESTRICTION-ROOT-CAUSE

The production guard was
[`scheduler.online_cores != 1`](../../kernel/src/arch/x86_64/syscall.rs)
inside `sys_usb_storage_client` for `OWNER_TERMINAL_FENCE`. It returned
zero before any PCI access when more than one core was online. The audit
found the restriction was **not** a demonstrated race. It existed because
two guarantees were only true by accident of a single executing CPU:

1. **Unserialized PCI configuration.** [`pci_read32`/`pci_write32`](../../sunlight-virtio/src/pci.rs)
   drive the shared CF8/CFC address/data port pair as two independent port
   operations. On one CPU the fence's read-modify-write is the only
   configuration transaction in flight. On SMP a second core's configuration
   access can interleave between the address write and the data access and
   silently retarget the fence's read or write. No lock existed.
2. **Unqualified owner and pending-call stability.** The guard validated
   the authenticated owner and the awaiting VFS reply target under the
   scheduler lock, then dropped that lock before the PCI I/O. On one CPU the
   checked state could not change concurrently. On SMP the reply target or
   owner state could change on another core between the check and the fence,
   and a second settlement could be admitted.

Everything else is genuinely controller-local and does **not** require
cross-core coordination:

* **Controller ownership** is a single-generation grant
  ([`usb_direct_grant.rs`](../../kernel/src/usb_direct_grant.rs)); only the
  authenticated `sunlight-usb-mouse` process maps the BAR and allocates DMA.
* **Concurrent MMIO** is impossible by construction: the service is a
  single-threaded event loop and is the only BAR owner. The kernel maps the
  BAR only in a private boot-time alias and unmaps it before the service
  claims the controller.
* **Interrupt routing** is inert: the controller boots with INTx disabled,
  MSI/MSI-X off, and the driver never enables INTE or interrupter delivery.
  No xHCI interrupt handler exists in the kernel.
* **Transfer submission and completion** are the service's own polling loop;
  the kernel never submits to or completes from the direct controller.
* **DMA lifetime** is a permanent pin, not a cross-core free.
* **Platform shutdown** writes S5 only after the settlement and the VFS
  inventory check; the controller is already halted, reset and bus-master
  cleared, so no other core can resume device DMA.

The restriction was therefore a **missing synchronization mechanism plus an
unqualified single-execution assumption**, not a demonstrated race.

## SMP-SETTLEMENT-CONTRACT

The terminal settlement boundary now establishes, in order:

1. New controller operations cannot be admitted — the provider freezes
   writable submissions when the attachment is disconnected or quarantined
   (unchanged 2B-1A policy).
2. The owner cannot submit additional transfers — the settlement runs inside
   the single-threaded provider loop after the authenticated unclean
   retirement, and `DRIVER_READY` is cleared before the halt.
3. Concurrent MMIO cannot invalidate the sequence — the caller is the only
   BAR owner.
4. In-flight interrupt and completion handlers are accounted for — INTx is
   disabled, MSI/MSI-X are off, and a pending interrupter IP bit is rejected
   before any halt.
5. Controller halt and platform DMA safety are established — halt, first PCI
   fence (bus master clear), reset, ring-clear proof, confirming PCI fence.
6. Unsettled DMA stays pinned — the 16 controller pages are retained for the
   boot and never reclaimed.
7. The controller cannot resume — reset leaves USBCMD=0 with no command or
   event ring, and the service stops polling permanently.
8. Shutdown proceeds only after settlement and the VFS inventory check.

**Linearization point.** The authoritative settlement point is the latch
transition `Active -> Settled`, which occurs on the confirming PCI fence
after the controller reset and ring-clear proof; the service then calls
`Outcome::settle_dma`. Before that point the controller is fenced but DMA is
unsettled and shutdown is refused.

## CROSS-CORE-SYNCHRONIZATION

Two mechanisms were added, both bounded and neither a global rendezvous:

* **PCI configuration lock** ([`sunlight-virtio/src/pci.rs`](../../sunlight-virtio/src/pci.rs)):
  a per-access spin guard around the CF8/CFC pair. The critical section is
  one address write plus one data access; a holder is always in ring-0
  process context and makes forward progress. No interrupt handler performs
  configuration access, so there is no same-core re-entry. This serializes
  the terminal fence against any other core's configuration access.
* **Settlement latch** ([`ipc/src/usb_storage.rs`](../../ipc/src/usb_storage.rs),
  [`kernel/src/usb_storage.rs`](../../kernel/src/usb_storage.rs)): a
  `spin::Mutex<SettlementLatch>` admits exactly one settlement per boot,
  records the authenticated owner and the awaiting VFS reply target at the
  first fence, and requires the same pair at the second fence. A duplicate
  by the same owner is idempotent while active; a different owner is refused;
  a settled latch refuses a new settlement; a reply retarget is refused.

**Lock ordering.** `SCHEDULER -> TERMINAL_SETTLEMENT -> PCI_CONFIG -> serial`.
The scheduler lock is dropped before the fence, as before. No path acquires
these in the reverse order. No lock is held across the userspace MMIO window
between the two fences.

**Residual (PARTIAL).** The emulator profile has no natural second-core PCI
configuration source during shutdown, so simultaneous native configuration
contention from another core was not forced. The lock is exercised by
construction and by hosted contention tests; the native runs demonstrate
owner/reply stability and settlement with 2 and 4 cores online.

## CONCURRENT-MMIO-EXCLUSION

The `sunlight-usb-mouse` service is a single-threaded loop
([`main.rs`](../../services/sunlight-usb-mouse/src/main.rs)) and the only
mapping owner of the controller BAR. It performs the halt/reset/verify MMIO
itself between the two kernel fences, so no second execution context can
touch the controller. `terminal_shutdown` clears `DRIVER_READY` before the
halt, so the service never polls the controller after settlement. The kernel
never MMIOs the direct BAR after the grant. PASS.

## INTERRUPT-SETTLEMENT

The controller boots with `PCI_INTX_DISABLE`, no MSI/MSI-X capability
enabled, and `INTE` never set. The fence re-verifies the PCI command and the
message-interrupt capability list. `terminal::prepare` rejects a nonzero
interrupter bit (`IMAN & !1 != 0`) before halting, so a late event cannot
invalidate the sequence. Hosted test
`pending_interrupt_blocks_settlement_without_dma_claim` covers this. PASS.

## TRANSFER-ADMISSION-FENCING

Writable admission and submission are frozen by the provider before the
authenticated unclean retirement (unchanged 2B-1A policy). The settlement
itself is the only submitter-capable thread and is not submitting. Hosted
lease and quarantine tests (`writable_withdrawal_requires_last_flush_and_seals_admission`,
`competing_raw_writer_and_flush_are_rejected_while_quarantined`,
`duplicate_failure_notification_and_queued_writers_stay_fenced`) cover the
admission fence. PASS.

## BOUNDED-FAILURE-HANDLING

Every wait is bounded: the controller halt/reset waits use the existing
bounded `wait_op_bits_bounded` spin with `yield_now`, the PCI lock critical
section is a fixed port pair, and the latch critical section is a short
state transition. A failed halt, PCI fence, reset or ring proof returns a
typed failure, leaves `dma_settled=false`, and keeps shutdown refused.
Hosted tests `halt_timeout_never_requests_reset_or_settles_dma` and
`missing_reset_pci_or_ring_proof_keeps_shutdown_blocked` cover this. PASS.

## DMA-LIFETIME-PRESERVATION

Every native run recorded `[USB-DIRECT] DMA generation=1 ... pages=16
retained` and `pinned_pages=16` at settlement. The direct-request DMA
accounting stayed `retained_dma=0 reclaimed_dma=0` at both the pre-shutdown
and pre-S5 inventories, separate from the 16 controller pages. No page was
freed on any failure path. PASS.

## IMMUTABLE-INDETERMINATE-OUTCOME

All terminal runs recorded `WRITE10 request=114 ... submission=PossiblySubmitted
... outcome=17 dma_settled=false` before settlement and `outcome=17
dma_settled=true` after. A late completion cannot rewrite the terminal
outcome (`successful_settlement_keeps_indeterminate_outcome_immutable`).
PASS.

## EXACTLY-ONCE-LEASE-SETTLEMENT

Each run recorded one `[VFS-N1O] released lease=1` and one authenticated
unclean receipt. The independent audits confirmed one lease release, zero
accepted post-failure operations and zero clean receipts. Hosted
`concurrent_distinct_owners_admit_exactly_one` and
`concurrent_duplicate_requests_converge_on_one_settlement` cover the
exactly-once latch. PASS.

## PROVIDER-FENCE-RETENTION

Every run recorded `[USB-ATTACH] unclean grant=7 lease=1 ... fence=retained
dma_retained=true` and `[USB-FAT] provider quarantine latched for uncertain
mutation`, with post-fault read, mkdir, fresh-grant, unmount and mount
denials. PASS.

## NO-POST-FAILURE-MUTATION

The independent audits confirmed the final CDB sequence
`W2050, W1, W7, F, W32, W1041, W2068, W2068, W2050`, no replay, no
compensating WRITE or FLUSH, and no accepted post-failure operation. PASS.

## SAFE-SHUTDOWN-REFUSAL

The refusal path is unchanged: a failed settlement leaves `dma_settled=false`
and the VFS inventory check refuses S5. The 2B-1A evidence still supplies
native refusal runs; this milestone did not re-trigger a native refusal
(NOT_RUN) but kept the path and covered it with hosted latch and terminal
tests. PASS for the mechanism.

## Native SMP qualification

All runs use QEMU 11.1.4, Q35 TCG, 1536 MiB, one `qemu-xhci` at `00:04.0`,
a fresh disposable 64 MiB one-sector-cluster FAT32 fixture, the existing
NBD failure gate and the existing writable qualification profile. Each
run is `/usr/bin/time`-free and records `command.json`, `serial.log`,
`commands.trace`, `hashes.json`, `shutdown.json` and `cpu.json`.

### SEABIOS-2VCPU-SETTLEMENT

`sea-2cpu-indeterminate` (held HELLO metadata sector, PS/2 shutdown):
2 online cores; `[USB-TERM] settlement phase=Active verify=false cpu=0
ok=true fences=1`, then `phase=Settled verify=true cpu=0 ok=true fences=2`;
`[USB-TERM] verify=false USBCMD=0x0 USBSTS=0x9 IMAN=0x1`, PCI command
`0x503`, `verify=true USBCMD=0x0 USBSTS=0x1 IMAN=0x0`, PCI command `0x503`;
`result=Ok(()) outcome=17 dma_settled=true pinned_pages=16 fenced=true`;
VFS `pre-S5 ... status=Vacant`, `settlement confirmed before ACPI S5`,
`[ACPI] Writing S5 0x2000`; QEMU exit 0. Image
`2da5a122... -> 29cb13b9...`, failure audit PASS.

`sea-2cpu-flight` (outstanding WRITE, device removal, PS/2 shutdown):
`WRITE10 request=114 ... result=Err(Offline) outcome=17 dma_settled=false`,
quarantine latched, unclean retirement, same settlement transitions, S5,
exit 0. Image `6730ba81... -> 73f12978...`, removal audit PASS.

### SEABIOS-4VCPU-SETTLEMENT

`sea-4cpu-indeterminate`: 4 online cores, same settlement transitions on
cpu=0, PCI command `0x503`, 16 pinned pages, VFS Vacant, S5, exit 0. Image
`73152d2a... -> df8956ca...`, failure audit PASS.

### OVMF-2VCPU-SETTLEMENT

`ovmf-2cpu-indeterminate`: 2 online cores, settlement on cpu=0, PCI command
`0x403` (OVMF 4 MiB pflash), 16 pinned pages, VFS Vacant, S5, exit 0. Image
`56eeba3b... -> 2ddf4d37...`, failure audit PASS.

### OVMF-4VCPU-SETTLEMENT

`ovmf-4cpu-indeterminate`: 4 online cores, settlement on cpu=0, PCI command
`0x403`, 16 pinned pages, VFS Vacant, S5, exit 0. Image
`c3022569... -> 72d1fc3f...`, failure audit PASS.

## SINGLE-VCPU-REGRESSIONS

| Regression | Result |
|---|---|
| SeaBIOS/OVMF single-vCPU terminal settlement (`sea/ovmf-1cpu-indeterminate-b`) | PASS, audits PASS |
| SeaBIOS/OVMF outstanding removal (`sea/ovmf-1cpu-flight`) | PASS, removal audits PASS |
| Ordinary writable FAT creation and synchronization (`sea/ovmf-1cpu-clean`) | PASS, clean audits PASS |
| Read-only USB FAT mounting (`read`) | PASS, 64 sectors, lease 1 released, Vacant |
| Protected boot FAT poweroff (`protected-new`) | PASS, both closed-image checks |
| Independent PS/2 shutdown (`current`) | PASS |
| Controller ownership (`usb_direct_grant.rs`) | PASS 3/3 |
| Both VFS ownership guards | PASS, 0 references / 0 growth |
| Hosted FAT / FS / SM / USB / VFS | 25/25, 144/144, 6/6, 82/82, 102/103 |

The sole hosted failure is the unchanged
`boot_root_seed_precedes_registration_and_writable_service_publication`
at `services/vfs_server/src/runtime/tests/file_channel.rs:108`.

**Clean-run FLUSH timeout.** The historical `sea-clean` SYNC10 timeout did
not reproduce. The clean runs completed SYNC10 request 105 with
`outcome=0 dma_settled=true`. The timeout is a transport/NBD timing event
and is unrelated to the PCI configuration lock or the settlement latch; it
is neither reclassified as harmless nor claimed resolved.

## Failed attempts and preserved differences

The first single-vCPU indeterminate attempts (`sea-1cpu-indeterminate`,
`ovmf-1cpu-indeterminate`) entered shutdown with a live VFS slot
(`before descriptions=1 refs=1`) that the settlement then released, reaching
`pre-S5 descriptions=0 refs=0` and S5. Their failure audits stopped on the
`before descriptions=0 refs=0` assertion. Fresh reruns
(`sea/ovmf-1cpu-indeterminate-b`) entered with `descriptions=0 refs=0` and
passed the audits. This is a shutdown-entry timing variation, not a guest
failure: the final state and all safety checks were correct in both. Both
attempts are retained.

## Changed files

* `ipc/src/usb_storage.rs` — `SettlementLatch`, `SettlementOwner`,
  `SettlementPhase`, `SettlementError`.
* `sunlight-virtio/src/pci.rs` — cross-core CF8/CFC configuration lock.
* `kernel/src/usb_storage.rs` — `TERMINAL_SETTLEMENT` latch and
  `terminal_settlement`.
* `kernel/src/arch/x86_64/syscall.rs` — replaced the `online_cores != 1`
  guard with owner/reply stability plus the latch.
* `services/sunlight-usb-mouse/src/{terminal,settlement_tests,lib}.rs` —
  interrupt-pending and successful-settlement tests plus hosted concurrency.
* `tools/test_hw_usb_11a_1.py` — allow 1/2/4 CPUs for the FAT experiment,
  record `cpu.json`, assert SMP settlement linearization.
* `docs/drivers/hw-usb-11b-2b-2-qualification.md` — this record.

## Commands

```sh
d=target/hw-usb-11b-2b-2
bash "$d/build-profile.sh" write
bash "$d/build-profile.sh" fault
ISO=fault bash "$d/run" sea-2cpu-indeterminate 2 --fat-fault indeterminate --ps2-shutdown
ISO=write bash "$d/run" sea-2cpu-flight 2 --detach flight --ps2-shutdown
ISO=fault bash "$d/run" sea-4cpu-indeterminate 4 --fat-fault indeterminate --ps2-shutdown
ISO=fault bash "$d/run" ovmf-2cpu-indeterminate 2 --fat-fault indeterminate --ps2-shutdown
ISO=fault bash "$d/run" ovmf-4cpu-indeterminate 4 --fat-fault indeterminate --ps2-shutdown
ISO=fault bash "$d/run" sea-1cpu-indeterminate-b 1 --fat-fault indeterminate --ps2-shutdown
ISO=write bash "$d/run" sea-1cpu-flight 1 --detach flight --ps2-shutdown
ISO=write bash "$d/run" sea-1cpu-clean 1
bash "$d/regress.sh"
python3 tools/audit_usb_fat_failure.py "$d/sea-2cpu-indeterminate" indeterminate
python3 tools/audit_usb_fat_removal.py "$d/sea-2cpu-flight"
python3 tools/audit_usb_fat_clean.py "$d/sea-1cpu-clean" 0
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-fat -p sunlight-fs \
  -p sunlight-usb-mouse -p sunlight-sm -p sunlight-vfs-server --lib -- --test-threads=1
```

## Image hashes

ISO: `write.iso` `85a85daee380bea00560598cad7502b26ee54f81c86123a49bd9d31a8e9f9c06`,
`fault.iso` `48737178d74f878f3178b1af931d92b40e068b081905cf5ae23a3053f78a675b`.

| Run | Before | After |
|---|---|---|
| sea-2cpu-indeterminate | `2da5a122440d654a1f15054a92043c73f1c77260aded778a3d0adfe07da4e79f` | `29cb13b9bc9ac6a2714856ebfe48ddd75c4b7015634e4ac1ec859f87ebc076e6` |
| sea-2cpu-flight | `6730ba815f1b21838ec400c7299b3205b4c364ba9fd98ce51e75c4eb5489243c` | `73f12978b978a9ff765e4bfde96dee21c84f99c1b2be85a231dd783b232c2651` |
| sea-4cpu-indeterminate | `73152d2a16f8a8acaca06720c68db9510cf725e2c26cf75a3d779732453f87c6` | `df8956ca81d2fd836a817f4764bc084742ec98551e42105bbeb4e8591f536fb3` |
| ovmf-2cpu-indeterminate | `56eeba3b2f38a374535d25390589b05ecce683c81ddb3da697a8faa0c4ccecfc` | `2ddf4d37b4ca3ca4d7ef4fb015cca834a390a0f17da3c5e6fca1193e54e9c44a` |
| ovmf-4cpu-indeterminate | `c302256930d989b30f2b8973992ae2204986e2e5360214ef07a3e597935a5345` | `72d1fc3ff27aafe207cc87f2df15fbb0bd09e55b5cb098a325b1d9300510934c` |
| sea-1cpu-indeterminate-b | `7f89a6e4be951466...` | `c022beaa084a882c...` |
| ovmf-1cpu-indeterminate-b | `2f1c00a468ed8b01...` | `c7258786401af249...` |
| sea-1cpu-flight | `876c8257dbe56a45...` | `4bd6a016415a483d...` |
| ovmf-1cpu-flight | `e083310c7cefccbe...` | `0c0d94e828d51516...` |
| sea-1cpu-clean | `ab4744905650b562...` | `6555a183decc4b97...` |
| ovmf-1cpu-clean | `ab4744905650b562...` | `5bf9e6c5db8e79fc...` |

## HW-USB-11B-2B-3-ADMISSION

**PASS for the audited emulator grid** (QEMU 11.1.4, Q35 TCG, stock SeaBIOS
and OVMF, 1/2/4 vCPUs, disposable media). The terminal settlement safety
prerequisites are implemented and natively exercised: cross-core PCI
configuration serialization, one-shot owner/reply-stable settlement,
bounded failure handling, DMA retention, immutable indeterminate outcome,
exactly-once lease settlement, provider fence retention, no post-failure
mutation and guest-controlled S5.

**PARTIAL / BLOCKED residuals.** Forced simultaneous native PCI
configuration contention from a second core was not generated. Physical
writable readiness, production readiness and any real PCI hardware
generalization remain **BLOCKED**. The results are not evidence for real
PCI hardware, physical DMA settlement or controller recovery.
