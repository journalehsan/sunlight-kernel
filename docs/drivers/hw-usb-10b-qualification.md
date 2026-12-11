# HW-USB-10B — First native Ring 3 USB Mass Storage write

The focused stock SeaBIOS, one-vCPU Q35 run passed. The guest sent one
authenticated WRITE(10) to the provisioned disposable fixture. A separate
client read back the target and adjacent blocks. After native shutdown
reached S5 and QEMU exited 0, host inspection matched every byte of the
resolved medium to the expected image. This establishes tested contents
after orderly shutdown, with no durability or power-loss guarantee.

## Evidence

Run: `target/hw-usb-10b/focus-final/1cpu`. The single controller was
reserved after settled firmware handoff, claimed by the Ring 3 provider,
and the storage devices were attached afterward. The controller has three
usable ports in this profile; fixtures A, B and C occupied port 3 in
sequence while mouse and keyboard remained attached on ports 1 and 2.

```text
[BLOCK-MEDIUM] epoch=2373795529832030057 grant=3 rights=5 first=2 blocks=4 max=1024
[BLOCK-AUTH] issue role=1 recipient=Peer(43, 92, 102) provider=Peer(9, 56, 36) generation=3 device=Device { key: 3, connection: 3, controller: 1 }
scsi_disk_new_request Command: lun=0 tag=0xb data=2a 00 00 00 00 02 00 00 01 00
[USB-BLK] WRITE10 request=6 grant=5 connection=3 controller=1 lba=2 bytes=512 submission=PossiblySubmitted result=Ok(()) outcome=0 dma_settled=true
[USB-BLK-CLIENT] write request=6 completed=512 sense=0x000000 possibly_submitted=1 outcome=0 (OK)
[ACPI] Writing S5 0x2000 to PM1a_CNT 0x604
```

Guest three-block readback at LBA 1: FNV-1a64 `b4d48dc316d28b25` before,
`b19e451e52824125` after. Only offsets 1024–1535 were eligible to change;
the final region was 512 bytes of `a5`. The complete SCSI trace contains
one WRITE(10) and no SYNCHRONIZE CACHE. Fixture B returned Denied and C
returned ReadOnly, with no additional WRITE CDB. Independent mouse movement
(`emit_dx=23`) and USB keyboard shell input worked after the write.

| SHA-256 | Value |
|---|---|
| A base, before and after | `feb47c8a8a2c0fb94812b82a1993ed70767c03a51342cb7e077db407820ecffa` |
| A resolved, expected and observed | `29d247f046517e079754bc3df9c8ec097193121b4a6bc9412619039371829da7` |
| A modified region | `2ea16988ca9a3b973ff11693e6de4bd078775655cd6715c5a06a120f71b3e827` |
| B base, before and after; overlay has no allocated data | `cd1f99318724cda2b6c9ae16409a80abdd5a584f7f8a1fa7a032e0dfca7fcb2e` |
| C read-only image, before and after | `482513134c99a1099ba28ad693432c2d383a138f52ca8227df3736bf5c482c81` |

## Reproduction

```sh
env SUNLIGHT_USB_WRITE_TEST=1 SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel target/hw-usb-10b/write-input.iso
python3 tools/test_hw_usb_06.py target/hw-usb-10b/write-input.iso target/hw-usb-10b/focus-final --write --future --authority --runtime --takeover --cpus 1
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-ipc -p sunlight-sm -p sunlight-block -p sunlight-usb-mouse --lib --features sunlight-usb-mouse/usb_write_test
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
```

ISO SHA-256: `025a74ec4f48f8db2c2320ed8d6b5577725c968bd331187135d123e53abaadb8`.
Hosted tests: 311 passed. Both VFS guards: zero findings.

The archived HW-USB-10A plain ISO passed the ordinary disabled transport
replay with `--future --authority --issuer-loss --runtime --takeover --cpus 1`
(`ordinary/1cpu`). This covers independent issuance, stale and foreign
grants, issuer loss/restart, read operation, and native shutdown on that
baseline image. It is not a new ordinary-build boot from this tree.

The rebuilt current ordinary ISO (`ordinary-current/1cpu`) also passed
that replay and reached S5. Its embedded binaries lacked both the
qualification CLI string and WRITE10 dispatch log string. The opt-in
negative replay (`negatives/1cpu`, same arguments) passed the native
read-only grant, missing payload, unauthorized range, out-of-capacity
LBA, oversized count, revoked grant, cross-process reuse, detach and
issuer restart probes. The independently scoped FLUSH request still
returned TransportDisabled. Both replays traced zero WRITE and zero
SYNCHRONIZE CACHE and preserved the fixture hashes.

## Attempts and independent gates

- `focus`: ISO lacked input-capture boot options. It logged the mouse
  publication but did not reach the harness input checkpoint; zero writes.
  The initial overlay also lacked persistent backing metadata.
- `focus-retry`: exactly one WRITE and correct guest readback. Native S5
  closed the monitor during Return release; the overlay allocation check
  also counted backing-depth extents. Independent offline conversion later
  confirmed the expected full-image hash. `focus-final` fixed both harness
  checks and recorded QEMU exit 0.
- `uncertain` and `uncertain-retry`: QMP `write_aio` breakpoint did
  not witness a held backend write. The former stopped before a WRITE CDB;
  the latter completed the WRITE normally. Both timed out at QMP.

The retry with the NBD transfer gate (`uncertain-nbd/1cpu`) captured and
validated the exact OUT bytes at offset 1024. The backend withheld its
reply until after the guest's timeout, fence and client status 17. The
ordered journal recorded `write-hold` → `client-indeterminate` →
`write-failure-reply` for cookie 1. The serial trace records:

```text
[USB-BLK] WRITE10 request=6 grant=5 connection=3 controller=1 lba=2 bytes=512 submission=PossiblySubmitted result=Err(Timeout) outcome=17 dma_settled=false
[USB-BLK-CLIENT] write request=6 completed=0 sense=0x000000 possibly_submitted=1 outcome=17 (Indeterminate (write may have reached the medium; not retried))
```

The raw trace shows one WRITE(10), with tag 0xb and the same CDB as the
focused run. The backend intercepted the payload before modifying its
disposable image; its host hash matched the original A hash. The DMA
arena remained retained (one allocation, generation 1, 16 pages),
and the port retirements report `faulted=true`. The fault guest was
terminated by the harness; this is separate from the successful S5 runs.
The native result was observed once before the late backend reply;
immutability across later finishes is covered by the hosted model.

| Gate | Status | Boundary |
|---|---|---|
| OPT-IN-WRITE-BUILD | PASS | Qualification ISO built and booted. |
| ORDINARY-BUILD-WRITE-DISABLED | PASS | Current ordinary ISO omits the qualification path; native TransportDisabled replay passed. |
| PHYSICAL-BUILD-WRITE-DISABLED | PARTIAL | Native dispatch requires a direct owner and serial-bound trusted QEMU provisioning; no new physical build or boot tested. |
| AUTHENTICATED-WRITE-REQUEST | PASS | Independent issuer and authenticated recipient, above. |
| SCOPED-MEDIUM-AUTHORIZATION | PASS | Provisioned geometry, connection, port, serial, WRITE right, LBA and byte bounds. |
| WRITE10-TRANSPORT | PASS | Native BOT GOOD with exact transfer lengths. |
| SINGLE-BLOCK-WRITE | PASS | LBA 2. |
| MULTI-BLOCK-WRITE | PASS | Two blocks at LBA 3; independent guest and host verification. |
| WRITE-PAYLOAD-INTEGRITY | PASS | Copied bounded payload, independently verified contents. |
| EXACT-MODIFIED-REGION | PASS | Entire resolved image matches expected. |
| INDEPENDENT-HOST-VERIFICATION | PASS | Closed overlay conversion and byte comparison. |
| UNAUTHORIZED-MEDIUM-REJECTION | PASS | B denied, unchanged. |
| WRITE-PROTECTED-MEDIUM-REJECTION | PASS | C rejected, unchanged. |
| NO-AUTOMATIC-WRITE-RETRY | PASS | One focused CDB and hosted negative tests. |
| NATIVE-INDETERMINATE-OUTCOME | PASS | One NBD-held WRITE, timeout/fence and native IPC status 17, without replay. |
| WRITE-DMA-LIFETIME | PARTIAL | Normal request settled; pending writes retain slot data and fence preserves controller arena. Physical settlement NOT_RUN. |
| SHORT-WRITE-SAFETY | PARTIAL | Hosted exact bulk-OUT and malformed CSW cases pass; native malformed write not qualified. |
| HID-DURING-WRITE | PARTIAL | Independent mouse and keyboard operation after storage activity; no overlap proven for the focused write. |
| NATIVE-FIRMWARE-CPU-MATRIX | PARTIAL | See matrix evidence below; HID overlap and per-cell stale WRITE grants not qualified. |
| ORDINARY-GUEST-SHUTDOWN | PASS | Native shutdown reached S5; exit 0. |
| FLUSH-EXECUTION-DISABLED | PASS | No writable FLUSH branch; no cache synchronization CDB. |
| VFS-OWNERSHIP-GUARDS | PASS | 0 / 0. |
| QEMU-WRITE-QUALIFICATION | PARTIAL | Focused integrity passes; broader authorization and fault gates tracked separately. |
| PRODUCTION-WRITE-READINESS | BLOCKED | No writable production publication, VFS mounting or durability guarantee. |
| PHYSICAL-WRITE-READINESS | BLOCKED | No physical writes. |

10A's malformed data-phase and QMP powerdown limitations remain PARTIAL.
Earlier TTY, harness and emulator failures remain in the 09D, 09F and 10A
reports. The focused run does not reopen their architecture decisions.

## Matrix

`--write-matrix --future --authority --runtime --takeover --cpus 1 2 4`
uses fresh media per guest; add `--firmware /usr/share/edk2/x64/OVMF.4m.fd`
for OVMF. The two WRITE CDBs are for LBA 2/count 1 and LBA 3/count 2.
Verified matrix runs returned guest FNV-1a64 `af1cca90f8c26d25` for
LBA 1/count 5, with resolved SHA-256
`e236106b7ed5fbe77ce8e5fa559aa17b6c74110b946072fcd840bb797d4c083a`.
Each passing cell checks both denied media, the complete resolved image,
two WRITE commands, zero cache synchronization commands and S5.

| Firmware | 1 vCPU | 2 vCPU | 4 vCPU |
|---|---|---|---|
| SeaBIOS | PASS | PASS | PASS |
| OVMF | PASS | PASS | PASS |

## Changed files

- `sunlight-block/Cargo.toml`, `sunlight-block/src/usb_msc.rs`: opt-in
  WRITE(10) and hosted tests for incomplete bulk-OUT, malformed CSW and
  no replay.
- `kernel/build.rs`, `services/sunlight-usb-mouse/Cargo.toml`,
  `services/sunlightctl/Cargo.toml`: opt-in build wiring.
- `services/sunlight-usb-mouse/src/usb_mouse.rs`,
  `services/sunlight-usb-mouse/src/usb_mouse/storage.rs`: existing Ring 3
  transport, command dispatch and DMA disposition.
- `ipc/src/usb_storage.rs`, `services/sunlight-usb-mouse/src/storage_ipc.rs`:
  bounded copied staging, granted write dispatch, and retained outcomes.
- `services/sunlightctl/src/usb_storage.rs`: qualification command.
  `write PORT GRANT LBA COUNT PAYLOAD` accepts exact hex or `fill:HH`.
  Because the grant is process-bound, `request-scoped` asks the independent
  storage manager to issue the grant to the current client invocation.
- `tools/test_hw_usb_06.py`, `tools/usb_read_gate.py`: fresh fixtures,
  closed-image verification and exact one-shot backend write gate.
