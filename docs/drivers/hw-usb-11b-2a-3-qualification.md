# HW-USB-11B-2A-3 — Extended QEMU writable FAT admission

**HW-USB-11B-2B-ADMISSION — PASS for one vCPU only.** Stock SeaBIOS and
the specified OVMF pair may enter qualification on QEMU 11.1.4 Q35/TCG.
Admission across the proposed 1/2/4-vCPU grid is **PARTIAL**. Both SMP
sizes remain **BLOCKED**. Extended matrix completion is **NOT_RUN**.

## EXACT-REMAINING-ADMISSION-BLOCKER

[2A](hw-usb-11b-2a-qualification.md) established first-failure containment.
[2A-1](hw-usb-11b-2a-1-qualification.md) explicitly required indeterminate
S5 and native post-retirement authority evidence. [2A-2](hw-usb-11b-2a-2-qualification.md)
passed both on SeaBIOS/1. Its admission row says “No expansion of writable
qualification or production admission.” It names no further failed focused
gate. Physical DMA drain was outside that contract. Focused qualification
remains **PASS**.

The [runner](../../tools/test_hw_usb_11a_1.py) rejected every FAT profile
outside SeaBIOS/1 before launch. Two independent constraints explain why
simply deleting that restriction would be wrong.

* **Firmware — resolved.** Boot discovery records the full 64-bit BAR.
  The old terminal check compared only the masked low word to that address
  and independently required upper word zero. Replaying the predicate with
  the [11A-3 OVMF claim](../../target/hw-usb-11a-3/ovmf-1-mount/serial.log)
  gives low address 0 versus 0x8000000000 and high 0x80 versus 0. Both
  comparisons fail before BME clearance. This was a predicate reproduction,
  with no pre-fix writable OVMF boot. [terminal_pci_fence](../../kernel/src/usb_storage.rs)
  now [checks](../../kernel/src/usb_direct_grant.rs) a 64-bit memory BAR
  against the entire nonzero reservation on both calls. No new authority.
* **SMP — BLOCKED.** [OWNER_TERMINAL_FENCE](../../kernel/src/arch/x86_64/syscall.rs#L15331)
  rejects scheduler.online_cores != 1 before PCI access. With multiple
  online cores even a successful halt cannot reach the required reset.
  [PCI configuration](../../sunlight-virtio/src/pci.rs) uses separate shared
  address/data port operations. The scheduler lock is dropped before PCI I/O.
  An SMP contract must establish cross-core serialization against competing
  configuration access and stable owner, pending call and polling exclusion
  through both fence checks before extending this syscall. A read-only SMP
  boot cannot establish that. The runner still rejects 2 and 4 upfront.
  Refusal is safe but cannot satisfy the required guest S5 result.

## EMULATOR-PROFILE-ASSUMPTIONS

Use only QEMU 11.1.4, Q35 TCG, 1536 MiB, one vCPU, one emulated
1b36:000d qemu-xhci at 00:04.0 (p2=3,p3=0, 16 KiB BAR), no passthrough
or IOMMU. The runner checks the emulator version and OVMF digests. Operator
selection remains essential. The TCG signature, Q35 ID, capability layout
and preparation latch cannot attest the host executable. The boot comment
references 11.1.3. The shutdown proof uses the 11.1.4 source audit in 2A-2.

| Firmware | Initial BAR | PCI command at boot → both fences | 1 vCPU | 2 / 4 vCPUs |
| --- | --- | --- | --- | --- |
| Stock default SeaBIOS | 0xfebd4000 | 0x0107 → 0x503 | PASS | BLOCKED |
| OVMF 4 MiB split pflash | 0x8000000000 | 0x0007 → 0x403 | PASS | BLOCKED |

Use read-only OVMF_CODE.4m.fd SHA-256
`cbabb20bb33d960f9106e0d76cd0668000ffc5bbcc2de3717eb4db7806532801`
and a private copy of pristine OVMF_VARS.4m.fd
`5d2ac383371b408398accee7ec27c8c09ea5b74a0de0ceea6513388b15be5d1e`.
The observed BAR placements are examples. Identity follows the reservation.
The [audit](../../tools/audit_usb_fat_failure.py) selects the exact command
pair by pflash presence. Bit 8 (SERR enable) differs. Both require INTx
disabled, BME clear, memory decoding enabled and MSI/MSI-X off.

## TERMINAL-SETTLEMENT-CONTRACT

1. Require successful exclusive firmware preparation (initial command/status
   1/8 or 0/9, old rings cleared), direct reservation before legacy probing,
   one original grant and polling owner. The kernel authenticates PID,
   incarnation, address space and a live registered VFS reply target.
2. [Provider retirement](../../services/sunlight-usb-mouse/src/storage_ipc.rs)
   requires the matching quarantined attachment, terminal logical work,
   closed admission and manager revocation. On uncertainty the binding is
   gone. The failed 13-byte BOT status transfer and mouse IN may still
   reference memory. Detach and late completion supply no drain proof.
3. The [faulted owner](../../services/sunlight-usb-mouse/src/usb_mouse.rs)
   stops polling permanently. [Preparation](../../services/sunlight-usb-mouse/src/terminal.rs)
   is limited to indeterminate WRITE. Allow pending events with delivery
   masked. Halt, check HCHalted and CNR, fence PCI, issue HCRST and verify
   reset completion with at most 128 attempts per wait. Require command 0,
   status 1, cleared CRCR/DCBAAP/CONFIG and all 16 interrupter register
   sets, then verify PCI again. No restart. The audited emulator reset
   synchronously disables slots, cancels and unmaps outstanding packets
   and destroys timers. This model behavior is shared across the two
   firmware profiles. It supplies no physical drain guarantee.
4. **IMMUTABLE-OUTCOME-PRESERVATION — PASS.** Only DMA disposition advances.
   Request 114 remains status 17. FAT returns failure and retains the orphan.
   No automatic WRITE/FLUSH replay or compensation.
5. **PROVIDER-FENCE-PRESERVATION — PASS.** Authenticated unclean retirement
   retains the reservation, with one logical release and no clean receipt.
   Offline denial after timeout is distinct from 2A-2's online independent
   DENIED evidence for exclusive acquisition, held and fresh WRITE/FLUSH.
6. **DMA-LIFETIME-PRESERVATION — PASS.** All 16 pages remain pinned for
   the boot on success and failure. No reclaim, reassignment or handoff.
7. **SAFE-SHUTDOWN-REFUSAL — PASS** from 2A-2 hosted failures and the
   preserved two-refusal control. Missing proof leaves DMA unresolved.
   VFS retains the refusal across retries even after logical release.
   Require VFS confirmation and clear kernel inventory before ACPI S5.
   Neither S5 nor a zero fixture DMA counter settles controller DMA.

## EXTENDED-QEMU-SAFETY-PREREQUISITES

For every admitted cell in 2B, record binary and firmware identity, CPU
count, command line, serial, controller/CDB trace, gate events and exit.
Use a new verified disposable FAT32 image and provisioning identity per
writable experiment. Attach on port 3 only after preparation, reservation,
claim and endpoint readiness. Keep mouse on 1 and keyboard on 2 with
i8042 off except for timeout, which requires independent PS/2 and no USB
keyboard. Check actual connection, grant, peer and lease generations.

* Require clean write, sync, authenticated withdrawal, one release, clean
  receipt, clearance and independent payload, mirror and fsck checks.
* Exercise applied device error (10) and uncertain WRITE (17) separately.
  Require first-error quarantine, denied subsequent access and remount,
  online independent post-retirement denials on device error, and the full
  terminal contract on timeout. Verify one stop/reset, 64 slot disables,
  no later run, doorbell or transfer. Correlate the last failed CDB with
  the gate and independently compare closed images, seeds and both FATs.
  Retire uncertain images permanently without repair.
* Require guest S5 and exit 0 for success. Record any refusal or missing
  evidence as incomplete or failed, preserve the pin and fence, and stop
  that cell. Host termination never counts. Retain read-only hash/CDB,
  protected FAT, PS/2 and ownership controls. Ordinary and physical
  diagnostic profiles remain read-only.

## REQUIRED-REGRESSIONS

**PASS** for the changed path. [New evidence](../../target/hw-usb-11b-2a-3/)
uses fault ISO SHA-256
`87f6a1e62d709e6f1a1f004c300577c0b97a2081bb7950e453eb9915e48ddd70`.
The 2A-2 build and fixture scripts were redirected to this new root.
Each probe used a fresh 64 MiB image. Both guests reached S5 and exited 0.

| Indeterminate probe | Before SHA-256 | Closed SHA-256 |
| --- | --- | --- |
| [SeaBIOS](../../target/hw-usb-11b-2a-3/sea/serial.log) | 01999227d908569170e3ac185d4ab8137e9f74fe5a5544afffc1414d537f9445 | 7bf4565136a796da86ea2b241f8f83a48051c6e35815d1813c5e2983f57a4494 |
| [OVMF](../../target/hw-usb-11b-2a-3/ovmf/serial.log) | 0257e44b23fcf3dd0d40bd5ed17b88a3d17e03c7146789492cd43498db3dfdbb | 749be4f916aa6f710c25e2c85d2287e70d42479ac9f3c4afc94370323c059301 |

Both independent audits passed. Eight writes and one earlier sync ended
with W2050. Both seeds matched. Non-writing fsck reported one unused
512-byte cluster and left each image unchanged. The updated checker also
passed the historical SeaBIOS final timeout trace.

```sh
d=target/hw-usb-11b-2a-3
# Recorded probe invocations. Use unused names for future fixtures.
bash "$d/build-profile.sh" fault
bash "$d/probe.sh" ovmf --ovmf /usr/share/OVMF/x64/OVMF_CODE.4m.fd --ovmf-vars /usr/share/OVMF/x64/OVMF_VARS.4m.fd
bash "$d/probe.sh" sea
for i in sea ovmf; do
    python3 tools/audit_usb_fat_failure.py "$d/$i" indeterminate
    fsck.fat -vn "$d/$i.img"
done
rustc --edition=2021 --test kernel/src/usb_direct_grant.rs -o "$d/controller"
"$d/controller"
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
```

Three controller tests passed including high/low mismatch and BAR type
rejections. Both ownership guards returned zero. Runner rejection checks
passed for 2/4 CPUs, incorrect or incomplete firmware and simulated 11.1.3.
Unchanged controls carry forward from 2A-2, with 243 core passes, 101 VFS
passes, online device error, clean writable, read-only, protected FAT and
ordinary PS/2 shutdown passes. Historical VFS boot-root seed **FAIL**
remains recorded. These controls were **NOT_RUN** anew in this increment.

**PRODUCTION-WRITE-READINESS — BLOCKED.** Disposable opt-in fixtures only.
**PHYSICAL-WRITE-READINESS — BLOCKED.** Physical DMA settlement and writes
remain **NOT_RUN**.
