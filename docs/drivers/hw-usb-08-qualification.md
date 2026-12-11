# HW-USB-08 qualification — PARTIAL

An independent client can read a throttled USB disk while the same Ring 3
controller owner delivers genuine mouse and keyboard input. This is a
read-path result. No media write path was enabled or exercised. The previous
[HW-USB-07 report](hw-usb-07-qualification.md), ISOs, serial logs and failures
remain separate from the [new evidence](../../target/hw-usb-08/).

| Milestone | Status | Evidence boundary |
|---|---|---|
| USB-HID-LATENCY-BASELINE | PARTIAL | Measured report observation to input-route acknowledgment; hardware arrival time, complete loss accounting and queue high-water marks unavailable. |
| USB-NONBLOCKING-HID-PUBLICATION | PASS | Stock SeaBIOS 1 CPU: TTY mouse reply and keyboard snapshot ACK during the same outstanding storage data TD. |
| USB-SLOW-STORAGE-RESPONSIVENESS | PARTIAL | Delayed reads tested. Delayed writes, native endpoint stalls and command-failure injection unqualified. |
| USB-IDLE-CPU | PARTIAL | Owner CPU samples below; conditions differed. |
| USB-BLOCK-DEVICE-CONTRACT | PARTIAL | Explicit per-grant access, generations and transfer limit; authenticated copied reads. No asynchronous removal subscription or writable data staging. |
| USB-SERVICE-CAPABILITY-AUTHORIZATION | BLOCKED | No independent device-scoped grant issuer for system services. Authentication still requires a live UID 0 account session. |
| USB-WRITE-AUTHORIZATION | BLOCKED | No authenticated binding between a writable grant, the exact disposable medium and storage ownership. |
| USB-SCSI-WRITE | BLOCKED | No write CDB admitted by the Ring 3 owner. |
| USB-CACHE-FLUSH | BLOCKED | Capability discovery advertises no barrier; FLUSH cannot report durable success. |
| USB-WRITE-DATA-INTEGRITY | NOT_RUN | No changed-region claim. |
| USB-WRITE-PERSISTENCE | NOT_RUN | No reboot persistence claim. |
| USB-UNCERTAIN-WRITE-HANDLING | NOT_RUN | No submitted writes or retries. |
| USB-MIXED-RUNTIME-STRESS | NOT_RUN | HW-USB-07's 100 verified reads do not count as mixed transactions. |
| USB-CONCURRENT-HID-STORAGE | PASS | Isolated acknowledged reports in the delayed read window. Pending-write input and lossless delivery under prolonged backpressure remain open. |
| USB-STANDARD-FIRMWARE-REGRESSION | PARTIAL | Takeover exercised using the exact stock and archived OVMF firmware. The ensuing client lifecycle matrix has failed cells. |
| USB-RESOURCE-LIFECYCLE | PARTIAL | Cancellation, removal, reconnect, one owner and one DMA grant on the successful runtime path; memory growth and full DMA settlement not established. |
| USB-CONTROLLER-FENCING | PASS | Fresh clean-controller runtime deadlines at 1, 2 and 4 vCPUs; timeout, detached input, a single DMA grant and no later successful read. |
| USB-REPLACEMENT-OWNER | BLOCKED | Terminal grant and retained backing; no new owner admitted. |
| PROTECTED-FAT-SMOKE | PASS | Fresh fixtures, archived protected ELF, prior strict shutdown/lease checks, two fsck and byte comparisons. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict and no-growth audits both returned zero. |
| HOSTED-VFS-BASELINE-FAILURE | FAIL | Isolated hosted test reproduced the None unwrap at file_channel.rs:108. |
| PHYSICAL-DIAGNOSTIC-ISO | PARTIAL | BIOS/UEFI image built with ordinary physical ownership, both input capture sources, no capture mirror. Qualified firmware takeover is specific to Q35 TCG. |
| T440P-QUALIFICATION | NOT_RUN | No physical trace. |
| PRODESK-QUALIFICATION | NOT_RUN | No physical trace. |

## Blocking boundary and measurement

Before the change, the service called Server::run_next before polling HID.
BOT synchronously submits the CBW, data TD and CSW. While waiting, pop_event
matches an interrupt completion by slot, endpoint and TRB and retains it in
Device::completion. One interrupt TD is outstanding per endpoint. The bulk
wait accepted IPC cancellation but could not call poll_once to parse that HID
report or rearm the endpoint. Only after storage_read returned did the outer
loop construct a pointer event or queue a decoded keyboard snapshot. TTY
authenticates and merges pointer button state before display routing; the
keyboard service acknowledges its authenticated snapshot before presenting
key transitions to TTY. A keyboard ACK does not prove compositor presentation.

The new runtime bulk wait services only successful independent HID completions
on present ports. The storage TD and BOT command remain outstanding; no second
BOT command, reset, slot management or LED control transfer runs inside this
dispatch. Errors and enumeration remain with ordinary polling. The bounded
keyboard queue holds 64 snapshots. A pending mouse button retry prevents
consuming another mouse report. The existing timed storage IPC receive parks
the owner between empty checks; no new worker was introduced. Router calls
are synchronous and can themselves delay other work. Removal during a failed
button delivery and prolonged router backpressure are not qualified.

On one vCPU the five isolated baseline samples were 60–120 ms. After repair,
six samples rounded to zero. Both use the same diagnostic log points and
10 ms guest clock, not a hardware timestamp. Percentiles use nearest rank;
median uses the central sample(s).

| 1 vCPU, delayed reads | n | Min | Median | P95 | P99 | Max | ACK inside data TD |
|---|---:|---:|---:|---:|---:|---:|---:|
| Baseline (ms) | 5 | 60 | 110 | 120 | 120 | 120 | 0 |
| Repaired (ms) | 6 | 0 | 0 | 0 | 0 | 0 | 6 |

At guest time 88320 ms TTY replied to motion dx=21 and the keyboard service
acknowledged its snapshot. A second keyboard ACK followed at 88350 ms. The
1024-byte TD completed at 88450 ms. This establishes publication order even
at coarse clock resolution. The matching baseline transfer observed both
devices at 76360 ms and received both replies only at 76480 ms, after bulk
completion. Neither log records a complete global queue depth or count of
reports coalesced by hardware. A successful pointer IPC reply proves router
receipt, not necessarily successful downstream rendering. The archived
stock-4-retry compositor showed ordered down/up at 6090/6710 ms after HID
decoding at 5480/6150 ms: presentation can independently be slow.

Baseline idle: 10,577,630 ns charged across 2000 ms. Repaired first cell:
758,911,281 ns across 7630 ms, during overlapping host build activity.
This is a worse observed ratio; these are not isolated paired performance
measurements. The eight 1024-byte reads took 1670 ms in the repaired cell
(4.79 KiB/s including client overhead, backend limited to four reads/s).
Per-command time and returned lengths are in serial.log. No independent
active CPU, IPC-only round trip, write throughput or memory-growth estimate.

## Contract and remaining safety boundary

The wire extension preserves LIST/INFO/READ/STATUS/CHUNK/CANCEL/RELEASE.
CAPABILITIES takes the opaque grant and returns rights, controller generation,
connection generation and max bytes. WRITE takes grant, LBA and count but
on a live idle read grant always returns ReadOnly; FLUSH returns Unsupported.
There is no write payload path. Rights describe the grant, not a SCSI mode
page. Device disappearance is reported on use, not via subscription. The
process incarnation and VM identity, one request per client, four slots,
4096-byte bound and checked LBA range remain in effect.

sunlight-block::contract already models geometry, uncertainty and flush
semantics; VFS block leases have different ownership and attachment semantics.
Neither a nameserver SEND token, root login, matching USB IDs nor a port
number proves disposable-media write authority. The existing Disk transport
used by the incumbent is not an authorization mechanism. Native endpoint
stall recovery, write protection, partial data-out settlement, durability and
read/write ordering remain unqualified. No kernel USB storage, VFS route or
reclamation guard changed. Live handoff, mounted filesystem withdrawal,
full MMIO revocation, platform DMA settlement, UAS and Synaptics repair remain
deferred.

## Reproduction and artifacts

Base revision 6162bde1d. Used the cached Arch qemu-system-x86 11.1.3-1
executable (system default is 11.1.4), stock SeaBIOS 1.17.0 SHA-256
b7dea28b1ab93d43f427232f5f6ab07c828fd97765d9b1daaf1b1712b39946e2,
Q35 TCG, 1536 MiB, no i8042, SATA CD bootstrap, qemu-xhci 00:04.0,
USB2 mouse/keyboard/storage on ports 1/2/3. Installed OVMF SHA-256
8985ccc0468b62b941acc9162a9088f28b9d5679fffb6c4f31e828d6442b0476
is not HW-USB-07's edk2-ovmf 202608-1. Do not assume equivalent settlement.
Each guest directory records command.json, topology, serial and media hashes.

~~~sh
export PATH="$PWD/target/hw-usb-08/qemu/usr/bin:$PATH"
SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 bash tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel target/hw-usb-08/router.iso
python3 tools/test_hw_usb_06.py target/hw-usb-08/router.iso target/hw-usb-08/router --runtime --takeover --cpus 1 2 4 --firmware /usr/share/qemu/bios-256k.bin
python3 tools/usb_hid_latency.py target/hw-usb-08/baseline-retry/1cpu/serial.log
python3 tools/usb_hid_latency.py target/hw-usb-08/router/1cpu/serial.log --require-overlap
python3 tools/test_hw_usb_06.py target/hw-usb-08/router.iso target/hw-usb-08/fence --runtime --timeout --cpus 1 2 4 --firmware target/hw-usb-06/seabios-rel-1.17.0/out/bios.bin
python3 tools/test_vfs_protected_boot_poweroff.py target/hw-usb-07/protected-fat.elf target/hw-usb-08/protected-fat-retry
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-usb-mouse -p sunlight-block --lib
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-vfs-server --lib boot_root_seed_precedes_registration_and_writable_service_publication
~~~

Both one-CPU media checks matched the expected read-only fixture SHA-256
feb47c8a8a2c0fb94812b82a1993ed70767c03a51342cb7e077db407820ecffa.
Protected FAT boot and second images matched their own newly generated
originals (6f6ac371b8c8c0694cdd920fceeb431271e768807e11dfa1ba6d930a5cbcb6d2
and 3818e21fee1e86a5d760b16e4d6cae299302aacd4e940cd7d43998957f9c28f0).
14 hosted USB and 72 block tests passed. The first FAT launch failed to bind
its private QMP socket; only the retry executed the guest. Historical VFS
and desktop reactivation failures are preserved.

The physical ISO is target/hw-usb-08/physical.iso, SHA-256
9b296333367bf629af7834a4c8fe2c4b5797d8dc8f28d93c8e1a4f84aeca9e99.
See images.sha256 for the full image inventory. Build with
SUNLIGHT_INPUT_DIAGNOSTICS=1 alone and SUNLIGHT_INPUT_CAPTURE=both during
ISO packaging. No QEMU firmware-preparation opt-in on physical hardware:
physical DMA drainage has no qualified proof. Capture the initial firmware
snapshot; a snapshot alone does not prove exclusive Ring 3 admission.

On T440p record port, firmware/boot mode and the marks around cold-attached
mouse, post-graphical-login attachment without motion, unwanted selection,
motion and button edges. Repeat on each port with USB keyboard alongside
PS/2. With USB mouse disconnected capture Synaptics mechanical clicks and
TrackPoint separately. On ProDesk attempt USB-only graphical and TTY login,
pointer buttons/motion, shortcuts and Ctrl+F1/F2. Read-only disk inspection
requires independently verified ownership. Record any exact denial and stop.
Use Ctrl+Alt+F9 to mark, F10 with the same modifiers to freeze and F8 to view;
capture every page and drop counts. Neither machine has been tested.

Changed paths: ipc/src/usb_storage.rs; services/sunlightctl/src/usb_storage.rs;
services/sunlight-usb-mouse/src/{main.rs,storage_ipc.rs,usb_mouse.rs,
usb_mouse/storage.rs}; tools/test_hw_usb_06.py; tools/usb_hid_latency.py; this report.

Fresh ordinary Q35 boot and S5 passed diskless and with incumbent USB storage
at 1, 2 and 4 vCPUs. Mixed USB/PS/2 keyboard input passed at all three.
The physical image's manual framebuffer viewer passed in QEMU. An initial
coexistence harness run on the physical ISO expected serial-mirrored report
markers despite the physical image disabling that mirror. Repackaging the
same ELF with USB serial capture passed coexistence at all three CPU counts.
The original runs are retained in mixed/; retries are in coexist-serial/.
The fresh stock information query returned controller generation 1, device
generation 3, read_only=true, flush_supported=false and max_bytes=4096.

The stock runtime client sequence passed at 1 and 2 vCPUs. At 4 vCPUs
device removal was observed and the client returned error=Offline, but the
data TD had already completed. The expected status=Offline for an in-flight
transfer was absent. This is a failed lifecycle cell, even though its earlier
HID latency gate passed. A completed TD, cancellation acknowledgment and
durable medium update cannot be treated as equivalent outcomes for writes.
The 2-CPU and 4-CPU idle samples charged 52,543,345 and 213,145,045 ns over
2000 ms each.

For the OVMF rerun, the archived Arch 202608-1 package supplied an image
matching the original SHA-256 exactly
(2a489a243844bc210f46c6d2093766830a97763ee1456ef83f8b3ae033f41f4c).
At 1 CPU, firmware settlement and reads succeeded but cancellation lost the
race with command completion and returned Stale. Keep the failed assertion.
The per-CPU outcome logs are ovmf.log and router-run.log.

| Firmware, CPUs | Samples | During same completed TD | Min / median / P95 / P99 / max (ms) |
|---|---:|---:|---|
| Stock, 2 | 6 | 6 | 0 / 0 / 0 / 0 / 0 |
| Stock, 4 | 3 | 3 | 0 / 0 / 10 / 10 / 10 |
| OVMF, 1 | 0 | 0 | No distribution: client suite stopped before HID injection |
| OVMF, 2 | 6 | 6 | 0 / 0 / 50 / 50 / 50 |
| OVMF, 4 | 6 | 6 | 0 / 0 / 10 / 10 / 10 |

OVMF at 2 and 4 CPUs passed the full runtime read sequence including removal,
reattachment, readback and S5. All six stock/OVMF fixture hashes (including
the two failed lifecycle cells) matched the expected read-only hash. The
additional stock 1-CPU run with `--publication` passed capability discovery,
both route acknowledgments during storage, reconnect and S5. Its matched
samples are in publication/1cpu/publication.json. No write was issued.
