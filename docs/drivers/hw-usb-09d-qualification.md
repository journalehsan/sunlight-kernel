# HW-USB-09D — authorization for future block operations

This qualification distinguishes an SM policy decision from a completed I/O.
There is no writable USB provider, write payload path, cache synchronization,
VFS publication, or durability guarantee.

## Trust boundary

The trusted harness creates three new local regular fixtures in a new run
directory. It owns QEMU, its private QMP stream, the block graph and every
attachment. A and B have separate disposable qcow2 overlays on explicitly
read-only bases. C is write protected. The boot device is the separate ISO.
No host block device is passed through. No filesystem or block lease can
attach to the direct USB owner via its copied IPC endpoint. This exclusion
depends on the qualified exclusive-controller configuration; it is not an
inventory or a lease lock for an arbitrary deployed machine.

The host places a fixed-size little-endian record in the QEMU fw_cfg file
`opt/sunlight/block-fixture`. In order, the words are version, assertions,
authorization generation, PCI BDF, root port, packed VID/PID, logical blocks,
block size, first permitted LBA, extent length, transfer limit, controller
generation, first and second approved connection generations and A's serial.
The host vouches for a disposable local backing, nonboot use, absence of
protected state, no filesystem owner, no incompatible lease, and an explicitly
writable overlay. Missing or extra assertion bits deny admission. Both the
epoch and A's 16-hex-digit USB serial are newly generated for each launch.
The serial corroborates the record; the guest cannot authenticate the backing
path, and the serial, geometry and payload are not provisioning credentials.
A malicious emulator or a dishonest attachment authority is outside this
boundary. Do not reuse this fixture policy for passthrough.

Only the opt-in image captures the boot record, once, after the audited Q35
TCG firmware handoff. The kernel transports the opaque words to the embedded
storage manager via BlockPeer operation 4. It does not choose media. Outside
this path SM gets no record. The original authenticated client → usbblk →
sm chain establishes the actual provider, caller, process incarnation and
address-space identity. The direct provider reports current port, generations,
descriptor identity, MODE SENSE write-protect status and READ CAPACITY.
SM checks the boot manifest, requires the administrative role and issues
INFO plus exactly one of WRITE or FLUSH. LIST remains INFO plus READ. ADMIN
is never issued by this profile. CAPABILITIES describes executable transport,
not a promise that a policy-authorized operation can run.

For A, the authorized extent is [2,6), at most 1024 bytes. CHECK precedes
admission. Foreign handles are Stale, disconnected devices Offline, missing
rights Denied, a protected device ReadOnly, and an invalid write extent
Invalid. A scoped WRITE or FLUSH returns TransportDisabled. Neither branch
queues a request. REVOKE changes the issuer table only. Existing active
revocation still returns Busy and no logical authorization transition releases
DMA. No replacement controller owner is admitted.

## Native results and integrity

Raw commands, boot records, serial output, topology, opcode streams and
closed-image hashes are in `target/hw-usb-09d/`. The first SeaBIOS run
(`first/1cpu`) **failed** the no-write requirement despite passing the guest
authorization probe and reaching S5. Before the native provider's commands,
QEMU recorded `tag=0x3e7 data=2a 00 00 00 00 00 00 00 01 00`: a WRITE(10)
to LBA zero. A's overlay allocated a 64 KiB cluster. All three base hashes
matched, but the overlay was modified. This failure is excluded. The corrected
harness boots with no USB storage device at all and attaches A only after
the Ring 3 endpoint is ready. It checks every traced CDB against an allowlist
and checks both closed overlays for allocated sectors.

In the corrected intermediate SeaBIOS run (`hot/1cpu`), 28 commands comprised
9 TEST UNIT READY, 5 INQUIRY, 5 MODE SENSE(6), 5 READ CAPACITY and 4 READ(10).
Both overlays were empty and shutdown reached S5. A, B and C base SHA-256:

| Fixture | Before and after |
|---|---|
| A | feb47c8a8a2c0fb94812b82a1993ed70767c03a51342cb7e077db407820ecffa |
| B | cd1f99318724cda2b6c9ae16409a80abdd5a584f7f8a1fa7a032e0dfca7fcb2e |
| C | 482513134c99a1099ba28ad693432c2d383a138f52ca8227df3736bf5c482c81 |

## Reproduction

The initial FAT regression could not bind its private QMP socket in the
sandbox. The permitted retry reached guest-controlled S5, fsck and exact
comparison on both closed images. The ordinary and incumbent-storage guests
also reached the desktop and shut down. These three regression cases use
the previously qualified ordinary/protected images; they do not exercise
09D authorization on the filesystem's leased parent. Historical hosted VFS
and display IPC failures in 08/09A remain unchanged.

The serial-bound image's first restart probe stopped and restarted SM, but
failed while polling discovery of SM directly from sunlightctl. SM registered
successfully; its private endpoint is not a client API. The corrected probe
checks issuer loss and fresh issuance through usbblk, then replays the old
handle in the same living client. The failed run is `final-first/1cpu`.
First hosted build of the new test also failed (inferred i32 connection);
the corrected tests passed: 179 IPC, 3 SM and 72 block library tests.

| Gate | Status | Evidence boundary |
|---|---|---|
| TRUSTED-MEDIUM-PROVISIONING | PASS | Host boot record via fw_cfg; only SM reads it; qualified TCG handoff required. |
| DISPOSABLE-FIXTURE-IDENTITY | PASS | Host-owned block graph plus connection, controller, serial, geometry and WP; no backing-path inference. |
| INDEPENDENT-WRITE-AUTHORIZATION | PASS | Authenticated admin → provider → SM. Rights 5, first 2, length 4, maximum 1024. |
| FLUSH-AUTHORIZATION | PASS | Distinct grant with rights 9; opposite operation denied for both grants. |
| NATIVE-PROVIDER-ENFORCEMENT | PASS | Production register IPC returns TransportDisabled only after live CHECK and scope validation. |
| UNAUTHORIZED-MEDIUM-REJECTION | PASS | B, same geometry and port, reports writable but receives no writable grant. |
| PROTECTED-MEDIA-REJECTION | PASS | C's MODE SENSE WP yields ReadOnly; manifest negatives cover boot, protected, filesystem and lease assertions. No attempt to publish or mutate an actual mounted FAT volume. |
| BLOCK-RANGE-ENFORCEMENT | PASS | LBA 2 admitted to disabled boundary, LBA 1 Invalid. Hosted bounds, overflow and transfer-size checks. |
| CROSS-PROCESS-REJECTION | PASS | Independent child presents parent's numeric handle; WRITE and READ return Stale. |
| AUTHORIZATION-REVOCATION | PASS | Subsequent operation denied; admitted DMA remains under its existing lifecycle. |
| DEVICE-RECONNECTION | PASS | Old handle Offline after removal; only designated new connection receives fresh grants. |
| ISSUER-FAIL-CLOSED | PASS | Issuer loss denies new authorization and operation; old endpoint incarnation cannot authorize after restart. |
| PRE-LOGIN-SERVICE-AUTHORIZATION | PASS | Independently supervised service verifies 512 actual bytes and cannot upgrade to writable. No writable service role granted. |
| WRITE-EXECUTION-DISABLED | PASS | Provider admission returns TransportDisabled; fixed runs audited from boot to shutdown. Initial firmware write is explicitly a failed configuration. |
| FLUSH-EXECUTION-DISABLED | PASS | Explicit authorized request rejected at disabled boundary; no synchronization opcode on fixed path. |
| STALE-COMPLETION-AFTER-SLOT-REUSE | NOT_RUN | Existing backend gate cannot inject a late event with an aliased TRB address. |
| NATIVE-FIRMWARE-CPU-MATRIX | PASS | Final image: stock SeaBIOS and OVMF, each at 1, 2 and 4 vCPUs. Six S5 exits; all 18 base hash comparisons passed. |
| FIXTURE-INTEGRITY | PARTIAL | All bases unchanged. First discarded overlay was written; corrected runs require both overlays to remain empty. |
| READ-ONLY-REGRESSION | PASS | Independent read issuance, child isolation, retained data, controlled reconnect and payload comparison; pre-login and interactive routes distinct. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict: zero; no-growth: zero new references. |
| HW-USB-10-READINESS | BLOCKED | Slot/ring/buffer retirement prerequisite below. Physical DMA NOT_RUN. |

Final ISO SHA-256: `b5cd9ac4fe4f477d0f3c5b995bd46e7215ff0777f73a5aa19abaf7839b95a253`.
The six runs are `sea1/1cpu`, `matrix-sea/{2,4}cpu`, and
`matrix-ovmf/{1,2,4}cpu`. Each recorded 28 CDBs and zero written overlay
sectors. All six closed-image hash files match the three hashes above. Each
used both USB HID devices, rejected B and C, revoked both types of grants,
retained the read result across removal, restarted SM and shut down.
In sea1, epoch 6607850298684604792, recipient (50,99,116) and provider
(9,56,36) scoped a WRITE on controller 1 / connection 8. The old local handle
9 was rejected and the same recipient obtained fresh handle 10 after SM
restart. Local handles distinguish the issuer incarnation even when the new
issuer starts its own generations at 1.

Focused 09C reruns on the serial-bound image (`final.iso`): `pair/1cpu`
passed active cancellation and removal, `lifecycle/4cpu` passed queued revoke,
recipient exit, Busy during active revoke and retained results after issuer
loss, and `fence/1cpu` passed timeout and controller quarantine. Each used
`--active pair|lifecycle|fence --runtime --takeover` with the SeaBIOS path
above, a read-only backend and a separately recorded closed hash. These are
additional runs, not revisions to the 09C repetition ledger.

Incarnation replacement is covered at the issuer table; forced native PID
reuse is NOT_RUN. Provider replacement and new owner generations are NOT_RUN:
the kernel intentionally retains the original controller grant. Epoch change
invalidates a grant in hosted policy tests; this boot mechanism is immutable,
so in-place native reprovisioning is NOT_RUN. There is no independent writable
transport test; disabled execution is checked at the real native boundary.

```sh
D=target/hw-usb-09d
SEA=/usr/share/qemu/bios-256k.bin
OVMF=target/hw-usb-08/ovmf-pkg/usr/share/edk2/x64/OVMF.4m.fd
SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_ACTIVE_TEST=1 SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 bash tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel "$D/qualified3.iso"
python3 tools/test_hw_usb_06.py "$D/qualified3.iso" "$D/replicate-sea" --future --authority --issuer-loss --runtime --takeover --cpus 1 2 4 --firmware "$SEA"
python3 tools/test_hw_usb_06.py "$D/qualified3.iso" "$D/replicate-ovmf" --future --authority --issuer-loss --runtime --takeover --cpus 1 2 4 --firmware "$OVMF"
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-ipc -p sunlight-sm -p sunlight-block --lib
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
```

09D changed `ipc/src/{block_grant,usb_storage}.rs`, `kernel/build.rs`,
`kernel/src/{main,usb_storage,usb_boot_record,arch/x86_64/syscall}.rs`,
`services/sunlight-sm/src/{block,bin/block-probe}.rs`,
`services/sunlight-usb-mouse/src/{storage_ipc,usb_mouse,usb_mouse/storage}.rs`,
`sunlight-block/src/usb_msc.rs`, `services/sunlightctl/src/usb_storage.rs`,
`tools/test_hw_usb_06.py` and this report. Other dirty work predates 09D.

## Safety prerequisite before HW-USB-10

09C qualified real outstanding transfers, 29 cancellations and 27 removals,
with four failed removals excluded. Its original 09A stall remains unexplained.
The external NBD gate controls a data reply, not arbitrary controller events.
A post-reuse stale transfer event can have the same slot, endpoint and TRB
address as a current request. Replaying a software generation number in a
host test would not establish that hardware carries such a discriminator.
Native injection after reuse and physical DMA settlement are NOT_RUN. Before
enabling a write payload, prove that the old TD cannot complete or DMA after
reuse, or prevent reuse of its ring and buffer until that proof exists.
Controller fencing alone does not prove page retirement.
