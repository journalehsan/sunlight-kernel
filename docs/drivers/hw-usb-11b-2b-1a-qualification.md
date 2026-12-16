# HW-USB-11B-2B-1A — Writable USB removal lifecycle

**PASS for the three scoped removal cases and replacement isolation on
QEMU 11.1.4 with one vCPU.** The previous [single-core
qualification](hw-usb-11b-2b-1-qualification.md) supplies the unchanged
ordinary mutation, stress, persistence and HID evidence. Admission to a
multi-vCPU writable run remains **BLOCKED**. The kernel still refuses the
terminal PCI operation when online_cores differs from 1. This closes the
removal prerequisite for subsequent engineering only.

| Gate | SeaBIOS | OVMF |
|---|---|---|
| IDLE-REMOVAL-ROOT-CAUSE | PASS | PASS |
| OPEN-DESCRIPTION-REMOVAL-ROOT-CAUSE | PASS | PASS |
| DISCONNECTED-WRITABLE-WITHDRAWAL | PASS | PASS |
| EXACTLY-ONCE-LEASE-SETTLEMENT | PASS | PASS |
| STALE-DESCRIPTION-REJECTION | PASS | PASS |
| PROVIDER-FENCE-RETENTION | PASS | PASS |
| IDLE-REMOVAL-S5 | PASS | PASS |
| OPEN-DESCRIPTION-REMOVAL-S5 | PASS | PASS |
| OUTSTANDING-MUTATION-REMOVAL | PASS | PASS |
| IMMUTABLE-INDETERMINATE-OUTCOME | PASS | PASS |
| TERMINAL-CONTROLLER-SETTLEMENT | PASS | PASS |
| DMA-LIFETIME-PRESERVATION | PASS | PASS |
| OUTSTANDING-REMOVAL-S5 | PASS | PASS |
| REPLACEMENT-ISOLATION | PASS | PASS |
| NO-POST-REMOVAL-MUTATION | PASS | PASS |
| INDEPENDENT-IMAGE-AUDIT | PASS | PASS |
| REQUIRED-REGRESSIONS | PASS | PASS |
| VFS-OWNERSHIP-GUARDS | PASS | PASS |
| SINGLE-VCPU-WRITABLE-FAT-QUALIFICATION | PASS | PASS |
| HW-USB-11B-2B-2-ADMISSION (wider CPU grid) | BLOCKED | BLOCKED |
| Historical VFS boot-root seed (hosted) | FAIL | FAIL |
| Directory operation coverage | PARTIAL | PARTIAL |
| SMP and physical tests | NOT_RUN | NOT_RUN |

The firmware columns share the source and hosted checks. The OVMF
pre-fix diagnosis uses the preserved 2B-1 evidence. Directory removal
and explicit directory synchronization remain unsupported. The results
cover disposable media and the audited emulator only.


## What failed before the change

The [11B-2B-1 record](hw-usb-11b-2b-1-qualification.md) preserves the
original failures on both firmware versions. Fresh stock SeaBIOS runs with
its clean ISO reproduced each failure before production edits. Paths below
are relative to [the new evidence directory](../../target/hw-usb-11b-2b-1a/).
Each native run has command.json, serial.log, commands.trace and hashes.json.
A null shutdown status means the guest did not exit within the harness limit.

* [base-closed](../../target/hw-usb-11b-2b-1a/base-closed/serial.log)
  finished request 68. The client had already closed both seed files.
  Inventory removed source 1, connection 3. No VFS disconnect or grant
  revocation followed. Shutdown found parent 1 Active, committed generation
  1, lease 1, zero descriptions, references, pending blocks, pending
  flushes and retained data. It refused with errno 5.
* [base-held](../../target/hw-usb-11b-2b-1a/base-held/serial.log)
  finished request 76. The live DATA.BIN read and a new path open failed
  after inventory removal. Close succeeded and storagectl exited 0.
  Shutdown observed the same empty description and request counts, yet
  the committed binding survived. No busy handle remained to explain EIO.
* Neither original workload wrote a sector. The original CDB counts were
  63 and 71 READ(10) respectively. The corrected experiments below add
  real filesystem mutations before removal.

The provider's idle_wait publishes the inventory change. VFS drain_files
already calls reap_disconnected, but disconnected_attachment filtered out
every writable backend. Device availability rejected the old connection
through BlockOp 0x10f. Neither idle loss nor a failed read sets FAT's
first mutation failure. At SETTLE_SHUTDOWN, preparation therefore returned
ordinary work. DeviceWithdrawal::synchronize called FatFs::sync_dir("/")
and ensure_healthy returned FsError::Io on the unavailable device. This
maps to errno 5 before seal, revocation, provider receipt or release pin.
The [read-only path](hw-usb-11a-2-qualification.md) already recognized
positive per-lease 0x110 and skipped sync. A further hazard in Server::reap
was dropping the offline slot's exclusive identity when no request remained.
That would prevent matching the original grant and lease during retirement.

## Runs used for the removal gates

| Case | SeaBIOS | OVMF |
|---|---|---|
| Idle | sea2-idle | ovmf-idle |
| Open | sea2-open | ovmf-open |
| Outstanding | sea-flight | ovmf-flight |
| Idle with B | sea-idle-new | ovmf2-idle-new |
| Open with B | sea-open-new | ovmf2-open-new |

Each of these ten runs reached guest-controlled ACPI S5 and QEMU exit 0.
Per-run .verification files contain the full mutation LBA order and the
read-only fsck output. The original CDBs and controller events are in
[SeaBIOS flight](../../target/hw-usb-11b-2b-1a/sea-flight/commands.trace)
and [OVMF flight](../../target/hw-usb-11b-2b-1a/ovmf-flight/commands.trace).

## Retirement and replacement

The scan now includes nonprotected writable attachments without uncertain
FAT mutations. Positive 0x110 compares the original direct connection
against current inventory. A failed query supplies no authority. The
existing Active → Closing transition hides the mount before the handle
check. Closing retains the backend while busy. A withdrawal work item
records disconnect, refuses synchronization and can finish only via the
authenticated unclean path. The provider retains the exact exclusive
identity and latches quarantine for the removed writable reservation.
It still checks client, issuer, scopes, grant, lease and terminal work.
SM revokes the parent and both children atomically. The existing receipt
allows 0x106, retirement of the exact mount transaction and 0x107 once.
An unconfirmed receipt returns work to Closing. The reaper shares the
shutdown DMA obligation tracker. A FAT first failure stays on the trusted
shutdown path. No new kernel operation or ownership transfer was added.

For idle and open, native storagectl created, wrote, closed and verified
HELLO.TXT (41 bytes) and STRIDE.BIN (3073 bytes). The host correlated
each accepted request to one completed command before the removal marker.
The open arm retained DATA.BIN for reading and HELLO.TXT for writing.
VFS logged local mount 3 with 0 or 2 handles. Old read and write returned
BadFd. Both legitimate closes succeeded. The old mount token was rejected.
Each run recorded one unclean grant 7, lease 1, connection 3, retained
fence, no retained request DMA and one VFS-N1O release. Shutdown found
the direct parent Vacant with no committed generation. No clean receipt,
clearance, later accepted block work or additional mutation appeared.

Replacement runs used separate read-only copies of the verified 11A-2 B
fixture. The replacement appeared as source 2, connection 4. In the held
case both stale operations failed again before close. The independent
client retained its original block credentials. Exclusive acquisition,
WRITE and FLUSH returned DENIED (1). Fresh WRITE and FLUSH grants returned
OFFLINE (3) without media and DENIED (1) with B present. Replacement
admission as writable remains BLOCKED. Old grant/lease pairs, wrong
connection and caller, duplicate retirement, stale clean messages and
lost receipts were also exercised by hosted Fence, SM and VFS tests.
These protocol negatives are hosted evidence. No forged privileged IPC
was injected in the guest. The B hash before and after each run was
`2514f1f01736c491798499b44cbda7469efc09d2f7de5ce667c151efe0225766`.

## Confirmed WRITE removal

[base-flight](../../target/hw-usb-11b-2b-1a/base-flight/serial.log)
returned Offline on possibly submitted WRITE 114, LBA 2050, 512 bytes.
It preserved INDETERMINATE (17), released lease 1 once and refused S5
with EBUSY (16). StorageTransport::present detected port loss before
the timeout. Ordinary poll_device could release the slot and reported
faulted=false. terminal_shutdown therefore returned before hardware
preparation. The [2A-2](hw-usb-11b-2a-2-qualification.md) and
[2A-3](hw-usb-11b-2a-3-qualification.md) timeouts had already frozen
submissions at the TD deadline.

The new branch freezes submissions before slot reuse on a possibly
submitted WRITE returning Offline with CCS clear. This prevents a live
slot release. It confers no DMA proof. Both runs observed generation 2,
PORTSC 0x202a0, USBCMD 1, USBSTS 8 and faulted=true. The NBD journals
show write-hold, submitted-before-detach (114), emulator detach/cancel
and only then failure reply. FAT latched the first failure. The original
request stayed 17 with dma_settled=false and the receipt retained DMA.
Independent PS/2 shutdown reached the unchanged terminal checks.

| Observation | SeaBIOS | OVMF |
|---|---|---|
| Halted USBCMD / USBSTS / IMAN | 0 / 9 / 1 | 0 / 9 / 1 |
| PCI command at fence and verification, MSI/MSI-X disabled | 0x503 | 0x403 |
| After reset, USBCMD / USBSTS / IMAN | 0 / 1 / 0 | 0 / 1 / 0 |
| Stop / reset / slot disables following last CDB | 1 / 1 / 64 | 1 / 1 / 64 |
| Final status / DMA settled / pinned pages | 17 / true / 16 | 17 / true / 16 |

There was no subsequent run, doorbell or transfer. The controller grant
stays pinned at 0x10bf000 on SeaBIOS and 0x1163000 on OVMF. The direct lease inventory's retained_dma=0 and reclaimed_dma=0
are separate from the 16 controller pages. Failed register, PCI or ring
checks keep the obligation pending and S5 blocked. The kernel's one-core
guard is unchanged. Physical DMA settlement, SMP, controller restart,
ring reclamation and physical writable media were NOT_RUN.

## Closed-image and SCSI checks

| Per firmware | READ(10) | WRITE(10) | SYNCHRONIZE CACHE(10) | fsck.fat -vn |
|---|---:|---:|---:|---|
| Idle, with or without B | 405 | 56 | 1 | 0, 26 clusters |
| Open, with or without B | 415 | 56 | 1 | 0, 26 clusters |
| Outstanding | 100 | 8 | 1 | 1, one unused cluster |

The independent [audit](../../tools/audit_usb_fat_removal.py) checks the
closed bytes, both FATs and all four payloads for idle/open. No durability
is inferred from the idle interval. The in-flight sequence was W2050,
W1, W7, F, W32, W1041, W2068, W2068, W2050. The whole-image comparison
allows the HELLO timestamp and expects the old zero-length entry and
unreferenced payload in cluster 20. The final metadata write was withheld.
No replay, compensating write or post-removal sync occurred. NBD teardown
op=3 records were denied and have no corresponding guest CDB. No image
was repaired or reused for writable tests.

## Regression evidence and attempts

* The original unmutated closed and held workloads also passed on both
  firmware versions (repeat-closed, repeat-held, ovmf-again-closed,
  ovmf-again-held). Their hashes stayed unchanged. They issued 63 and
  71 reads, retired unclean once and reached guest S5 with QEMU exit 0.
* sea2-clean and ovmf2-clean passed audit_usb_fat_clean.py with 520 I/O
  requests each. The ordinary withdrawal completed its final sync,
  authenticated mutated receipt, release and clearance. The earlier stress
  matrix was not repeated.
* sea-media-error, ovmf-media-error, sea-indeterminate and ovmf-indeterminate
  passed the unchanged failure audit, including first-failure containment,
  no replay and S5. Device error applied the sector and ended with status
  10. Timeout withheld it and ended with 17. All failure fixtures are retired.
* read passed with 64 reads. sea-ro and ovmf-ro passed disconnected
  read-only withdrawal with 63 reads and one release. Protected boot FAT
  passed both closed-image checks on each firmware (protected-new and
  ovmf-protected). The OVMF wrapper adds only pflash drives to the existing
  protected test. Independent ordinary PS/2 shutdown passed on both
  firmware versions (current and ovmf-ps2) with the ordinary kernel build.
* [hosted3.log](../../target/hw-usb-11b-2b-1a/hosted3.log) records
  controller ownership 3/3, FAT 25/25, FS 144/144, SM 6/6, USB 71/71,
  VFS 102/103. Both ownership audits returned zero. The sole hosted
  failure is boot_root_seed_precedes_registration_and_writable_service_publication,
  file_channel.rs line 108, unwrap of None. It is unchanged. Earlier
  hosted.log and hosted2.log preserve intermediate test sets.

**Preserved failed attempts.** base-closed, base-held and base-flight
reproduced the shutdown refusals. try-idle (intermediate ISO), sea-idle
and sea-open never reached the removal marker. ovmf-repeat-held missed desktop entry and
ovmf-repeat-closed did not reach the arm marker. sea-open typed a truncated
contender command. ovmf-open-new also missed the removal marker and
ovmf-clean missed the contender result. ovmf-idle-new failed before
removal with errno -2 and a contender result write error. sea-clean
timed out on SYNC10 request 105 with status 17 and provider quarantine
status 9. This was a separate failed attempt before any requested detach.
Its image was retired without a durability or shutdown claim. The initial attempts
overlapped builds. The evidence does not establish a cause for the
timeout. Fresh successful retries retained the same guest checks.

## Files changed for 1A

* `sunlight-fs/src/vfs/{attachment,storage_tests}.rs` — disconnect
  selection, unclean work and busy, duplicate and retry tests.
* `services/vfs_server/src/{main,directory/attachment/native}.rs` —
  connection check and shared retirement accounting.
* `services/vfs_server/src/device_lease/settlement_tests.rs` — stale
  release and old lease rejection after reacquisition.
* `services/sunlight-usb-mouse/src/{storage_ipc,usb_mouse/storage}.rs` —
  retain the offline reservation and freeze disconnected WRITE submissions.
* `services/sunlight-usb-mouse/src/{lease,terminal}.rs` — hosted fence and
  shutdown regressions. The existing terminal algorithm is unchanged.
* `sunlight-utils/src/bin/storagectl.rs`, `tools/test_hw_usb_11a_1.py`,
  `tools/audit_usb_fat_removal.py` — native workloads, QMP and offline checks.
* `docs/drivers/hw-usb-11b-2b-1a-qualification.md` — this record.

## Commands

The evidence directory retains the build, preparation and run wrappers.
Use a fresh output directory and unused stems for reruns. The run wrapper
creates a new 64 MiB one-sector-cluster FAT32 fixture with two seed files,
checks it and saves a before copy. It selects OVMF for ovmf-prefixed names
with private variables. All writable boots use one vCPU and checked QEMU
11.1.4. The following summarizes the successful invocations.

```sh
d=target/hw-usb-11b-2b-1a
bash "$d/build-profile.sh" final
bash "$d/build-profile.sh" fault
bash "$d/suite" sea2 idle open clean
bash "$d/suite" sea flight idle-new open-new
bash "$d/suite" ovmf idle open flight
bash "$d/suite" ovmf2 idle-new open-new clean
bash "$d/suite" repeat closed held
bash "$d/suite" ovmf-again closed held
bash "$d/failures"
bash "$d/regress.sh"
bash "$d/ro"
PYTHONPATH=tools python3 "$d/protected-ovmf.py" "$d/read.elf" "$d/ovmf-protected"
python3 tools/test_hw_input_01.py "$d/current.iso" --out "$d/ovmf-ps2" --cpus 1 --topology ordinary \
  --ovmf /usr/share/OVMF/x64/OVMF_CODE.4m.fd --ovmf-vars /usr/share/OVMF/x64/OVMF_VARS.4m.fd
SUNLIGHT_USB_VFS_READ=1 CARGO_TARGET_DIR="$d/host" bash "$d/hosted.sh"
python3 tools/audit_usb_fat_clean.py "$d/sea2-clean" 0
python3 tools/audit_usb_fat_clean.py "$d/ovmf2-clean" 0
python3 "$d/verify.py"
```

For example, the open replacement command after preparing A and copying B
was the following.

```sh
python3 tools/test_hw_usb_11a_1.py "$d/final.iso" "$d/sea-open-new.img" "$d/sea-open-new" \
  --preflight --writable --contender --fat-mode write --cpus 1 \
  --detach open-new --replacement "$d/sea-open-new-B.img"
python3 tools/audit_usb_fat_removal.py "$d/sea-open-new"
```

## Image SHA-256

The [verification log](../../target/hw-usb-11b-2b-1a/verify.log) covers the
removal audits, original no-mutation controls and hashes. The values in
the tables are SHA-256 digests. Each fixture link also identifies its ISO.

| ISO | SHA-256 |
|---|---|
| base.iso | `4a639004dbef3fc5b3727440e5729c56866365192f0d4a74dd3b112c5e869b17` |
| current.iso | `1d64082037fb2878c62d68284cdad8e7f7aff177fe9fcfb2f481e005ea53df07` |
| fault.iso | `a83220af69c6d64cd28cd92b576f7fc57b007661b425275223ea78513ee7a410` |
| final.iso | `7b3ea6edf1eb07d2a6b03198105611ffbbe259ab0cdb61d5d02636c7eca23e8c` |
| first.iso | `fcdda10f5915737b5d63e51db687be748a8b657f58a1bff387a4496ca5db5549` |
| read.iso | `4c7eba242ec216de4e004623599a11abeddeae3227963e133cd7f070999f0323` |
| second.iso | `2ea0af5e339f5adf26a9c4d63a7de1abef1fa44338cf8b7f4d47e629a63c6c46` |

| Fixture | Before | After |
|---|---|---|
| [base-closed](../../target/hw-usb-11b-2b-1a/base-closed/hashes.json) | `34988c6a223dddef32861dbc22b51e7893fa45bdb717965652a4a7786caaa05e` | `34988c6a223dddef32861dbc22b51e7893fa45bdb717965652a4a7786caaa05e` |
| [base-flight](../../target/hw-usb-11b-2b-1a/base-flight/hashes.json) | `d5345af0b927dd415e387bb4e8c5007185deed36dfcb34223a862f52bf1f6209` | `7d52ff71800badfea6a0ab364efb4d7486dba29195328e8879a3875a6436ddab` |
| [base-held](../../target/hw-usb-11b-2b-1a/base-held/hashes.json) | `bf4fc92f54500e47118c02988bb21e874561bbff1272e484afd15964a7c37418` | `bf4fc92f54500e47118c02988bb21e874561bbff1272e484afd15964a7c37418` |
| [ovmf-again-closed](../../target/hw-usb-11b-2b-1a/ovmf-again-closed/hashes.json) | `6c61a7c088ca44b08f88e8bb4b7702496970e0aecc2d278897690db4571f3034` | `6c61a7c088ca44b08f88e8bb4b7702496970e0aecc2d278897690db4571f3034` |
| [ovmf-again-held](../../target/hw-usb-11b-2b-1a/ovmf-again-held/hashes.json) | `32aa430f8c278c15e072285868358d6a87ba263e2bd34262c4e913669f3f6e9a` | `32aa430f8c278c15e072285868358d6a87ba263e2bd34262c4e913669f3f6e9a` |
| [ovmf-clean](../../target/hw-usb-11b-2b-1a/ovmf-clean/hashes.json) | `7ffe7204b60c5cda1181b2fc4abba59f2c5da7641fe38a66155117b0dba22b59` | `7ffe7204b60c5cda1181b2fc4abba59f2c5da7641fe38a66155117b0dba22b59` |
| [ovmf-flight](../../target/hw-usb-11b-2b-1a/ovmf-flight/hashes.json) | `e767ee7664bb023404e62b448619323ab09fdbe7b1d4ba65898a0e66d857103b` | `3bbe6746b716f6ff3489213748db7ff4218bbfdcf8853ef58355142bfff3bff0` |
| [ovmf-idle](../../target/hw-usb-11b-2b-1a/ovmf-idle/hashes.json) | `7954210156c40b03644888448221b07eb8de3a3e337a56de5da957b86348ae6a` | `99d7dde12072de50ed63347f73d28f5468ee8da38622ce343343a75a1ed3d8df` |
| [ovmf-idle-new](../../target/hw-usb-11b-2b-1a/ovmf-idle-new/hashes.json) | `514ada859eb9e4bb0e9dda23ae3a23523ed8315f7359a17df9c195155048f85a` | `514ada859eb9e4bb0e9dda23ae3a23523ed8315f7359a17df9c195155048f85a` |
| [ovmf-indeterminate](../../target/hw-usb-11b-2b-1a/ovmf-indeterminate/hashes.json) | `c723f08188bcd17fd705ed2d778608350c05956dea41c9e0c786b137d23f28cf` | `8d03972096241974258fbd10857fc6ddd7f81d4f99f4738684a448c0218b12c3` |
| [ovmf-media-error](../../target/hw-usb-11b-2b-1a/ovmf-media-error/hashes.json) | `33dd6629a2012c9252c70e7e20381aec5ae6321dcc26e32c6a090cf299ab6b16` | `08e967eeeb02e4663ac85e318801e3c34fc1e591ec80a54a3198728dbc766637` |
| [ovmf-open](../../target/hw-usb-11b-2b-1a/ovmf-open/hashes.json) | `2873bdf9e863012214f8023883dd557f8abf23a0121bb485e6872d5fcc75248f` | `31f9d92eb9538ce54e520ef1723ecf5dfa74865fe8123af719d33fe7e155c4b6` |
| [ovmf-open-new](../../target/hw-usb-11b-2b-1a/ovmf-open-new/hashes.json) | `9f0e9fbc14b1426da88c9dd745d609efd4d6b0a6a637b652a3f708fd95f9b4c1` | `9f0e9fbc14b1426da88c9dd745d609efd4d6b0a6a637b652a3f708fd95f9b4c1` |
| [ovmf-repeat-closed](../../target/hw-usb-11b-2b-1a/ovmf-repeat-closed/hashes.json) | `72d52103f6e9c70d6aa03e2cb477a1bb7f2cc13823148988258f6b054d2f0e48` | `72d52103f6e9c70d6aa03e2cb477a1bb7f2cc13823148988258f6b054d2f0e48` |
| [ovmf-repeat-held](../../target/hw-usb-11b-2b-1a/ovmf-repeat-held/hashes.json) | `79912be1210a9a98eed862ee99385b8aea661db40dd1e7aa3340d63115ceeb5a` | `79912be1210a9a98eed862ee99385b8aea661db40dd1e7aa3340d63115ceeb5a` |
| [ovmf-ro](../../target/hw-usb-11b-2b-1a/ovmf-ro/hashes.json) | `bbf80f7682f6015201ffb1a0e6e31412753a430bad4f57802bbf955e2eab3dfb` | `bbf80f7682f6015201ffb1a0e6e31412753a430bad4f57802bbf955e2eab3dfb` |
| [ovmf2-clean](../../target/hw-usb-11b-2b-1a/ovmf2-clean/hashes.json) | `cf796fab5ce8de5982af55321cc091317e1179bfa647a394d6dd78f97cefe8ef` | `1fee7fc45c54c8aaa06793f38c8f9fc25b99a354dc2611975ce0979a34188e30` |
| [ovmf2-idle-new](../../target/hw-usb-11b-2b-1a/ovmf2-idle-new/hashes.json) | `9b4098cdce7fda944b7b20614b8d225fa781cf78738122bc4ce336a98e22f5ce` | `a6c6af9aa59f6a8a1815e4d81793145bfb4af61b29925f6079e4e075b2c73614` |
| [ovmf2-open-new](../../target/hw-usb-11b-2b-1a/ovmf2-open-new/hashes.json) | `be516f8254b0f76c70cb49caaa6cf3a35162934d5701b9052a6f0a746861069d` | `8e30a766c5e49025a6586d7361d492ac66b521f47aadae0daad0d1e63d5268de` |
| [read](../../target/hw-usb-11b-2b-1a/read/hashes.json) | `5e4d5aded23549b5f1c0157e2a0e71cea8857004d078cfb62cebbb5f1bd63ed6` | `5e4d5aded23549b5f1c0157e2a0e71cea8857004d078cfb62cebbb5f1bd63ed6` |
| [repeat-closed](../../target/hw-usb-11b-2b-1a/repeat-closed/hashes.json) | `79ff0c13f5f8daec9132308f9f509867999d6092a8600287d855fbf83e75225a` | `79ff0c13f5f8daec9132308f9f509867999d6092a8600287d855fbf83e75225a` |
| [repeat-held](../../target/hw-usb-11b-2b-1a/repeat-held/hashes.json) | `f2f960ec647de94283d5436ed94198e1019486ee36ad3c159d581fe04145b570` | `f2f960ec647de94283d5436ed94198e1019486ee36ad3c159d581fe04145b570` |
| [sea-clean](../../target/hw-usb-11b-2b-1a/sea-clean/hashes.json) | `0c89a7fdb1973af804d555c34c4dc58a94d2c3ead662a073d77cff8e0b8ee2ff` | `d4855364c46da59c4c8b4230e758bfb62908244ab26d8f63b0d215d65ed5f994` |
| [sea-flight](../../target/hw-usb-11b-2b-1a/sea-flight/hashes.json) | `d192b442769146df68f73e2016639d2517a7d1cfd3717c94ff78743b6a2597d5` | `281cd4d1f943e4937844a000c366f48d07b4627d74a18316078a081ba1cf2da2` |
| [sea-idle](../../target/hw-usb-11b-2b-1a/sea-idle/hashes.json) | `0ffea462333b46b2c8beda46eaaea1162c64725997823545855811135003be94` | `0ffea462333b46b2c8beda46eaaea1162c64725997823545855811135003be94` |
| [sea-idle-new](../../target/hw-usb-11b-2b-1a/sea-idle-new/hashes.json) | `33858f884c166e5c255576e96686734fb5ca46969a9b8e35966d3be14a4c3111` | `ee1d796686bc74af2ba2b962f3426777cd77459411703d96b53a42a4b3286480` |
| [sea-indeterminate](../../target/hw-usb-11b-2b-1a/sea-indeterminate/hashes.json) | `a430d62668b2d8259b3eb3a3cd8357a7867972a027f16d683be3a6fc017fa3b5` | `cd38eac1f37e9705c887e74ccce8f8d00306323bbc7ab2eb418f6ecfed251d9a` |
| [sea-media-error](../../target/hw-usb-11b-2b-1a/sea-media-error/hashes.json) | `3c527f7936efec2dd8314b06d29f617820e1e5974ec988f3964b180c02998dec` | `922faef3c36b6b579e53fc6370c584ba3634b3f702a8b570886f5eaf97a64d91` |
| [sea-open](../../target/hw-usb-11b-2b-1a/sea-open/hashes.json) | `66e84392fc145187ff5d60ebc08a329143a52cd2d6326243ed42deaa62edb83a` | `66e84392fc145187ff5d60ebc08a329143a52cd2d6326243ed42deaa62edb83a` |
| [sea-open-new](../../target/hw-usb-11b-2b-1a/sea-open-new/hashes.json) | `6fe684d38da46730d3294bfda59ba2031ef37b05bb497248600d5393e7848027` | `9b474e3577e3c96a8f826f595af757e8da99b47e2f53fda5bed125042b0bcfad` |
| [sea-ro](../../target/hw-usb-11b-2b-1a/sea-ro/hashes.json) | `688a4f8a31942a0a01e47a2f9d54810e141168e637a0cb08f7acce564ca7d68f` | `688a4f8a31942a0a01e47a2f9d54810e141168e637a0cb08f7acce564ca7d68f` |
| [sea2-clean](../../target/hw-usb-11b-2b-1a/sea2-clean/hashes.json) | `8a2d4d7d39dcabc0355fd838503485cb9761200e1bbfaa1e777b2904b024ab19` | `c980f034369d6625abdd768e35652df320bdfd0b6c4dffb868bf0ec88b873bbf` |
| [sea2-idle](../../target/hw-usb-11b-2b-1a/sea2-idle/hashes.json) | `3e9a708454157d062e5267ff3061f9f083c317f77d26c9a6d91b992b72331f7a` | `8eb6dfaca617ab85275e8ccb50d1bcbbc16073cecef138628fd8f21f7ee0de7d` |
| [sea2-open](../../target/hw-usb-11b-2b-1a/sea2-open/hashes.json) | `9f26062771c0c36730f827869b0ad4d325cb9f4c7add2d2cb854ec0fddeff0a9` | `0a93b5739fd9ec6853a23edc5ee0165e7e2431f02f476522c5fcb2feec2831c2` |
| [try-idle](../../target/hw-usb-11b-2b-1a/try-idle/hashes.json) | `c51d075b53b1ba6e3ec4d34a5d52b532e70a30f76cb888f7de4379d5fc10086d` | `c51d075b53b1ba6e3ec4d34a5d52b532e70a30f76cb888f7de4379d5fc10086d` |
| protected-new/boot | `d5108fa011d9a3f240b30c04b06aa26d85623c907b4a6024f922542bbc19bdd1` | `d5108fa011d9a3f240b30c04b06aa26d85623c907b4a6024f922542bbc19bdd1` |
| protected-new/other | `fb5f544435ea35f662a49de56a1741b2e3619aff7de252a03c625ebc391ffd35` | `fb5f544435ea35f662a49de56a1741b2e3619aff7de252a03c625ebc391ffd35` |
| ovmf-protected/boot | `7f139dc12b367db248de4493bc34d13f482ba117f8fd3ad3bf7d3f70919ddde5` | `7f139dc12b367db248de4493bc34d13f482ba117f8fd3ad3bf7d3f70919ddde5` |
| ovmf-protected/other | `f356f5f9f9a79b8bbee8ae6b2ce28199f523fef1531cb5d53cd06c8d46017b7b` | `f356f5f9f9a79b8bbee8ae6b2ce28199f523fef1531cb5d53cd06c8d46017b7b` |
