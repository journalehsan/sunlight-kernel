# HW-USB-11C-4F-3 — Milestone 3 native qualification

2026-12-16 · 4645bf4c8 plus the incoming working tree

**Milestone 3 remains blocked.** Both firmware paths refused the tested
effects. Both also lost ordinary read access late in the longer run.
Clean shutdown and unchanged media do not clear that failure.

This continues [4F](hw-usb-11c-4f-qualification.md) under the
[existing enforcement decisions](hw-usb-11c-4f-enforcement-architecture.md).
Observation stays closed. No permission issuance, consent UI, formatting,
writable admission change, transport write or M4 implementation. The only
persistent source-tree addition is this report.

## Native setup

Local evidence under `target/4f3/` includes build scripts and logs, temporary
clients, QMP drivers, per-guest commands, input, serial logs, frames, SCSI
traces, exit status, images and audit output. These are local artifacts.
The primary pair is `sea3` and `ovmf3`. QEMU 11.1.4 Q35 TCG, two vCPUs,
1536 MiB each, i8042 off, xHCI 00:04.0, USB mouse and keyboard on ports 1
and 2. SeaBIOS default and OVMF with separate fresh vars copies using the
[previously qualified firmware pair](hw-usb-11b-2b-3b-3-qualification.md).
The ISO SHA-256 was
`7ae53a16810276bec0478417f7942d58549965d050cc44f5900fe065970c90a2`.

The offline debug kernel enabled SUNLIGHT_USB_DIRECT_QEMU,
SUNLIGHT_USB_FIRMWARE_QEMU, SUNLIGHT_USB_RUNTIME, SUNLIGHT_USB_VFS_READ,
SUNLIGHT_INPUT_DIAGNOSTICS and SUNLIGHT_USB_PROVISION. USB input capture
was enabled in the ISO. Preflight, contender, write-test, writable FAT
and application observation were off. No internal attachment write or
flush scopes were requested by the VFS profile. Ordinary read leases and
boot diagnostic reads remained in place.

The old 64 MiB seed was absent. The small Python audit image failed
read-only inspection and was excluded. After a GitHub tree lookup returned
403, the [preformatted rust-fatfs test image](https://github.com/rafalh/rust-fatfs/blob/master/resources/fat32.img)
was retrieved directly and checked before use. Each guest got a new
disposable copy with mode 0444, both QEMU nodes read-only, a random USB
serial and a matching 15-word fw_cfg fixture record for port 3,
68,000 × 512 bytes, connections 3 and 4. Assertions, write authorization
and writable range were zero. Hotplug followed runtime endpoint readiness.
Both connections reported `wp=Some(true)`. No physical media or host mount.

## NATIVE-ENFORCEMENT — PASS for sampled read-only routes

[Native staging](../../services/vfs_server/src/directory/attachment/native.rs)
restricts the bound FAT adapter before publication. The existing read-only
check can reject first. These runs cannot distinguish its refusal from
the additional backstop on a writable-capable backend. Retain the
[hosted 4F evidence](hw-usb-11c-4f-qualification.md#evidence-by-route)
for that distinction. No change to services, kernel routing or checks.

* A temporary Rust branch in the native cat client used sunlight-libc.
  Root queried /mnt, checked ReadOnly and all three zero masks and opened
  short.txt WRONLY, RDWR and append. Each duplicate survived original
  close. Writes failed at zero, on append and at EOF. The checked offsets
  remained 0 and 14. RDWR read the expected 14 bytes. Truncate on open,
  missing create, mkdir, rename and unlink failed. Each full invocation
  also saved eight local bytes, overwrote with three and reopened both
  versions exactly. Four successful invocations per primary guest.
* A temporary static musl client in the hello-linux slot was classified
  as Linux. It checked RDWR readback, failed EOF write, unchanged cursor,
  seek, refused writev, pwrite, ftruncate, truncate on open, mkdir,
  exclusive create, unlink and rename. Both launches per guest exited 0.
  See `probe.rs`, `probe.c`, `run3.py` and the guest input files.
* Separate shell mkdir returned 1 with VFS errno 30. Inbound cp displayed
  Permission denied with the same service error. The clients checked
  failure, not a uniform per-syscall errno. No native non-root matrix,
  direct raw-provider coverage, writable mmap upgrade or deferred work
  proof is inferred.

## APPLICATION-COMPATIBILITY — FAIL

Initial cat returned `Rust is cool!` plus newline. Files showed two
directories, long.txt, short.txt and Read-only volume in /mnt on both
launches on both firmwares (files.ppm and restart.ppm). After reconnect,
cp to /tmp/out exited 0 and cat reproduced the same bytes. Reverse cp
to /mnt/copy failed on creation as expected.

The next cat on the still-mounted source reported a read error on
SeaBIOS (serial line 7509) and open failure on OVMF (7432).
Further correctly typed opens failed. SeaBIOS storagectl mounts returned
-5 twice (7931, 8297). A mistyped OVMF /mnt/shot.txt is excluded.
A later mkdir failed on both, without a new confirmed errno 30. The
failures coincided with other host work. Cause and baseline incidence
are undetermined. Successful USB terminal outcomes alone do not prove
client delivery.

A shorter repeat on fresh copies (sea4, ovmf4, repeat.py) used the same
ISO without a concurrent build. It retained live-handle removal, reconnect,
explicit remount, native and Helios checks, both copy directions and the
post-refusal cat. It omitted the desktop and lock cycles. Both guests
returned the correct text again, listed the replacement mount, passed
the native probe once more and settled before S5. This did not reproduce
the late failure or isolate its cause. Both longer attempts still count.

## LIFECYCLE-CONSISTENCY — PARTIAL

On both guests a separate native process held an open file through
Ctrl+F2, Super+L, password unlock and Ctrl+F1. Six spaced checks per
guest refused mkdir and read one byte successfully. At least one errno
30 and live read fell between lock presenter readiness and exit in
each log. See sea3 lines 3248–3627 and ovmf3 lines 3251–3630,
locked.ppm, unlocked.ppm and returned.ppm. The presenter exited 143.
Visible unlock does not establish a sessiond completion acknowledgement.
Existing reads remained usable. No session-dependent allow was introduced.

Hosted Account restart, participant exit, suspension, logout, expiration,
stale delivery and missing authority tests passed. The libc old-peer and
replay test returned unavailable. IPC model checks covered lost proof,
replacement and retirement. A missing volume, a failed inventory call
and an unavailable authority are distinct. Live Account or sessiond
outage, logout with a pending effect, lost notifications and total
ordering across owners remain unproved.

## RESOURCE-SETTLEMENT — PASS for sampled closure, removal and shutdown

* Native PIDs 45 and 47 exited 0 and were reaped around Helios PID 46.
  The first holder closed and exited 0. Ctrl+W closed Files PID 51,
  followed by a fresh PID 53. Both were reaped with exit 143 on each
  guest. Each rediscovered publication 9223372041149743107 on source 1.
  A subsequent native pass still saw zero masks. This establishes process
  cleanup and rediscovery, without claiming graceful Files exit code 0.
* A second holder read before QMP unplug. Connection 3 disappeared with
  one handle. The stale read failed, close succeeded, lease 1 was revoked
  and released, and withdrawal reported zero handles (sea3 5012–5029,
  ovmf3 5017–5034). Inventory was empty and a fresh open failed.
  Reattachment of the same protected bytes produced source 2, connection
  4 and no mount. Explicit mount produced 9223372041149743115 on lease 2.
  Both probes passed again.
* Shutdown began with zero descriptions and refs, parent 1 vacant and
  parent 2 active. VFS revoked, synchronized and released lease 2.
  Both parents ended Vacant with no pending blocks, transport, flush,
  retained data, retained DMA or unresolved state. Settlement preceded
  guest S5 (sea3 8687–8693, ovmf3 8586–8591). Both QEMU exits were 0.
  Initial shutdown keystrokes did not complete. Retrying shutdown
  produced a host key-release broken pipe at exit on each guest.
* The longer runs paired 198/198 and 191/191 accepted read IDs with
  terminal outcome 0 respectively. Final lease inventories complement
  these counts. There is no per-request release receipt in this trace.
  No mutation was accepted. No acceptance-first race or original
  mutation outcome can be qualified from these refusals.

## MEDIA-INTEGRITY — PASS

After each QEMU process exited, the host independently compared the
full image, recursive mtools listing and SHA-256 of all four file payloads
against the seed. Every copy and the seed passed `fsck.fat -vn` with
exit 0, 9 files and 36/66,922 clusters. All pre/post whole-image hashes
matched `fc4867fa2b1aa2e9e9c4bb60f3793a19a456cdf0b55af88fec6765f3d7e07faa`.
See audit.py, audit-all, verify.py and verify.log. SCSI traces contained
only TEST UNIT READY, INQUIRY, MODE SENSE(6), READ CAPACITY(10) and
READ(10). The table counts reads, including boot diagnostics. Every
accepted ID appeared exactly once with terminal outcome zero.

| Closed copies | SeaBIOS reads | OVMF reads | Settlement |
|---|---:|---:|---|
| ovmf (initial) | — | 0 | Never attached, no S5 |
| sea, ovmf2 | 15 | 15 | S5, QEMU 0 |
| sea3, ovmf3 | 198 | 191 | Two leases released per guest, S5, QEMU 0 |
| sea4, ovmf4 | 133 | 133 | Two leases released per guest, S5, QEMU 0 |

## ORDINARY-FILESYSTEM-PERFORMANCE — MEASURED, hosted

There was no recorded pre-4F timing. Reconstructed the previous
qualified filesystem adapter from `4645bf4c8:sunlight-fs/src/vfs.rs`
(blob prefix 4a328f8c2) in an isolated copy of the incoming tree.
The 4F diff in that file consists of the mutation restriction. All
other FS sources were identical between measurement copies. Both
omitted the new test requiring the added method and used the same
benchmark. This compares the adapter with the pre-enforcement code,
without claiming a recovered full prior OS build.

Release x86_64-unknown-linux-gnu, pinned to CPU 6. Twenty pairs with
alternating first build, 500 warmup iterations followed by 10,000 timed
iterations per backend per process. Each iteration opened, wrote 128
bytes, closed, statted, reopened, checked all bytes and closed.
Tmpfs used create/truncate beneath the root. Ordinary in-memory FAT
overwrote an existing file via plain open with a two-block cache.
One root handle remained after each batch. No USB media, QEMU or build
jobs in the final series. Values are median ns/iteration with quartiles.

| Backend | Previous | 4F | Median change |
|---|---:|---:|---:|
| Tmpfs | 2,079 (1,993–2,176) | 2,036 (1,978–2,150) | −2.07% |
| Ordinary FAT | 1,042 (986–1,115) | 1,025 (994–1,097) | −1.69% |

The ranges overlap. These measurements establish neither a speedup nor
guest latency. No optimization made. The first series overlapped build
work and measured −12.25% and +24.08% respectively. Retained it in
`samples` and `measured`. The first summary used incorrect boolean case,
then `stats` read the same raw samples. See `bench`, `perf.sh`,
`quiet.py`, `quiet` and `quiet-results`. Earlier isolated builds lacked
asset paths twice. The first two FAT workload attempts returned
Unsupported at anchored create/truncate and then anchored stat.
These failed attempts remain in perf.log through perf4.log.

## OWNERSHIP-GUARDS — PASS

Both `python3 tools/audit_vfs_cutover.py --check` and
`python3 tools/audit_vfs_cutover.py --no-growth` passed. Zero ring-0
VFS ownership references and zero growth.

Offline hosted x86_64-unknown-linux-gnu results in tests.sh, results,
kernel-host and registration. The kernel library filters were
application_instance, broker_session_tests, session_authority_tests
and capability::lifecycle_tests.

| Suite | Result |
|---|---|
| FS / VFS | 147 passed / 108 passed, **1 historical failure** |
| VFS removable_policy | 2 passed per configuration for c1e2-test, c2e-candidate, c2i1-candidate with persistent KV, and the latter with c2e-candidate |
| Kernel lifecycle and identity / registration | 76 / 155 passed |
| IPC / FAT / compat-linux / Edit | 188 / 26 / 33 / 4 passed |
| sessiond / UAC / SM / USB owner | 27 / 18 / 6 / 83 passed |
| Files native-svg / libc file_ops and volume_access | 35 passed and 1 ignored / 9 and 1 passed |

The VFS library still fails
`boot_root_seed_precedes_registration_and_writable_service_publication`
at file_channel.rs:111:10, None unwrap, exit 101. Retain the
[earlier failures and incomplete libc run](hw-usb-11c-4f-qualification.md#results-and-retained-failures),
including the retired unsettled seaw attempt, binary and Persian results
at original scope. No historical failure was reclassified.

## Other attempts and restoration

* A preflight ISO was set aside before launch because the existing profile
  requests additional attachment scopes. An initial build reused a cached
  cat ELF and was also excluded before boot. Rebuilding the test client
  explicitly and checking embedded markers corrected the setup.
* The first 2048 MiB offline OVMF guest had firmware MMIO decoding
  disabled. The endpoint never became ready and storage was never added.
  Powerdown did not reach S5. QMP quit closed the guest. Retired that
  copy. Subsequent pairs used the repository Q35 configuration.
* In sea and ovmf2, shell normalization to /mthree missed the temporary
  branch. The unmarked musl binary was treated as native and faulted
  (139). Corrected argument matching and marked the client ELF OSABI 3.
  The long unmount input did not yield confirmed withdrawal. Both
  guests instead settled the active attachment during orderly shutdown.
  The boot block-probe FAIL marker is retained. Its diagnostic pattern
  check expects byte i × 29 modulo 256, unlike this FAT boot sector.
  No diagnostic-pattern pass is claimed.
* Original cat source, binary and hello-linux ELF were restored. Two
  ordinary `cargo build --offline -p sunlight-kernel` runs exited 0.
  The final kernel SHA-256 was
  `d33b9dea87916292b634178b01ecde7b20025f16df627eceace058f82c415cb2`.
  Verified the original clients are embedded and temporary probe strings
  and the USB runtime endpoint marker are absent. An initial repeat of
  the string check from the evidence directory failed to locate the ELF.
  It passed from the workspace root.

## MILESTONE-3-QUALIFICATION — BLOCKED

The sampled read-only routes, process cleanup and closed-media checks
passed. Ordinary reads failed on both longer runs. The historical hosted
failure remains. Live service loss, full route coverage, independent
coverage review and acceptance-first ordering remain open. No successful
removable mutation was authorized to provide that last witness.

## MILESTONE-4-READINESS — BLOCKED

No progression. Desktop mutation, reboot persistence, physical writable
media and production writable admission remain outside this result.
No commit or push.
