# HW-USB-11C-4F-3A — Late read-failure diagnosis after reconnection

2026-12-16 · 4645bf4c8 plus the incoming working tree

**Diagnosed, not reproduced, and not a 4F regression.** The two preserved
extended runs (`sea3`, `ovmf3`) lost ordinary read access late in the run
because one read failed above the USB transport and the mount's existing
first-failure latch then fenced that adapter instance until shutdown. The
transport, the attachment lease, the mount record and the media were all
healthy before, during and after the failure. Later runs served the same
reads correctly: two replays of the extended workload and two new
three-cycle reconnection runs, all at two vCPUs.

Continues [4F-3](hw-usb-11c-4f-3-qualification.md) under the
[existing enforcement decisions](hw-usb-11c-4f-enforcement-architecture.md).
No production source changed. No permission issuance, consent prompt,
writable admission, formatting, architecture expansion, commit or push. The
only source-tree addition is this report.

## Native setup and replay

Local evidence is under `target/4f3/`. QEMU 11.1.4 Q35 TCG, two vCPUs,
1536 MiB each, i8042 off, xHCI 00:04.0, USB mouse and keyboard on ports 1
and 2, SeaBIOS default and OVMF with a fresh vars copy. The ISO SHA-256 was
`7ae53a16810276bec0478417f7942d58549965d050cc44f5900fe065970c90a2`. Each
guest received a new mode-0444 copy of the same preformatted FAT32 image,
both QEMU block nodes read-only, a random USB serial and a matching 15-word
fw_cfg fixture record. The seed hashes to
`fc4867fa2b1aa2e9e9c4bb60f3793a19a456cdf0b55af88fec6765f3d7e07faa`.
Debug kernel profile and input capture were unchanged from 4F-3.

| Run | Harness | Workload | Outcome |
|---|---|---|---|
| sea3, ovmf3 | run3.py | original extended | late read loss, retained |
| sea4, ovmf4 | repeat.py | short repeat | passed (earlier) |
| sea5, ovmf5 | run3.py | original extended, replayed | passed |
| sea6, ovmf6, sea7, ovmf7 | run4.py (defective) | reconnection | harness defect, preserved |
| sea8, ovmf8 | run4.py | three reconnections and clean unmount | passed |

Both extended replays consumed the byte-identical `input` files preserved
from `sea3` and `ovmf3`. `run4.py` performs three removals and
reattachments per guest, mounts each replacement, reads it twice, copies it
to tmpfs and back, then unmounts cleanly and re-mounts before native
shutdown.

## FAILURE-ROOT-CAUSE

The failing command is the first `cat /mnt/short.txt` after the reconnected
volume was remounted, the same input position in both preserved runs.

* `sea3` refused `cp /tmp/out /mnt/copy` at line 7149
  (`[USB-FAT] VFS rejected filesystem mutation errno=30`) and exited 1 at
  7163. The next `cat` submitted reads 195–202 (lines 7383–7499: seven of
  LBA 1078 and one of LBA 1107) and then exited 1 with
  `cat: read error on /mnt/short.txt` (7509). No ninth read reached the
  device.
* `ovmf3` refused the same copy at 7163, and the next `cat` submitted read
  195 only (7392–7408) before exiting 1 with
  `cat: cannot open /mnt/short.txt` (7432).
* At the same position the replays submitted the full ten-read pattern and
  succeeded: `sea5` reads 195–204 (7381–7443) returning `Rust is cool!`
  (7453), and `ovmf5` reads 195–204 (7378–7440) returning it at 7450.

The USB transport is excluded. The preserved SCSI trace holds exactly as
many READ(10) commands as accepted requests in every run
(`sea3` 198/198, `ovmf3` 191/191, `sea5` 200/200, `ovmf5` 200/200), and
every accepted identifier is paired with `terminal ... outcome=0`. No
unpaired, failed or extra request exists, so the failing read never reached
the device. No `[USB-MSC-R3] removed`, `[USB-INVENTORY] removed` or
disconnect record appears near either failure, and lease 2 stayed active
until orderly shutdown.

A read that fails above the transport latches the adapter instance
permanently. One 512-byte read is assembled from several IPC round trips:
`services/vfs_server/src/usb_volume.rs:19` wraps every message in
`ipc_call_timeout(..., 2000)` and maps any failure to `TRANSPORT`, and
`services/vfs_server/src/usb_volume.rs:188` performs the READ accept,
STATUS polling, one CHUNK per 32 bytes and RELEASE. A stall or refusal in
any of those returns `Err` even when the runtime has already logged the
request terminal outcome 0, which is the "medium completed the read, but
the client failed to receive it" case the incoming tree already models in
`sunlight-fat/src/tests/fsinfo.rs::failed_publication_read_keeps_private_extension_and_fences_mount`.

That error reaches the FAT adapter, whose `MountIo::read_block`
(`sunlight-fat/src/fat.rs:68`) latches the first failure through `latch`
(`sunlight-fat/src/fat.rs:59`) and then fails every later call. `ensure_healthy`
(`sunlight-fs/src/vfs.rs:418`) returns `FsError::Io` and `handle_slot`
(`sunlight-fs/src/vfs.rs:407`) returns `BadHandle`, so everything the client
tries on that mount afterwards fails: later opens (`sea3` 7814, 8076, 8604;
`ovmf3` 7773, 8503), `mkdir /mnt/no` (`sea3` 8431) and `storagectl mounts`,
which reports `storagectl: error -5` (`sea3` 7931 and 8297). The fence is
local to one adapter instance; the mount record, lease and device stayed
healthy and settled cleanly.

| Candidate origin | Finding |
|---|---|
| USB transport lifecycle | Excluded. Trace READ(10) count equals accepted count in every run, all terminal outcomes are 0, no removal or faulted generation occurs and the lease stays active to shutdown. |
| Attachment readiness | Excluded. Both failing runs had a listed mount, an active lease and a successful post-reconnection read and copy immediately before the failure. |
| VFS mount or descriptor lifecycle | Not the origin. The mount stayed listed and active and settled cleanly; no descriptor, token, epoch or namespace error appears. The loss is an adapter-local first-failure fence. |
| Application state | Excluded. The same client read the same bytes successfully moments earlier in the same run (`sea3` 6953) and at the same input position in the replays. |
| Harness synchronization | Co-signature only. In both failing runs the mid-run `@q.type('shutdown')` produced no `[TTY] cmd: shutdown`, while the same line registered in `sea5`/`ovmf5` and ended those runs. The two failing runs' harness stdout was not preserved, so input delivery and the read failure cannot be separated. This does not explain the read error. |
| Unrelated historical failure | No. The failing evidence is from the current tree, and the fence mechanism predates the 4F work. |

The immediate cause, one failed client-side read call, and its permanence,
the latch, are demonstrated. The reason that call failed is not. There is no
transport error, no service diagnostic, no unpaired request and no
preserved harness log that identifies it. The two failing runs were also the
only extended runs that overlapped concurrent host build work; the two
later replays did not. No defect is demonstrated in the transport,
attachment, mount, descriptor or application paths, and the latch is an
existing lifecycle mechanism, so no production change was made.

## REGRESSION-ATTRIBUTION

The incoming tree changes no read path. `git diff 4645bf4c8 --
sunlight-fs/src/vfs.rs` adds only `deny_mutations`
(`sunlight-fs/src/vfs.rs:263`) and `check_mutation_policy`
(`sunlight-fs/src/vfs.rs:267`) and calls them from create, mkdir, unlink,
rename, write and truncate. The read-side functions `open`, `read`,
`authenticated_open`, `ensure_healthy` and `handle_slot` are unchanged by
the incoming tree.

`sunlight-fat/src/fat.rs` is untouched by the incoming tree; only its
Cargo.toml and `src/tests/fsinfo.rs` differ. `git log 0278e5053..HEAD --
sunlight-fat/src/fat.rs` is empty, so the first-failure latch has been
present since 0278e5053 ("quarantine writable storage after uncertain
mutations", 2026-12-12 14:23), which precedes both 4645bf4c8 (2026-12-12
17:59) and the 4F milestone.

The previously qualified read evidence sits on that same line.
`sunlight-fat/src/fat.rs` is identical from 0278e5053 to HEAD, so the read
route exercised by the 4E and 4F qualifications, which already carried the
latch, is the route exercised here. The earlier
[11B-2B-3B-3](hw-usb-11b-2b-3b-3-qualification.md) read and repeatability
matrices passed on code that did not yet carry it, so they qualify the
transport and admission layers rather than this latch.

No regression is attributed to HW-USB-11C-4F. The difference between
passing and failing runs is workload length and concurrent host work, not a
change in the code under qualification. No source was modified, so there is
nothing to revert.

## RECONNECTION-READ-STABILITY

`sea8` and `ovmf8` each performed three consecutive removals and
reattachments. Every attachment published a new source and connection,
mounted on `/mnt`, and served `cat /mnt/short.txt` twice, `cp` to tmpfs and
`cat` back, all exit 0.

| Guest | Sources and connections | Leases | Fresh reads |
|---|---|---|---|
| sea8 | 1→2→3→4, connections 3→6 | 1, 2, 3, 4, 5 | 8, all correct |
| ovmf8 | 1→2→3→4, connections 3→6 | 1, 2, 3, 4, 5 | 8, all correct |

On `sea8` the removals released leases 2 and 3, the clean unmount released
lease 4, and native shutdown released lease 5. `sea8` mounted at 1805, 2982,
4750 and 6457 and re-mounted at 8715; correct reads followed at 2038, 3217,
3450, 4983, 5216, 6694, 6983 and 8950. `ovmf8` mirrors the same sequence.

The extended workload replays `sea5` and `ovmf5` were launched from the
byte-identical `input` files and served the post-rejection read that failed
in `sea3` and `ovmf3`. They stopped after that point because the mid-run
`shutdown` keystrokes registered and the guest left S5, so their trailing
repeat lines were not re-executed. The decisive position, the first read
after the refused mutation, was covered.

Late read loss appeared in two of the four extended-workload native runs on
this tree, both on the first attempt with concurrent host work and neither
on the later fresh copies.

## APPLICATION-COMPATIBILITY

**FAIL on the two preserved extended runs.** `sea3` read error (7509)
followed by open failures, and `ovmf3` open failure (7432) followed by open
failures. In both, the later `mkdir`, `cat` and `storagectl mounts` calls
also failed on that mount.

**PASS on the four later runs.** `sea5` 7453 and `ovmf5` 7450 returned
`Rust is cool!`, and `sea8`/`ovmf8` returned it eight times each across
removable cycles and a clean unmount.

The client is not the failing component. `sunlight-utils/src/cat.rs` maps
any non-`Again` read error to `read error`, and `Again` is retried eight
times, so a fenced mount and a transport refusal are indistinguishable to
the utility. Byte-exact delivery was verified whenever the read path was
healthy.

## RESOURCE-SETTLEMENT

* `sea8` and `ovmf8`: five leases each. Every removal produced
  `[USB-VFS] disconnect ... handles=0`, `[VFS-SHUTDOWN] revoked USB grant
  lease=N` and `[VFS-N1O] released lease=N`. The clean unmount of
  `9223372041149743131` released lease 4 (`sea8` 8128–8141). Native
  shutdown revoked, synchronized and released lease 5, and all four parents
  ended `Vacant` with no pending blocks, transport, flush, retained data or
  unresolved state before `[VFS-SHUTDOWN] settlement confirmed before ACPI
  S5` (`sea8` 9253–9261). Both QEMU exits were 0.
* `sea5` and `ovmf5`: two leases each, settlement before S5, exits 0.
* `sea3` and `ovmf3`: two leases each. The fenced mount did not block
  settlement; both parents ended `Vacant` and settlement preceded S5.

The clean unmount path is exercised and verified: `storagectl unmount`
returned 0, the mount list was empty afterwards, a follow-up read failed
with the mount gone, and the same device still re-mounted successfully.

## MEDIA-INTEGRITY

After each QEMU process exited, the host independently compared the whole
image, the recursive mtools listing and the SHA-256 of all four file
payloads against the seed. Every copy and the seed passed `fsck.fat -vn`
with 9 files and 36/66,922 clusters, and every whole-image hash matched
`fc4867fa2b1aa2e9e9c4bb60f3793a19a456cdf0b55af88fec6765f3d7e07faa`. The
SCSI traces contained only TEST UNIT READY, INQUIRY, MODE SENSE(6), READ
CAPACITY(10) and READ(10); no write opcode was submitted by any run. See
`verify-4f3a.log` and `verify-4f3a-original.log`.

| Closed copies | SeaBIOS reads | OVMF reads | Settlement |
|---|---:|---:|---|
| ovmf (initial) | — | 0 | never attached, no S5 |
| sea, ovmf2 | 15 | 15 | S5, QEMU 0 |
| sea3, ovmf3 | 198 | 191 | two leases released, S5, QEMU 0 |
| sea4, ovmf4 | 133 | 133 | two leases released, S5, QEMU 0 |
| sea5, ovmf5 | 200 | 200 | two leases released, S5, QEMU 0 |
| sea6, ovmf6, sea7, ovmf7 | 15 | 15 | one mount only, S5, QEMU 0 |
| sea8, ovmf8 | 133 | 133 | five leases, clean unmount, S5, QEMU 0 |

The failing copies `sea3` and `ovmf3` are unchanged. Losing read access did
not alter the medium, which is consistent with a client-side fence rather
than a storage effect.

## HOSTED-REGRESSIONS

Offline x86_64-unknown-linux-gnu, `target/4f3/tests-4f3a.sh`, results in
`results-4f3a` and per-suite logs.

| Suite | Result |
|---|---|
| FS / VFS libraries | 147 passed / 108 passed, **1 historical failure** |
| VFS removable_policy | 2 passed per configuration for c1e2-test, c2e-candidate, c2i1-candidate with persistent KV, and the latter with c2e-candidate |
| Registration host harness | 155 passed |
| Kernel lifecycle and identity filters | 76 passed |
| IPC / FAT / compat-linux / Edit | 188 / 26 / 33 / 4 passed |
| sessiond / UAC / SM / USB owner | 27 / 18 / 6 / 83 passed |
| Files native-svg / libc file_ops and volume_access | 35 passed and 1 ignored / 9 and 1 passed |

The VFS library still fails
`boot_root_seed_precedes_registration_and_writable_service_publication` at
file_channel.rs:111:10, `None` unwrap, exit 101. This is the same historical
failure recorded before and after the 4F change; it was not reclassified.

## OWNERSHIP-GUARDS

Both `python3 tools/audit_vfs_cutover.py --check` and
`python3 tools/audit_vfs_cutover.py --no-growth` passed with zero ring-0 VFS
ownership references and zero growth.

## ORDINARY-BUILD

`cargo build --offline -p sunlight-kernel` exits 0 for the ordinary
x86_64-unknown-none configuration. It was run again at the close of this
work on the unchanged tree, and it rebuilt the ordinary kernel ELF from the
working tree. The ELF is not byte-reproducible: `kernel/build.rs` rebuilds
and re-embeds the user-space binaries (`sunlight-sm`, `sunlight-runner`,
`mezzo`, `yazi`) on every invocation, so consecutive ordinary builds emit
different images (`8a3230c9…b388cec95`, then `c92612d0…b532ed26`, then
`2254e8c8…a71e1b5`). Each hash identifies one build artifact; the accepted
build evidence is the exit status plus the unchanged source tree, not a
reproducible ELF digest.

The automated boot gate `bash tools/test.sh` rebuilt the ISO and ran the
phase 3.0 serial check. 31 of its 32 expected markers were found, including
`[PMM] .../... MiB free`, `[VFS] Registered as 'vfs'`, `[VFS] Stat OK`,
`[SunlightOS] Foundation Complete`, `[USB-MOUSE] boot mouse ready` and
`[init] VFS namespace ready before service spawn`. The gate reported one
missing marker,
`[VFS-RPC] root stat reply validated=true errno=0 bytes=56`, because the
tree now replies with `bytes=72` while `tools/tests/phase3_0.expected:29`
still expects 56. This expectation drift is unrelated to USB, predates this
diagnosis and was not edited. No production source was modified by this
work.

## Preserved attempts

* `sea6`, `ovmf6`, `sea7` and `ovmf7` ran a reconnection harness whose
  device-add step was missing its command prefix and whose helper was
  defined inside another function. The helper's re-add never executed, so
  those four guests mounted once, failed every later mount with
  `error -2`, and shut down cleanly. Their serial logs, exit codes and
  unchanged images are retained (`audit.py` output in `verify-4f3a.log`);
  the corrected harness is `run4.py` and its runs are `sea8` and `ovmf8`.
* The 4F-3 evidence, including the shorter `sea4`/`ovmf4` repeat and the
  retired `seaw` attempt, is retained at original scope. No historical
  failure was reclassified.

## MILESTONE-3-QUALIFICATION — BLOCKED

The late read loss is diagnosed and does not reproduce, but milestone 3
still rests on the previous blockers. Two preserved extended runs lost
ordinary read access, and both count. The bounded refusal routes remain the
only enforcement evidence, and no successful removable mutation was
authorized to provide the last witness. Live service loss, complete route
coverage, acceptance-first ordering and independent coverage review remain
open, and the VFS library still carries one historical failure.

No commit or push.
