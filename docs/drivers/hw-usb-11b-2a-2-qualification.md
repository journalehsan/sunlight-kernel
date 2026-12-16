# HW-USB-11B-2A-2 — terminal xHCI shutdown after an uncertain FAT WRITE

Request **114** left controller generation 1 able to access its transfer
and event state after the BOT status timeout. The [preserved
trace](../../target/hw-usb-11b-2a-1/indeterminate-review/serial.log)
has `PossiblySubmitted Err(Timeout) outcome=17 dma_settled=false`,
faulted detach of slots 1 and 2, authenticated unclean retirement and
one release of lease 1. Both shutdown attempts then reached
`S5 blocked by unsettled controller DMA lease=1` and errno 16.
The lease number identifies the source of the outstanding DMA obligation.
There was no second logical lease to release.

**S5 passed on stock SeaBIOS, Q35/TCG, QEMU 11.1.4, one vCPU.**
HW-USB-11B-2B remains **BLOCKED**. Evidence is local under
[`target/hw-usb-11b-2a-2/`](../../target/hw-usb-11b-2a-2/).
The [2A](hw-usb-11b-2a-qualification.md) and
[2A-1](hw-usb-11b-2a-1-qualification.md) records, failures and uncommitted
work at `4645bf4c8` remain in place.

## Results

| Gate | Status | Basis |
| --- | --- | --- |
| UNSETTLED-DMA-ROOT-CAUSE | PASS | 13-byte status TD and shared controller backing remained exposed after timeout. |
| TERMINAL-CONTROLLER-QUIESCENCE | PASS | Bounded halt, PCI fence, synchronous reset, all slots disabled, no restart. |
| PLATFORM-DMA-SAFETY | PASS | Limited to the audited emulated path below. One-way BME fence and cancellation proof, all frames pinned. |
| INTERRUPT-SETTLEMENT | PASS | Polling, INTx disabled, MSI/MSI-X off, pending event discarded, 16 interrupters cleared. |
| NO-PREMATURE-DMA-RECLAMATION | PASS | One boot-long 16-page pin. No free, reuse, replacement claim or retained-ring pool reclamation. |
| IMMUTABLE-INDETERMINATE-OUTCOME | PASS | Application failed, status 17 both before and after settlement, orphan remained. |
| PROVIDER-FENCE-RETENTION | PASS | Original reservation remained retired and quarantined. Online fence checks independently returned DENIED. |
| EXACTLY-ONCE-LEASE-SETTLEMENT | PASS | One release per fault boot, including the two-attempt refusal control. |
| FRESH-WRITABLE-OWNERSHIP-REJECTION | PASS | Live independent peer denied five operations after retirement on the online device-error profile. |
| NO-POST-FAILURE-MUTATION | PASS | Final CDB was the failed WRITE in both cases. No accepted successor, replay, compensation or SYNC. |
| DEVICE-ERROR-SHUTDOWN-REGRESSION | PASS | Outcome 10, unclean release and guest S5, exit 0. |
| INDETERMINATE-WRITE-S5-SHUTDOWN | PASS | Independent PS/2 shell, authenticated retirement and verified terminal settlement, guest S5, exit 0. |
| SAFE-SHUTDOWN-REFUSAL | PASS | Unresolved DMA blocked both baseline attempts. Hosted failures retain the obligation and VFS refuses retries. |
| INDEPENDENT-IMAGE-AUDIT | PASS | Whole-image comparison, FAT mirror checks, seed comparisons and non-writing fsck. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict and no-growth checks both zero. |
| HW-USB-11B-2B-ADMISSION | BLOCKED | No expansion of writable qualification or production admission. |
| VFS boot-root seed | FAIL | Historical hosted failure preserved. |
| Native failure-injection coverage | PARTIAL | Real NBD fault and late completion observed. Stuck halt/reset and bad PCI readback exercised in hosted tests. |
| Physical DMA drain, handoff, reboot persistence and physical writes | NOT_RUN | Outside this profile. |

## Ownership and the shutdown decision

The active path is `storagectl usb-write-fat` → VFS FAT attachment → scoped
WRITE child 6 → `usbblk` parent grant 7 → Ring 3 BOT/xHCI. The trusted VFS
peer was (3, 50, 25). The kernel reserved 00:04.0 against the incumbent
probe and bound PCI BAR 0xfebd4000, size 0x4000, to the original embedded
owner (9, 56, 36). Grant generation 1 survives exit. The only DMA allocation
was 0x10bf000 through 0x10cefff inclusive, 65,536 bytes. Offsets 0, 0x800,
0x1000 and 0x1400 hold DCBAA, command ring, event ring and ERST. Per-slot
storage starts at 0x1800 with stride 0x2800 and includes device/input
contexts, EP0, interrupt and bulk rings, report and bounce storage.
The mouse may still have a pending interrupt-IN request. Software detach on
fault skips slot release. It supplies no Stop Endpoint or Disable Slot
acknowledgment. No exact endpoint context state was inferred from detach.

The pre-shutdown kernel fixture inventory had zero descriptions, refs,
pending blocks, pending flush, retained data and transport pending, but
parent 1 was Active with committed lease 1. Its `retained_dma=0` accounts
only for the kernel lease. The independent xHCI pin remains held as required
by [HW-USB-06](hw-usb-06-qualification.md). No IOMMU is in this topology.
Neither a pin nor ACPI supplies a DMA barrier.

The usual shutdown syscall asks VFS to settle first. The authenticated
provider requires the quarantined owner, original reservation, closed
transfer admission, missing live storage binding and a terminal request.
The manager revokes the exact parent and children. The provider retires
the slot, retains the request, then attempts hardware shutdown before
answering VFS. The unclean log's `dma_retained=true` records the disposition
at slot retirement. The actual reply and status query both read the retained
request's current DMA obligation. Only that field can advance. A lost reply
does not cause a second reset. VFS releases the logical pin through
0x106/0x107, keeps the first unresolved DMA lease across retries, and
requires settlement before acknowledging S5. The kernel still checks its
own pre-S5 inventory. The successful trace shows parent 1 Vacant, no active
lease, no pending transport, unresolved=false and zero reclaimed bytes.

## Hardware proof and limits

The [firmware preparation contract](hw-usb-07-qualification.md) permits an
emulator-specific proof that old endpoints and DMA references are terminated.
The boot comment names 11.1.3. This run used 11.1.4. The inspected
[QEMU v11.1.4 xHCI implementation](https://github.com/qemu/qemu/blob/v11.1.4/hw/usb/hcd-xhci.c#L2719-L2764)
was saved as `xhci.c`, SHA-256
`1f1c6e7ade52074ad57d397041456d36fab0f3438ad5812584904f5560e6075b`,
matching the [09F audit](hw-usb-09f-qualification.md). This is an operator-selected
emulator contract. Guest PCI signatures cannot attest the host binary.

1. After the authenticated retirement, the sole service loop disables
   driver polling permanently. The original fault latch stays set.
   Terminal preparation requires a possibly submitted indeterminate WRITE.
   Run/Stop is cleared with controller interrupt enables off. Each wait
   uses the existing register poll with at most 128 attempts. HCHalted
   must be set with CNR clear. The run observed USBCMD=0, USBSTS=9,
   IMAN=1. Event pending with IE clear is consistent with the late status.
2. Only the original authenticated grant owner in a pending registered VFS
   call can use the new PCI operation. It requires one online core, the
   audited Q35/TCG firmware preparation latch, expected BDF, ID and BAR.
   Ring 0 checks PCI message interrupt enables and INTx masking, clears
   bus mastering and reads command back as 0x503. It exposes no enable
   operation. No interrupt route was registered for this polling owner.
3. On this emulation path the [USBCMD write handler](https://github.com/qemu/qemu/blob/v11.1.4/hw/usb/hcd-xhci.c#L2990-L3011)
   calls reset synchronously. Reset zeros CRCR and DCBAAP before disabling
   every slot. [Endpoint teardown](https://github.com/qemu/qemu/blob/v11.1.4/hw/usb/hcd-xhci.c#L1233-L1335)
   walks transfers, cancels and unmaps running asynchronous packets,
   drops retries and timers, frees transfer state and avoids old context
   writeback with DCBAAP zero. Reset clears all interrupter and event
   producer state. The guest requires HCRST and CNR clear, command zero,
   USBSTS exactly 1, cleared CRCR/DCBAAP/CONFIG and all 16 IMAN, IMOD,
   ERSTSZ, ERSTBA and ERDP register sets. A second PCI check observed
   0x503 with MSI/MSI-X disabled. There is no restart or ring setup.
4. Only then does the provider call `Outcome::settle_dma`. A timeout,
   invalid state, missing fence or surviving reference leaves the request
   pending for DMA purposes. The adapter stays disabled and the pin stays
   held on failure too. This proof does not authorize physical DMA reuse,
   owner replacement, recovery or general reset of mounted storage.

## Native correlation

[Indeterminate serial](../../target/hw-usb-11b-2a-2/indeterminate-traced/serial.log)
and [controller trace](../../target/hw-usb-11b-2a-2/indeterminate-traced/commands.trace)
show connection 2, slot 2. The NBD gate held LBA 2050 until the guest
reported status 17, then replied EIO without applying that sector.
The final WRITE(10) tag 0xd7 was followed by successful transport of the
512-byte OUT data on endpoint 4. The timed-out IN TD on endpoint 3 was
the 13-byte BOT command status wrapper, TRB 0x10c4a00, tag 0x22c, bounce
0x10c5200. QEMU logged an asynchronous transfer and late 13-byte completion
before halt. That completion only reports USB transfer length. Neither
its arrival nor reset identifies what reached the medium.

```text
[USB-BLK] WRITE10 request=114 grant=7 connection=2 controller=1 lba=2050 bytes=512 submission=PossiblySubmitted result=Err(Timeout) outcome=17 dma_settled=false
[USB-FAT] provider quarantine latched for uncertain mutation
[USB-FAT] write /mnt/HELLO.TXT error=Failed
[USB-ATTACH] unclean grant=7 lease=1 client=(3, 50) controller=1 connection=2 fence=retained dma_retained=true
[USB-TERM] verify=false USBCMD=0x0 USBSTS=0x9 IMAN=0x1
[USB-TERM] PCI 00:04.0 verify=false command=0x503 MSI/MSIX=off
[USB-TERM] verify=true USBCMD=0x0 USBSTS=0x1 IMAN=0x0
[USB-TERM] PCI 00:04.0 verify=true command=0x503 MSI/MSIX=off
[USB-TERM] result=Ok(()) outcome=17 dma_settled=true pinned_pages=16 fenced=true
[VFS-SHUTDOWN] released after authenticated unclean withdrawal lease=1
[VFS-SHUTDOWN] settlement confirmed before ACPI S5
[ACPI] Writing S5 0x2000 to PM1a_CNT 0x604
```

After the last CDB the trace contains one stop, one reset, 64 slot
disable events including mouse EP1/3 and storage EP1/3/4 disable events,
and no subsequent run, doorbell or transfer. The independent PS/2 path
omitted the USB keyboard. Both application exits were 1. Reads, mkdir,
clean unmount and remount failed after quarantine. No clean receipt or
clearance followed either failed WRITE.

[Online device-error serial](../../target/hw-usb-11b-2a-2/media-error-traced/serial.log)
shows connection 3, grant generations 3 and 4 issued to peer (43, 92, 102)
before quarantine. In the disposable fault profile the client stays alive,
polls for denial of exclusive acquisition and uses a diagnostic word on the
retired online denial to trigger four further IPC calls. VFS yields for
250 ms after release only in this profile. No safety decision uses that
delay. Operations 20, 9, 10, 14 and 15 (exclusive, held WRITE, held FLUSH,
fresh WRITE, fresh FLUSH) all reached production admission from that peer
and returned DENIED (1). The reservation alone independently denied each.
Fresh grants on the fenced run returned OFFLINE (3), excluded from this
proof. No new manager grant or controller activation was required.

## Closed images and controls

The first instrumented ISO `fault2.iso` (also linked as `traced.iso`) was
`b04875260cfbaa14e012ea386573fe2a6f5e2edbe3bf9a9aa4f81b6772ef8796`,
ELF `7eaadea6b84075292f2b669e7b2c8901b1642c70225dce7bf79107ed1e26222c`.
The first two fault boots on that ISO reached guest S5. Fresh traced boots
repeated both results with QEMU transfer and slot events enabled.
[Independent checks](../../target/hw-usb-11b-2a-2/checked-again.log)
compared each closed image against its own before image.

| Fixture | Before SHA-256 | Closed SHA-256 |
| --- | --- | --- |
| indeterminate-traced | 445879d3a5c4d4db3964ee83ed55a49e01812b6581b4367c0ddf8fca6d0996a2 | ede18faa8281853f17e06999b4b48388bfb18eef9782a72ebbd5172b7f4a0378 |
| media-error-traced | 3f5576ea3e310bb8a3ccd7cc3fa1810f549e14a5c7040b4c572784e5d50b001c | 0dc6e4a658f4589d5397698f9eacacd50ae51b962e9485a7b2fbaaa0435e6017 |
| clean-fault2 | 23ca6c0c33d6f408dc5f412757df382aa8edcb7ed2fe0c6a4cda957aee6082e1 | 118f421ed3b115b015923d5066e1e8e8c047bbb00939728963061cb20a56f2dc |

Each fault trace had eight WRITE(10) and one SYNCHRONIZE CACHE(10),
ordered `W2050 W1 W7 F W32 W1041 W2068 W2068 W2050`. Host NBD recorded
two denied teardown flushes (opcode 3, zero length) after failure, with no
guest CDB. The gate applied and synced the directory sector before EIO only
for the device-error case. The whole-image comparison permits four volatile
DOS timestamp bytes. FSInfo sectors 1/7 were invalidated, FAT sectors
32/1041 retain cluster 20 as EOC, LBA 2068 contains the 41-byte payload
and LBA 2050 contains HELLO.TXT. Its cluster/size pair was 20/41 on
device error and 0/0 on timeout. Non-writing fsck returned 0 and 1
respectively. The timeout image retained one orphaned 512-byte cluster.
Both seed files matched byte for byte. No failed image was reused.

The [clean run](../../target/hw-usb-11b-2a-2/clean-fault2/serial.log)
created and verified HELLO.TXT (41 bytes) and STRIDE.BIN (3073 bytes).
The final sync was request 525. Authenticated mutated withdrawal, lease
release, writable receipt, fence clearance and S5 succeeded. The host
checked all four files and fsck. The read-only rebuild
[`read.audit`](../../target/hw-usb-11b-2a-2/read.audit) verified 64
sectors, only discovery and read CDBs, one release, S5 and identical
image hashes `4050adc3578a259795a6c3c683a7f629ebc662bf98478252308d1134084af108`.
The [protected FAT harness](../../target/hw-usb-11b-2a-2/protected-new.host)
passed guest poweroff and both closed-image checks. That ELF predates
the extraction of the VFS refusal latch for hosted testing. Neither
read-only nor protected control exercises unclean retirement.

## Reproduction and attempts

Evidence scripts are local to the new output root. Use new names for
every writable run. `prepare.sh` refuses an existing image. The old
`fault-qualified.iso` SHA-256 was rechecked against 2A-1 before replay.
`indeterminate/`, `media-error/`, `clean/`, `readonly/`, `protected/`
and `ordinary/` here are new control runs using preserved binaries.
Only the two-refusal control needed harness termination (null exit in
[`shutdown.json`](../../target/hw-usb-11b-2a-2/indeterminate/shutdown.json)).
It is excluded from native poweroff success. The first build `fault.iso`
was superseded during instrumentation and did not supply qualification
evidence. A local runner waited for lowercase “iso ready” while the build
printed uppercase “ISO ready”. That waiting shell was stopped and the
completed ISO run directly. No guest termination was used to claim S5.

```sh
d=target/hw-usb-11b-2a-2
p=target/hw-usb-11b-2a-1
sha256sum "$p/fault-qualified.iso"
bash "$d/prepare.sh" indeterminate
python3 tools/test_hw_usb_11a_1.py "$p/fault-qualified.iso" "$d/indeterminate.img" "$d/indeterminate" \
  --preflight --writable --contender --fat-mode write --fat-fault indeterminate --ps2-shutdown --cpus 1 --expect-refusal
bash "$d/build-profile.sh" fault-final
for mode in indeterminate media-error clean; do bash "$d/native.sh" "$mode" fault-final; done
bash "$d/final-check.sh"
bash "$d/regress.sh"
bash "$d/hosted.sh"
```

The control originally ran before the explicit `--expect-refusal` option
was added. The fault build uses the 2A-1 environment plus the existing
fault probes, offline kernel build and hybrid ISO. The native wrapper runs
`tools/test_hw_usb_11a_1.py` with `--preflight --writable --contender
--fat-mode write --cpus 1`, adds the selected `--fat-fault` and uses
`--ps2-shutdown` for indeterminate only. The checker invokes
`python3 tools/audit_usb_fat_failure.py RUN MODE`, `sha256sum`,
`fsck.fat -vn`, `mdir`, `mtype` and `cmp`. The regression script rebuilds
the read profile, runs the USB mount audit and protected poweroff test,
then builds the ordinary ISO and runs `tools/test_hw_input_01.py` with
`--cpus 1 --topology ordinary`.

```sh
rustc --edition=2021 --test kernel/src/usb_direct_grant.rs -o "$d/controller"
"$d/controller"
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-fat -p sunlight-fs \
  -p sunlight-usb-mouse -p sunlight-sm -p sunlight-vfs-server --lib -- --test-threads=1 --nocapture
```

## Final verification

After restricting preparation to WRITE and extracting the existing sticky
VFS guard, the [final build](../../target/hw-usb-11b-2a-2/final-build.log)
produced ELF SHA-256 `b98c8d7d9a89575c7689f4d4d567faedb62a500607bf30efcc633fe627f9a169`
and ISO `9844ccc44141274787cb30748bcf9bdf392ce094286951f787889fe262cd477f`.
All three fresh guests reached ACPI S5 and exited 0. The final
[controller trace](../../target/hw-usb-11b-2a-2/indeterminate-fault-final/commands.trace)
and [image checks](../../target/hw-usb-11b-2a-2/final.checked) reproduced the
terminal sequence, online denials and image outcomes above.

| Final serial log | Before SHA-256 | Closed SHA-256 |
| --- | --- | --- |
| [Indeterminate](../../target/hw-usb-11b-2a-2/indeterminate-fault-final/serial.log) | cc118734957397a5660b0f761a994c1cdc0d14e910ee0d8e4bfdc9d23f6fe1d5 | 282923163e76f67b5917b9117ccc9651744aa80d4ec4e5c540a274c91b3e6f51 |
| [Device error](../../target/hw-usb-11b-2a-2/media-error-fault-final/serial.log) | 67bbc21979bc4666d8146d84e04e936470d15411d3cbeffdeb08c79e7f50cc29 | beefddb1b94191aff74c69dac9bbccd44d7ce004f23715d61e2deba76fb64db3 |
| [Clean](../../target/hw-usb-11b-2a-2/clean-fault-final/serial.log) | da1007ae759baa16a547d937f274007e2ad5dd9f341403a31a8d2226ac213321 | ba4c2453bb4b51438f9a4557aae8e24070993c2351d293494a1b18d1cc32ee5b |

The [ordinary rebuild](../../target/hw-usb-11b-2a-2/current.host) passed
desktop login, independent PS/2 control and shutdown. An additional
[refusal replay](../../target/hw-usb-11b-2a-2/refusal-traced/serial.log)
used the baseline ISO with the explicit refusal option and a new fixture.
It repeated the two refusals and single release and passed the independent
audit. Its host termination is also excluded from shutdown successes.

[Final hosted log](../../target/hw-usb-11b-2a-2/hosted-final.log) records
243 core passes (25 FAT, 143 filesystem, 69 USB, six manager), both
controller ownership passes and zero findings in each ownership guard.
The production terminal routine ran against scripted register responses
for success, repeated preparation, late completion, halt timeout, reset
timeout, stale rings, failed PCI checks and rejection of other operations.
The two original quarantine IPC-loss paths ran with delivery true and false.
The logical lease tests cover pending work and duplicate release. VFS
passed 101 including the new persistent refusal test. Both hosted runs
retained the original failure in
`boot_root_seed_precedes_registration_and_writable_service_publication`
at `file_channel.rs:108`. The earlier hosted run had 242 core passes
and 100 VFS passes before the additional scope and retry tests.
No native stuck-controller injection, real interrupt delivery test,
physical USB access or firmware/CPU matrix was performed.

## Changed files for this increment

- `ipc/src/usb_storage.rs`, `kernel/src/arch/x86_64/syscall.rs` and
  `kernel/src/usb_storage.rs` add the owner-only PCI operation, reuse the
  PCI capability walk and remember successful firmware preparation.
- `services/sunlight-usb-mouse/src/{lib,terminal,usb_mouse,usb_mouse/storage,storage_ipc}.rs`
  implement bounded terminal settlement, polling cessation, retained
  result handling, timeout and admission evidence and hosted tests.
- `services/vfs_server/src/directory/{attachment,attachment/native}.rs`
  expose the existing refusal rule to hosted tests and provide the
  qualification scheduling window. `services/sunlightctl/src/usb_storage.rs`
  retains the independent client for the online probes.
- `kernel/build.rs` tracks the fault and contender environment switches.
  `tools/test_hw_usb_11a_1.py` and `tools/audit_usb_fat_failure.py` record
  and check terminal controller events, shutdown and provider admission.
- `docs/architecture/ownership-boundaries.md` and this report document
  the boundary and evidence. All generated evidence stays under target.
  No commit or push.
