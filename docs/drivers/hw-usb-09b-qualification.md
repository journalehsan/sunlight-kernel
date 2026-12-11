# HW-USB-09B — independently authorized diagnostic block reads

The existing storage manager, `sunlight-sm`, issues read-only grants. An
independently supervised process read and verified 512 bytes from the USB
fixture before the harness entered any credentials. The same embedded probe,
launched without the authorized identity/profile, received Denied.

## Authority and production boundary

SunlightD already starts SM with the kernel's embedded STORAGE_MANAGER
identity. SM owns storage access policy and already waits for IPC. Deviced's
driver records include caller-supplied metadata; those records cannot attest
the caller. SunlightD handles supervision. SessionD, UAC and the Account
broker supply existing interactive identity; the VFS block lease conveys
attachment authority and is not appropriate for a copied diagnostic read.
Neither probe receives a VFS capability. No new resident service is required.

The route is client → authenticated `usbblk` SEND endpoint → SM's `sm`
endpoint. LIST relays ISSUE; every subsequent INFO, capability query, READ,
WRITE or FLUSH goes through CHECK, and REVOKE_GRANT relays REVOKE. The client
never receives SM's protected-file endpoint. Native syscall 193 resolves the
endpoint owner using the capability broker and returns PID, foreground
incarnation and address-space generation. At SM it resolves the actual
pending calls on both legs, checking each reply target's endpoint, call
generation and requester incarnation. The provider must own the original
direct hardware grant. Credentials are never accepted from message words.

SM admits either a live UID-zero Account session or the exact embedded
block-probe launched by the trusted service manager with the block-read
capability. SM selects the scope: information and reads in [0,8), limited
by real geometry, 4096 bytes, one pending or retained request per client,
four grant slots and four provider slots. The block contract uses a provider
device key, connection generation and controller generation; only the USB
adapter maps the key to a port. AHCI, NVMe and VirtIO adapters are NOT_RUN.
Grant generations increase without reuse during an issuer incarnation; a
local handle binds that generation to the exact SM endpoint/identity,
recipient, provider and device. Repeating LIST for the same live grant is
idempotent. An exhausted table rejects admission unless a dead entry can
be reclaimed. SM restart starts with an empty table.

SM serializes CHECK and revocation. The successful CHECK authorizes one
admission; a subsequent authority loss does not withdraw that accepted
operation. The provider serializes admission and submission, disallows new
block operations while dispatching, checks recipient liveness before dispatch
and rechecks the device at storage_read. Revocation prevents subsequent
admissions. It never frees a DMA mapping. STATUS, CHUNK, late CANCEL and
RELEASE remain bound to the original caller and request, independently of
the grant. READ/WRITE/FLUSH have no writable transport fallback.

## Results

| Gate | Status | Evidence boundary |
|---|---|---|
| BLOCK-AUTHORITY-SELECTION | PASS | Existing supervised storage manager; unchanged service count outside the qualification profile. |
| INDEPENDENT-GRANT-ISSUANCE | PASS | SM issued generations over native IPC for both roles. |
| AUTHENTICATED-ISSUER-IDENTITY | PASS | USB resolves SM's SEND token to the embedded owner and pins its incarnation and VM identity. |
| INTERACTIVE-CLIENT-AUTHORIZATION | PASS | Actual root login, independent sunlightctl child and verified fixture data. |
| SYSTEM-SERVICE-AUTHORIZATION | PASS | Supervised positive and unprivileged negative probes before login. |
| PRE-LOGIN-SERVICE-READ | PASS | All 512 bytes compared at the client after register-IPC chunk delivery. |
| NATIVE-PROVIDER-ENFORCEMENT | PASS | CHECK at the production provider before admission; no provider-only LIST mint path. |
| BLOCK-RANGE-ENFORCEMENT | PASS | LBA 8 denied on an 8192-block device; hosted overflow and size checks. |
| CROSS-PROCESS-GRANT-REJECTION | PASS | Child presented its living parent's numeric handle and received Stale. |
| GRANT-REVOCATION | PASS | Explicit release of authority followed by denied read on the same handle. |
| RECIPIENT-EXIT | PASS | Reuse rejected by a new process after the original owner exited. PID reuse/incarnation replacement tested in the table, not forced in the guest. |
| ISSUER-FAILURE | PASS | Separate stock one-CPU run: SM PID 26 stopped and reaped, a new read denied, restarted SM PID 49 issued a fresh grant, verified 512 bytes and S5. Loss during active DMA and presentation of a still-held old grant after restart NOT_RUN. |
| DEVICE-GENERATION-INVALIDATION | PASS | QMP detach after completion, old grant stale at reconnect, new grant read successfully. |
| READ-ONLY-ENFORCEMENT | PASS | Native WRITE returned ReadOnly and FLUSH Unsupported. Independent write, flush and admin rights cannot be used. |
| RETAINED-RESULT-REGRESSION | PASS | Two copies of the original 1024 bytes after detach; late cancel unchanged and release stale. |
| NATIVE-FIRMWARE-CPU-MATRIX | PASS | Final image passed all six cells, including mouse, keyboard, post-removal result retention and S5. |
| FIXTURE-INTEGRITY | PASS | Read-only backend; closed fixture hashes below. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict: zero references. No growth: zero new references. |
| IDLE-RESOURCE-USAGE | PARTIAL | Existing provider CPU sampler, fixed table sizes; no separate idle SM CPU or queue high-water instrumentation. |
| IN-FLIGHT-LIFECYCLE-QUALIFICATION | BLOCKED | Zero qualified in-flight cancellation/removal repetitions; repeated cancellation of retained Cancelled NOT_RUN. |
| WRITABLE-STORAGE | BLOCKED | No disposable-medium authorization, write CDB or durable flush. |

## Reproduction and failures

Evidence is under `target/hw-usb-09b/`; each cell records command.json,
topology.json, serial.log and media-hashes.json. Stock SeaBIOS SHA-256
b7dea28b1ab93d43f427232f5f6ab07c828fd97765d9b1daaf1b1712b39946e2;
archived OVMF 2a489a243844bc210f46c6d2093766830a97763ee1456ef83f8b3ae033f41f4c.
Expected fixture before and after:
feb47c8a8a2c0fb94812b82a1993ed70767c03a51342cb7e077db407820ecffa.

~~~sh
D=target/hw-usb-09b
export PATH="$PWD/target/hw-usb-08/qemu/usr/bin:$PATH"
SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 bash tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel "$D/qualified.iso"
python3 tools/test_hw_usb_06.py "$D/qualified.iso" "$D/qualified-sea" --runtime --authority --takeover --cpus 1 2 4 --firmware /usr/share/qemu/bios-256k.bin
python3 tools/test_hw_usb_06.py "$D/qualified.iso" "$D/qualified-ovmf" --runtime --authority --takeover --cpus 1 2 4 --firmware target/hw-usb-08/ovmf-pkg/usr/share/edk2/x64/OVMF.4m.fd
python3 tools/test_hw_usb_06.py "$D/qualified.iso" "$D/issuer-loss" --runtime --authority --issuer-loss --takeover --cpus 1 --firmware /usr/share/qemu/bios-256k.bin
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-ipc -p sunlight-sm --lib
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
~~~

First SeaBIOS caller: recipient (35,82,88), provider (9,56,36), SM PID 26,
grant generation 1, device key 3, connection 3, controller 1. Interactive
recipient (42,91,100) received generation 2. Retention client (45,94,106)
received generation 3, then generation 4 for connection 6. First six
guests reached S5 but the harness attempted a QMP key release after poweroff:
Broken pipe, recorded FAIL. The retry only sends the return key down and
requires QEMU exit zero and the S5 marker. First hosted test build failed
on an inferred i32 fixture index; with explicit u64, 179 IPC and two SM
tests passed. Initial image build inspection also found existing service
artifacts could be reused; the build now rebuilds the authority, client and
supervisor before packaging.

First-image provider idle samples (CPU ns / guest wall ms): SeaBIOS 1/2/4
11312130/2070, 38297157/2040, 270040380/2010; OVMF 1/2/4
35109709/2010, 182115691/2020, 302907961/2020. Concurrent host builds
and guests preclude a paired performance claim.

Final ISO SHA-256: 19fc672bf3c86b6e1692696ca27d8c5524e662e6eb1ede5ba3041a254778d413.
The intermediate sea-final/4cpu guest received the command as `usb ree 3`
and returned usage; the missing rejection assertion was a FAIL. That log is
retained. On the final image, qualified-sea and qualified-ovmf each passed
at 1, 2 and 4 vCPUs. All six closed fixture images independently hashed to
the expected value above and matched their recorded before/after hashes.
Issuer-loss also passed. Final provider CPU ns / wall ms:

| Firmware | 1 vCPU | 2 vCPUs | 4 vCPUs |
|---|---:|---:|---:|
| SeaBIOS | 22400832/2040 | 42630326/2040 | 133949243/2050 |
| OVMF | 13976008/2000 | 53740058/2000 | 168901545/2010 |

Changed for 09B: ipc/src/{lib.rs,block_grant.rs,usb_storage.rs},
kernel/{build.rs,src/main.rs,src/process/spawn.rs,src/arch/x86_64/syscall.rs},
services/sunlight-sm/src/{main.rs,lib.rs,block.rs,bin/block-probe.rs},
services/sunlightd/src/main.rs, services/sunlight-usb-mouse/src/storage_ipc.rs,
services/sunlightctl/src/usb_storage.rs, tools/test_hw_usb_06.py, this report
and docs/architecture/ownership-boundaries.md.

HW-USB-09A remains PARTIAL. Its held-transfer QEMU stall establishes neither
a production driver defect nor verified DMA settlement. Provider replacement,
new controller ownership and active-transfer revocation were not exercised.
The incumbent path and protected FAT were not modified. The historical
hosted VFS and display IPC failures remain recorded in HW-USB-08.
