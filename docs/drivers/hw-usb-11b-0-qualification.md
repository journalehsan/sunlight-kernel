# HW-USB-11B-0 — Writable VFS admission gates

**HW-USB-11B-1-ADMISSION: BLOCKED.** In `sunlight-fat/src/fat/write.rs`,
`mkdir_path` initializes a child before publishing its parent entry. If
publication reaches media but its completion is uncertain, the generic error
branch can call `free_chain` on that same child. The directory could now point
to freed clusters. Suppressing command replay in BOT alone cannot prevent
this second mutation. No writable filesystem was mounted.

| Gate | Status | Evidence / outstanding requirement |
|---|---|---|
| STALE-WRITE-GRANT-MATRIX | PASS | SeaBIOS and OVMF, each at 1, 2 and 4 vCPUs. |
| STALE-FLUSH-GRANT-MATRIX | PASS | Same six cells, separate live barrier recipient. |
| FRESH-WRITABLE-AUTHORIZATION | PASS | Both fresh grants succeeded after generation 3 → 6 in the focused guest. |
| NATIVE-MALFORMED-WRITE | PARTIAL | Backend EIO is distinct from a short USB OUT completion. |
| NATIVE-INVALID-CSW | NOT_RUN | NBD cannot alter a USB CSW. |
| NO-FALSE-WRITE-SUCCESS | PARTIAL | Hosted exact OUT and trustworthy CSW tests pass. |
| NO-AUTOMATIC-REPLAY | PARTIAL | Hosted transport checks and native timeout evidence; FAT remains unqualified. |
| DMA-LIFETIME-PRESERVATION | PARTIAL | Hosted quarantine and late-completion checks pass; physical settlement NOT_RUN. |
| WRITABLE-VFS-AUTHORIZATION-READINESS | BLOCKED | SM grants role 3 only VFS READ. |
| EXCLUSIVE-WRITABLE-LEASE-READINESS | BLOCKED | No demonstrated exclusion of overlapping writers across USB grant clients. |
| FILESYSTEM-INDETERMINATE-OUTCOME-READINESS | BLOCKED | FAT erases block errors and can issue compensating writes. |
| FILESYSTEM-FLUSH-READINESS | BLOCKED | No USB VFS grant or complete dirty-state/barrier protocol. |
| READ-ONLY-VFS-REGRESSION | PASS | SeaBIOS/1 mount and replacement: 64 and 82 reads; leases 1 and 1/2 released exactly once, all parents Vacant. |
| VFS-OWNERSHIP-GUARDS | PASS | Zero references and zero new references. |
| HW-USB-11B-1-ADMISSION | BLOCKED | Require fail-stop FAT mutations and exclusive authority before mounting. |
| PRODUCTION-WRITE-READINESS | BLOCKED | No production writable USB publication. |
| PHYSICAL-WRITE-READINESS | BLOCKED | Controller admission unchanged; no physical write or DMA test. |

## Integration required

Keep VFS as mount owner, the storage manager as grant issuer, and the Ring 3
USB provider as transport owner. `services/vfs_server/src/usb_volume.rs`
already authenticates the endpoint and obtains geometry, READ authority
and both generations. Its read cancellation path is not a mutation protocol.
Extend the same interface to bind independently scoped WRITE and explicit
whole-device FLUSH to the attested VFS image, provider, device and connection.
The diagnostic profile permits LBAs 2–5, not a FAT volume; authorize only
the actual disposable filesystem extent. Do not widen diagnostic grants.

SM's `services/sunlight-sm/src/block.rs` must exclude overlapping writers
and coordinate the barrier with every writer to the device, including
diagnostic clients, before writable attachment publication. Preserve Busy
for active grant revocation. Drain admitted requests before clean release;
removal retires the binding without transferring it to a replacement.

The existing FAT VFS adapter poisons the mount on a returned mutation error
(`sunlight-fs/src/vfs.rs`, `mutation`). This is too late to prevent
compensation inside FAT. File sync already delegates to FAT sync on writable
devices, collapsing most failures to Io. DeviceWithdrawal already calls
root directory sync for writable devices before marking itself synchronized.
Extend these existing paths rather than adding another mount lifecycle.
Propagate submission uncertainty through the block adapter and FAT error
type. Latch the first uncertain mutation on the attachment before returning
control to FAT. Stop retries, compensation, further writes and ordinary
flushes, including during descriptor close or unmount. Preserve the request
identity and report recovery required. A device-reported failed command
can also have changed sectors; established failure does not authorize
blind rollback. No cache belonging to an old generation may be written to
a new one.

Define and test ordering for data initialization, FAT chain/mirror changes,
directory publication and eventual freeing. Track dirty state until the
covering barrier succeeds. `Fat32::sync` in `sunlight-fat/src/fat.rs`
delegates to the backing device; `flush` reduces the result to a boolean.
Route file sync and filesystem sync through a real covering barrier, draining
pending writes first. Clean unmount must stop admissions, synchronize, then
retire exactly once. On dirty removal withdraw access and retain the failure
record without starting a new flush. The read-only removal matrix does not
prove these properties.

## Reproduction and evidence

Artifacts under `target/hw-usb-11b-0`. Each native harness retains serial
logs; writable runs retain the SCSI trace and fixture comparisons. The
reconnect client stays alive across QMP deletion and replacement; its
intended command sequence is WRITE, FLUSH, WRITE, FLUSH. The media error
backend modifies only the exact checked disposable payload before returning
EIO. Neither mechanism synthesizes a malformed USB packet. A native short
OUT or invalid CSW would require a device-side USB fault fixture below BOT;
the historical crashing overrun experiment was not repeated.

```sh
D=target/hw-usb-11b-0
F=target/hw-usb-11a-2
env SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 SUNLIGHT_USB_WRITE_TEST=1 cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel "$D/reconnect.iso"
python3 tools/test_hw_usb_06.py "$D/reconnect.iso" "$D/focus" --reconnect --future --authority --runtime --takeover --cpus 1
for mode in write-uncertain flush-uncertain media-error; do
  python3 tools/test_hw_usb_06.py target/hw-usb-10c/flush.iso "$D/$mode" --"$mode" --future --authority --runtime --takeover --cpus 1
done
python3 tools/test_hw_usb_11a_1.py target/hw-usb-11a-3/native.iso "$F/A.img" "$D/mount" --cpus 1
python3 tools/test_hw_usb_11a_1.py target/hw-usb-11a-3/native.iso "$F/A.img" "$D/replace" --cpus 1 --case replace --replacement "$F/B.img"
for case in mount replace; do python3 tools/audit_hw_usb_11a_3.py "$D/$case" "$case"; done
python3 tools/test_hw_input_01.py target/hw-usb-08/ordinary-serial.iso --machine q35 --topology ordinary storage --cpus 1 --out "$D/incumbent"
python3 tools/test_vfs_protected_boot_poweroff.py target/hw-usb-07/protected-fat.elf "$D/protected"
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-block -p sunlight-usb-mouse --lib --features sunlight-usb-mouse/usb_write_test
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
```

Hosted results: 79 block and 50 USB service tests passed, including
short OUT, invalid CSW, immutable terminal results and quarantine.
Protected FAT passed orderly shutdown and both offline comparisons.
Incumbent ordinary/storage guests both passed orderly shutdown.
The historical hosted VFS failure and first stress run's unexplained
cycle-14 read failure remain recorded in 11A-3. Downstream keyboard
modifier acknowledgment during mutations remains incomplete.

The ordinary transport-disabled regression passed on the archived ordinary
image (`python3 tools/test_hw_usb_06.py target/hw-usb-10b/ordinary-current.iso "$D/ordinary" --future --authority --issuer-loss --runtime --takeover --cpus 1`).
Both held-command regressions passed: request 6/grant 5 on controller
1/connection 3 returned status 17, possibly submitted, DMA not settled.

The first media-error test failed its harness assertion: it expected
INDETERMINATE rather than the established SCSI failure. The unchanged guest
reported `Err(Sense(Sense { key: 11, asc: 0, ascq: 6 })) outcome=10 dma_settled=true`.
The retry (`--media-error`, output `media-error-retry`) passed. The
NBD journal records modification before EIO for cookie 1, offset 1024,
length 512. One native CDB: `2a 00 00 00 00 02 00 00 01 00`.
The client returned zero completed bytes and sense 0x0b0006. The resulting
image SHA-256 was `29d247f046517e079754bc3df9c8ec097193121b4a6bc9412619039371829da7`;
every byte outside the one authorized sector matched the base. This covers
a device-reported failure on native BOT, not a malformed CSW or short OUT.

The first reconnect guest (`focus`) failed before QMP removal: issuing
FLUSH in the same client replaced its WRITE grant, so initial WRITE setup
returned Stale. The offline replacement-image mismatch was secondary.
The revised probe keeps each grant in its original independent recipient;
a third recipient observes the replacement without requesting another
grant on either mutation client's behalf.

## Reconnect evidence

Rebuilt ISO `rec2.iso`, SHA-256
`a82a6cd6bd3ec43f7455277e424d4680943cabe6300bd27736f50a6c46b2cc52`.
SeaBIOS/1 (`focus2/1cpu`) passed. On controller 1, generation 3, WRITE
grant 3 and FLUSH grant 5 completed requests 4 and 6. A genuine QMP
device_del and device_add attached a separate backing image, same port
and serial. The observer reported generation 6. Still in their original
recipients, grants 3 and 5 both returned Offline (3) prior to fresh
issuance. This is the existing device-identity rejection, not a denial
caused by replacing the caller's slot. Grants 9 and 11 then completed
requests 10 and 12 on connection 6. All four completions settled DMA.

```text
tag=0x9 data=2a 00 00 00 00 02 00 00 01 00
tag=0xa data=35 00 00 00 00 00 00 00 00 00
tag=0x7 data=2a 00 00 00 00 02 00 00 01 00
tag=0x8 data=35 00 00 00 00 00 00 00 00 00
```

These were the only mutation CDBs. After S5/exit 0, each entire resolved
image matched its own expected bytes. Original LBA 2 contained A5
(resolved SHA-256 as for the EIO test); replacement LBA 2 contained 5A
(SHA-256 `6dbebea1f50591ce176ab89e990ea6d129affeddc55f644410b845518cfb358d`).
The three raw bases were unchanged. All five subsequent cells passed the
same four-CDB, both-image, generation-change and S5/exit-zero checks.
Per-cell raw files are under `focus2/1cpu`, `sea/{2,4}cpu` and
`ovmf/{1,2,4}cpu`. All six started with controller 1/connection 3 and
reconnected on the same controller at connection 6.

```sh
python3 tools/test_hw_usb_06.py "$D/rec2.iso" "$D/focus2" --reconnect --future --authority --runtime --takeover --cpus 1
python3 tools/test_hw_usb_06.py "$D/rec2.iso" "$D/sea" --reconnect --future --authority --runtime --takeover --cpus 2 4
python3 tools/test_hw_usb_06.py "$D/rec2.iso" "$D/ovmf" --reconnect --future --authority --runtime --takeover --cpus 1 2 4 --firmware /usr/share/edk2/x64/OVMF.4m.fd
```

Changed files: this report, the feature-gated diagnostic in
`services/sunlightctl/src/usb_storage.rs`, `tools/test_hw_usb_06.py`
and `tools/usb_read_gate.py`. No production mount or physical ISO changes.
