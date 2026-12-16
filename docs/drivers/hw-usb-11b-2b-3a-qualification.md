# HW-USB-11B-2B-3A — Interrupted FAT file extension

See the [3B follow-up](#hw-usb-11b-2b-3b--completion-qualification) for
the subsequent correction and qualification. The 3A record below is historical.

**Admission remains BLOCKED.** Both images contain the first data write of an
empty file. Neither trace contains the subsequent sector write publishing
its cluster and length. This explains the two unused clusters. The original
records cannot identify which client call failed. A successful provider
READ does not establish successful receipt by the filesystem.

## Original evidence

The [2B-3 ledger](hw-usb-11b-2b-3-qualification.md) records the image hashes.
Below, D is `target/hw-usb-11b-2b-3` and A is its sibling with suffix
`3a` replacing `3`. Each stem identifies the original serial.log,
commands.trace, command.json, hashes.json, host log, before image, closed
image and fsck output. Host stops lack a successful clean audit. Independent
read-only inspection in A/originals compares both complete 1009-sector FATs
and walks the root chains from the short entries. No original was booted,
repaired or mounted writable.

Both guests used Q35 with two vCPUs, source 1, mount 9223372041149743107,
parent 1, lease 1, VFS client (3, 50), controller 1, connection 3,
attachment/read grant 7, WRITE child 6 and FLUSH child 7. Both committed
preflights succeeded. The provider reports the attachment grant on WRITE
completion. The native caller was storagectl PID 44, incarnation 93. Each
affected description was opened O_CREAT | O_EXCL | O_WRONLY, mode 0644,
at offset zero. Numeric fd and open-description cookie are absent. Neither
application reached its close. The application maps Failed to -5, losing
the underlying status.

### 1 · SeaBIOS · sea2-stress

`storagectl usb-stress` completed round one including deletion. Round two
created /mnt/TEMP.BIN (root sector 2050, offset 160, WRITE 652). The first
write_all of 512 bytes of 0x02 reached cluster 28. No 19-byte append or
subsequent reopen explains this image. Both FATs mark 28 EOC (0x0ffffff8).
All other allocations are reachable, 26 of 27 in use. The root entry
still holds (0, 0). The sector at 2077 also differs from the virgin image
after the prior round, but does not represent another orphan.

```text
687 W32    689 W1041    690 W2076 clear    691 R2076
692 W2076  SCSI 0x50a  outcome=0 dma_settled=true
693 R2050  SCSI 0x50c  bulk 0xd61 51180..51190 ms 512 B terminal=0
original   matrix error=Failed, errno=-5
clean      694 W2050 accepted, outcome=0 dma_settled=true
```

All 1,290 CDBs and 1,376 accepted/terminal records match the prefix of
A/sea2-stress-1. The original has 598 READ10, 84 WRITE10 and six SYNC10.

### 2 · OVMF · ovmf2-clean

`storagectl usb-write-fat` entered usb_new_files before any matrix round.
WRITE 75 created /mnt/HELLO.TXT at offset 96. Its only write was 41 bytes.
Cluster 20 contains exactly "Hello from SunlightOS Ring 3 USB storage!"
and 471 zero bytes. Both copies mark it EOC (0x0ffffff8). The entry still
holds (0, 0), leaving 18 reachable of 19 allocated. Changed LBAs from the
seed are 1, 7, 32, 1041, 2050 and 2068.

```text
107 W32    109 W1041    110 W2068 clear    111 R2068
112 W2068  SCSI 0xd4   outcome=0 dma_settled=true
113 R2050  SCSI 0xd6   bulk 0x2bc 36360..36360 ms 512 B terminal=0
original   write /mnt/HELLO.TXT error=Failed, errno=-5
clean      114 W2050 accepted, outcome=0 dma_settled=true
```

All 212 CDBs and 216 accepted/terminal records match the prefix of
D/ovmf2-clean-b. The original has 100 READ10, seven WRITE10 and one SYNC10.
The 2110 ms between the last two logged 512-byte completions (34250 to
36360) spans multiple calls. It cannot prove expiry of any single 2000 ms
IPC deadline. The SeaBIOS interval was only 140 ms. A/comparison also
compares both other controls. Early preflight grant numbers vary.

## Boundary and containment

In sunlight-fat/src/fat/write.rs, write_data obtains and fills the chain
before update_entry_data reads and rewrites the directory sector. There
is no other fallible operation between that read and the block write.
services/vfs_server/src/usb_volume.rs still needs STATUS, sixteen CHUNK
replies and RELEASE for a 512-byte read. A write stages 32 WRITE_PAYLOAD
calls before WRITE admission. services/sunlight-usb-mouse/src/storage_ipc.rs
logs the terminal read before client delivery and logs accepted requests
after validation. Neither publication was observed admitted, dispatched,
submitted to USB or applied. A staging attempt cannot be excluded. There
is no logged cancelled request, device failure, timeout, unresolved WRITE
DMA or evidence of an indeterminate SCSI mutation. The CDB trace records
commands. Completion evidence comes from the guest and the closed medium.

The missing quarantine diagnostic is significant. MountIo::read_block
latches a read error locally. A later mutate latch preserves that first
error without notifying twice. A failed Volume::write would instead map
to Uncertain and normally log a quarantine result before returning.
A client read failure therefore fits both traces better than a rejected
WRITE. Neither trace observes the latch directly or excludes a caller
failure while VFS was still active. Neither establishes quarantine,
final fence disposition, final FLUSH, authenticated withdrawal, lease
settlement or S5. Both hosts stopped waiting for unmounted.

Under [0A](hw-usb-11b-0a-qualification.md) a partial extension cannot
issue cleanup through a failed mount. Retention is consistent with that
rule. Retrospective knowledge that the publication never reached SCSI
does not authorize an online free. There is no evidence that a possibly
applied directory WRITE required retention here. No allocator corruption
or mirror split was found. The [2B-2](hw-usb-11b-2b-2-qualification.md)
terminal DMA path and [1A](hw-usb-11b-2b-1a-qualification.md) removal
protocol were not exercised to completion on either original.

## Seven failed attempts

| Attempt | Classification and evidence |
|---|---|
| sea2-stress | FAIL, unexplained application write failure at the round-two publication boundary above |
| ovmf2-clean | FAIL, unexplained application write failure at the first HELLO publication boundary above |
| sea4-open-new | FAIL, client reconnect signal timeout, host missed remove armed |
| ovmf2-open-new | FAIL, client reconnect signal timeout, host missed remove armed |
| ovmf1-clean | FAIL, client reconnect signal timeout, host missed contender PASS |
| sea2-hid | FAIL, unexplained pre-mount -5, no NBD hold reached |
| sea1-indeterminate | FAIL, audit line 49 required zero descriptions and refs at shutdown entry. Actual 1/1 became 0/0 before S5. Expected injected WRITE 114 timeout, outcome 17, terminal DMA settled with 16 pinned pages, retained fence, one unclean release and exit 0. Orphan 20 on this separate fault image is consistent with withheld publication. |

The three signal timeouts establish a synchronization symptom only. There
is insufficient evidence to assign host load, scheduler, IPC or harness
causality. Those three and HID each have two reads, no write or flush and
zero changed sectors. No retry replaces a failed observation.

## A second failure boundary above block IPC

There is a competing explanation that does not require the read to fail.
Native sys_write submits FileOperation::Write. In
kernel/src/ipc/vfs_registration/file.rs, expire_files marks a pending
publication failed and replied after 500 ticks at 100 Hz. The caller can
receive EIO while the service still processes the original operation.
tools/test_hw_usb_11a_1.py polls at 100 ms and breaks on USB-FAT failed.
It can stop QEMU before a late result or publication. This would leave an
interrupted extension without any FAT failure latch. The final image alone
cannot distinguish this from a local read latch.

* SeaBIOS request 656 (after the three post-create lookups inferred from
  the base sequence) starts at 46300 ms, 4890 ms before the last completion.
* OVMF request 78 completed at 31520 before the created marker. Request 79
  started at 31650, 4710 ms before the last completion.

These are USB timestamps, not syscall timestamps. Neither the file deadline
nor a particular IPC deadline can be inferred exactly from them. The
five-second path is especially relevant to fresh OVMF attempt 8. Its
STRIDE.BIN error appears **between** bulk submit and completion for READ
321 of FAT sector 32 at 39290 ms. After the preceding directory WRITE 290,
the first read started at 34230 ms. The guest was stopped without a terminal
321 record. SeaBIOS attempt 7 instead reached terminal success on READ 671
of sector 32 at 41530 ms following READ 670 at 38970 ms. It failed in round
two before allocating the cluster. Neither has a lost cluster. OVMF attempt
9 missed the F2 desktop marker after two reads with an unchanged image.
These are failures on the same workloads at different boundaries.

## Regression scope

* sunlight-fat/src/tests/fsinfo.rs models an error delivering a completed
  publication read after the data sector was written. It verifies the local
  first error, blocked further write and sync, unchanged directory, exact
  data and retained EOC in both copies.
* kernel/src/ipc/vfs_registration/file_tests.rs dispatches a real WRITE
  publication through the hosted transport, checks the tick before expiry,
  terminal errno 5 at expiry, rejected late success and no retransmission.

Both are characterization tests. Neither injects a fault into the native
series or proves which path ran historically. No before/after production
fix is claimed. Only those two test files and this report changed for 3A.
All harness copies, instrumented sources and outputs are local under A.

## Reproduction commands

```bash
d=target/hw-usb-11b-2b-3
a=target/hw-usb-11b-2b-3a
python3 "$a/inspect.py" "$d"/{sea2-stress,ovmf2-clean,ovmf1-clean,sea4-open-new,ovmf2-open-new,sea2-hid,sea1-indeterminate}
fsck.fat -vn "$d/sea2-stress.img"
fsck.fat -vn "$d/ovmf2-clean.img"
python3 "$a/compare.py"
bash "$a/series"
# Additional workers claimed disjoint attempts 2 through 10
bash "$a/more"
bash "$a/build" diag
# For i=1,2 and j=1,2,3
bash "$a/diag-case" sea 2 stress -diag$i-$j
bash "$a/diag-case" ovmf 2 clean -diag$i-$j
bash "$a/extend"
bash "$a/build-time" timing
# For i=1,2 and j=1,2
bash "$a/time-case" sea 2 stress -time$i-$j
bash "$a/time-case" ovmf 2 clean -time$i-$j
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-fat --lib
python3 tools/test_vfs_registration_host.py
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
python3 "$a/verify.py"
cargo build --offline -p sunlight-kernel
```

These describe the recorded invocations. Use a new directory for new runs.
A/single retains the original case body with a separate output directory.
A/run uses --preflight --writable --contender --fat-mode write --cpus 2,
adding --matrix stress for SeaBIOS and the original OVMF code and variable
templates for OVMF. Each attempt has a separate seeded 64 MiB image. The
first pair started sequentially. Later attempts overlapped on the host,
with fixture preparation serialized. The switch to a claim wrapper while
SeaBIOS 1 ran skipped its audit tail. It was completed separately on the
closed image with fsck.fat -vn, python3 tools/audit_usb_fat_clean.py
"$a/sea2-stress-1" 8 and CPU=2 bash "$a/reboot" sea2-stress-1 (resume 0).
No second writable boot was made on that image.

The stock ISO SHA-256 is
`85a85daee380bea00560598cad7502b26ee54f81c86123a49bd9d31a8e9f9c06`.
The first diagnostic logs transport errors and non-PENDING refusals in
Volume::send. The second adds a kernel file-expiry marker and eight seconds
of host observation after a failure. No delay precedes an application
failure. Added code, serial output and concurrent builds can affect timing.
The first timing build failed on missing relative asset paths (timing.log).
Linking the build output subdirectories and sunlight-tui in the isolated
copy allowed a retry (timing2.log).

## Timing evidence and complete attempt ledger

The strongest explanation for **each** original is expiry of the native
file call while VFS continued the extension, followed by harness termination.
A timeout here means loss of the caller's result. It does not mean the
block provider timed out or the service cancelled its work. The original
serial traces lack a file-expiry marker and stop too early to observe late
work. The evidence supports this diagnosis more strongly than a read IPC
failure but cannot exclude the latter. In particular OVMF's 2110 ms gap
remains ambiguous. Neither original establishes a production defect.

File birth and modification times (Tehran) put the historical SeaBIOS
serial stream at 12:51:14–12:52:11 and OVMF at 12:51:25–12:52:21.
D/hosted.log spans 12:52:02–12:52:31. These timestamps establish overlap
only. A/stagger reproduced the 11 s offset with the same hosted commands
starting 45 s after launch. Both passed. The warm hosted run lasted only
about two seconds. There was no attempt to induce an artificial block error.

In 3A, SeaBIOS 7 and OVMF 8 stopped in the same second during the diagnostic
build. Both 16 failures and the SeaBIOS 22 / OVMF 23 pair also coincided
with builds. A/overlap launched two timing guests per firmware and started
an ordinary offline build after 22 seconds. A/hosted.sh also ran and the
build initially waited for Cargo's lock. **All four applications failed
writing STRIDE.BIN. All four recorded expiry of op 2 (WRITE).** No
transport error was logged by Volume::send. The extra eight seconds let
the host observe the following, without replay or another application write.

| Stem suffix and firmware | File ticks start → expiry | Observed outcome |
|---|---|---|
| SeaBIOS overlap1 | 2688 → 3188 | W165 data, R166 root terminal 0, expiry, -5, process exit, then W167 root success |
| SeaBIOS overlap2 | 2661 → 3169 | W163 clear before expiry, then W165 data and W167 root after -5 |
| OVMF overlap1 | 2999 → 3500 | W206 already published 1024 bytes, subsequent write expired, last R227 |
| OVMF overlap2 | 2990 → 3491 | After -5, W195/197 allocated, W204 wrote data, W206 published 1024 bytes |

SeaBIOS overlap1 lines 3963–3990 reproduce the **same ordering at the
publication boundary** as the originals through errno -5. With continued
observation the directory sector changed after storagectl exited. The
closed images contain 512 bytes of STRIDE on SeaBIOS and 1024 on OVMF.
Mirrors agree and no allocation is lost. No shutdown credit. This is a
native reproduction of a mechanism on different writes, not an exact
reproduction of TEMP round two or HELLO. None of the four authorizes
changing the five-second bound, freeing a cluster, or retrying a request.

### Stock series

Numbering is per configuration, using fresh images throughout. The first
ten attempts were extended twice with a stop on the next failure in each
stream. There were 38 full passes among 45 numbered attempts.

| Configuration | PASS | FAIL |
|---|---|---|
| SeaBIOS 2 stress | 1–6, 8–15, 17–21 | 7, 16, 22 |
| OVMF 2 clean | 1–7, 10–15, 17–22 | 8, 9, 16, 23 |

* SeaBIOS 7, OVMF 8 and 9 are described above. SeaBIOS 16 returned
  matrix Failed during round seven before successful FAT READ 1570 was
  logged. No unused cluster. SeaBIOS 22 returned -5 after READ 36 of
  2055 before contender PASS, 31 reads, unchanged disk.
* OVMF 16 passed the writable audit including final SYNC10 525. Its fresh
  reader verified HELLO and STRIDE then returned -5 after READ 156 of
  2062 while checking seeds. SHA-256 stayed unchanged. Full case FAIL.
* OVMF 23 failed on the last extension of STRIDE after W420/422 to the
  FATs. Both mark cluster 27 EOC, still zero-filled. No subsequent clear,
  chain link or directory publication is recorded. The size remained
  3072 and 25 of 26 allocated clusters are reachable. This third lost
  allocation occurs earlier than the original two. The application error
  alone does not establish a provider failure.

A/failed-inspection and A/failed-more hold the comparisons. The seven new
stock failures are in addition to the seven preserved historical attempts.

### Diagnostic series

* diag1-1 through diag1-3 and diag2-1 through diag2-3 on both firmware
  types passed (12). The first eight timing launches, time1-1 through
  time2-2 on both firmware types, failed before QEMU. The local inspect.py
  shadowed Python's standard module. All eight fixtures remained unchanged.
  Python -P fixed the launch. The eight fresh -b attempts passed.
* time3-1 through time3-3 and time4-1 through time4-3 on both firmware
  types passed (12). These timing runs recorded no file expiry. Occasional
  op 19 statuses are REQUEST_VFS_READ during acquisition. The four overlap
  failures and two stagger1 passes are reported separately above.
* Additional invocations were `bash "$a/final-series"`,
  `bash "$a/overlap"`, `bash "$a/hosted.sh"`, `bash "$a/stagger" 1`
  and `bash "$a/quiet"`. The time-case calls used -time$i-$j-b for the
  launch retries and -time$i-$j for i=3,4 and j=1,2,3. Per-run .driver,
  .log, .status, .audit, .fsck, -reboot logs and guest directories record
  each available stage. A/verify.py checks status, audit, lease release,
  withdrawal, S5 and exit 0 on both boots, plus post-write/readback hashes.

## Repeatability and decision

**PASS for the bounded quiet series.** After the build-overlap experiments,
quiet1 through quiet10 ran sequentially within each stock configuration,
with the two streams concurrent and no qualification compilation scheduled.
All 20 passed on the first attempt. Each SeaBIOS guest verified eight
rounds (64 operations), 1985 block requests including 287 mutations and
flushes. Each OVMF base guest verified 520 requests including 58 mutations
and flushes. The clean auditor compared CDBs and successful outcomes,
final FLUSH, both FATs, exact seed and output bytes and directory inventory.
No unused cluster or unexpected mutation timeout was observed. Each released
lease 1 exactly once, confirmed withdrawal and reached guest S5 and QEMU
exit 0. A separate read-only guest verified persistence with unchanged
SHA-256 and also reached S5 and exit 0. This bounded result provides no
statistical guarantee or general host-load tolerance.

A/ledger records all 111 fresh fixture hashes and results. Of 65 stock
attempts 58 passed, seven failed. Of 38 booted instrumented attempts
34 passed, four failed. Eight further harness launches failed before boot.
The 92 passes include only runs with successful readback. The original
evidence remains separate.

Hosted results were 26 FAT and 146 registration tests passing. The broader
hosted script passed 3 controller, 26 FAT, 144 filesystem, 6 SM and 82
USB tests. VFS passed 102 with the preserved **FAIL**
`boot_root_seed_precedes_registration_and_writable_service_publication`
at file_channel.rs:108. See A/hosted.log and A/stagger1-hosted.log.
Both ownership guards returned zero references and zero growth.
The ordinary offline kernel build was restored after producing the probe
ISOs. Later ordinary builds during timing experiments also succeeded.
An intermediate rebuild did not match the previous ordinary hash. Binary
identity across builds is unverified. The final ordinary ELF matches
A/restored.sha, contains neither diagnostic marker and has SHA-256
`1a4926154f94349b2908d52bbdb0651605b5972d844734e99ddddb14635f13a8`.

| Gate | Result | Basis |
|---|---|---|
| ORIGINAL-FAILURE-1-ROOT-CAUSE | PARTIAL | File expiry followed by host stop is the leading explanation. Same boundary seen on STRIDE, no original expiry marker |
| ORIGINAL-FAILURE-2-ROOT-CAUSE | PARTIAL | Same possible mechanism, ambiguous read delivery interval, no exact HELLO reproduction |
| SEVEN-ATTEMPT-CLASSIFICATION | PASS | All seven classified including unresolved cases |
| UNUSED-CLUSTER-ROOT-CAUSE | PASS | Both allocations preceded publication. No reference was installed. Whether either mount latched before host termination remains unknown |
| NATIVE-FAILURE-REPRODUCTION | PARTIAL | Native WRITE expiry and late publication observed, exact original operations unresolved |
| PRODUCTION-CORRECTION | NOT_RUN | No demonstrated production violation justifying a change |
| DETERMINISTIC-REGRESSION | PARTIAL | Both boundary tests PASS, historical trigger unconfirmed |
| FAT-CONTAINMENT-PRESERVATION | PASS | Existing gates unchanged, no speculative free or replay. Original provider settlement unverified |
| CLEAN-RUN-ALLOCATION-INTEGRITY | PASS | Closed images and readbacks on every full pass |
| NATIVE-REPEATABILITY | PARTIAL | Ten consecutive stock passes per configuration without builds, failures under other conditions |
| SIX-CELL-MATRIX-REGRESSION | NOT_RUN | Prior coverage PASS remains historical. No production or PCI synchronization change |
| VFS-OWNERSHIP-GUARDS | PASS | Both checks passed |
| HW-USB-11C-ADMISSION | BLOCKED | Original attribution and in-flight operation disposition unresolved |
| Production and physical writable readiness | BLOCKED | No expansion of the emulator contract |

## HW-USB-11B-2B-3B — Completion qualification

Evidence root: `target/hw-usb-11b-2b-3b`. Stems below identify separate
64 MiB FAT32 fixtures, before images, guest serial and command traces,
host logs and audits. Failed or uncertain attempts are retired in place.
Only successful clean images enter a separate read-only guest for readback.
No repair or writable retry on the same image.

The existing change retains dispatched WRITE and SYNC until settlement.
Re-entry uses the original token and registration epoch. The five-second
deadline still applies before dispatch. VFS owns offsets and FAT publication.
The builds with delays use test-only source copies under the evidence root.

| Two-vCPU run | Guest hold (ms) | Observed result |
| --- | --- | --- |
| ovmf2-before | 23600–29800 | Application failed before resume. VFS success 1274 (41 bytes) rejected |
| ovmf2-clean-delay-retry | 29010–35210 | 1268 accepted once, 41 bytes, close/reopen, authenticated unmount and readback passed |
| ovmf2-media-error-delay-resume | 28570–34770 | NBD applied the directory sector then returned EIO. 1494 accepted with errno 5, zero bytes |
| sea2-indeterminate-delay-next | 43940–50140 | Withheld publication, 1425 accepted with errno 5, zero bytes. Terminal halt, reset and slot disable observed |

The hold precedes publication of HELLO.TXT's size and cluster at LBA 2050.
Both fault audits found one lease release, no accepted post-failure operation
and no clean receipt. The two trailing NBD requests in each were zero-length
flushes. The indeterminate image has one unreachable cluster per read-only
fsck. This is containment, not a clean filesystem. The clean audit counted
520 requests including 58 mutations/flushes, 26 allocated clusters, and
an unknown free-count hint. These runs reproduce the expiry mechanism;
they cannot assign an unrecorded request ID to either historical failure.

Saved host evidence: `test7` has 151 registration-harness passes.
`hosted.log` records both ownership guards at zero, 3 controller, 26 FAT,
144 filesystem, 6 SM and 82 USB passes. VFS: 102 passed, historical
`boot_root_seed_precedes_registration_and_writable_service_publication`
failed at file_channel.rs:111. Both firmware read-only preflights passed
with 64 sectors and vacant parents. Both protected boots passed poweroff
and two closed-image checks after QMP socket permission was available.
PS/2 controls passed using the archived 2B-2 current.iso.

### Concurrent descriptor replacement

`sea2-clean-race` passed the clean audit and read-only reboot. The
probe (`race.rs`, `race-setup.py`, ISO SHA-256
`62b0fe4fd8c504c7c9ce37c40b1a618abc0dc7e9a7a98046b2a3a4cb148dbc05`)
uses shared native descriptor tables. A worker used dup2 to close and
replace fd 3 with README during each operation. Serial ordering proves
both replacements after dispatch and before resume. An alias kept the
original description open for offset inspection.

| HELLO token 129 | Request | Elapsed | Reply | Original offset | README token 131 |
| --- | --- | --- | --- | --- | --- |
| WRITE | 1357 | 6630 ms | 41 bytes | 0 → 41 | 3 → 3 |
| SYNC | 1373 | 6200 ms | success | 41 → 41 | 3 → 3 |

Both replies were accepted once. CLOSE 1384 and 1385 released 131 and
129 respectively. Worker PIDs 45/46 and owner 44 were reaped. The
526 requests matched their completions. Comparing the ordered WRITE10
and SYNC10 CDBs with ovmf2-clean-delay-retry gives the same 58 commands
plus exactly one SYNC after HELLO publication. Both FAT copies matched,
fsck -vn passed, and mtools verified all four files. The alias test
does not prove last-reference closure in flight. The hosted close-order
test covers the pending close and unmount barrier separately.

### Native regressions and decision

Stock ISO SHA-256: `b1df49c94c9d63200d700b1a07944c02ba1cd8c1b996bdcf5ed68f91c79c5366`.
See `manifest`, `ledger.jsonl` and per-run .driver, .audit and .status
files. The ledger checks closed-image hashes, both shutdown records and
both readback markers for every passing clean or stress pair.

| Gate | Result |
| --- | --- |
| OVMF 2 CPU clean | PASS 10 consecutive pairs, run1–10 |
| SeaBIOS 2 CPU eight-round stress | PASS run1 and 10 consecutive pairs run3–12. Run2 passed disk audit but its readback boot missed USB PCI claim |
| Eight-round stress and reboot, SeaBIOS and OVMF × 1/2/4 CPUs | PASS 6/6, each 1985 requests, 287 writes/flushes |
| Two CPUs, both firmware types | PASS idle/open removal, idle/open replacement, in-flight removal and HID during WRITE and FLUSH |

All failed attempts remain in place. In addition to stress run2, both
initial protected boots and the first media-error launch lacked socket
permission. ovmf2-clean-delay missed contender PASS, sea2-indeterminate-delay-resume
missed the NBD hold, and ovmf2-idle-native missed remove-armed. The first
three OVMF HID audits lacked the required five bulk markers during WRITE;
the retry log reached the 96-record USB diagnostic budget that second.
This does not prove why each marker was missing. try4 passed unchanged.
Retries used fresh images. No failed audit counts toward a pass.

**HW-USB-11C admission: BLOCKED.** The reproduced delayed completion
and numeric descriptor reuse gates pass. Last-reference retirement during
a native parked operation remains unproven, and original failure attribution
is still partial. The historical hosted failure remains open. Production
and physical writable readiness remain **BLOCKED**.

### Run 1 · last-reference retirement probe

Evidence: `target/hw-usb-11b-2b-3b/` stems `last-run1`, `last-delay.*.run1`,
`sea2-clean-last*`, `last-run1.parse` and `final.*`. The probe replaces the
alias-only race with shared native descriptor tables: a worker closes the
original fd during each parked operation, and the owner reopens HELLO.TXT into
the same numeric fd before resume. `last-prep-attempt1` and
`last-prep-attempt2-killed` preserve two aborted harness preparations.

| Attempt | Result |
| --- | --- |
| sea2-clean-last | FAILED before the mount: contender PASS was written but the harness read the serial log before it was flushed. Retired in place |
| sea2-clean-last-retry | WRITE token 121 and SYNC token 124 resumed once with the original tokens and original results. Unmount then returned `EBUSY`; no clean audit or shutdown record |

WRITE request 1307 dispatched at 24880 ms; the worker wrote the replacement at
25330 ms and was reaped before the reply at 31530 ms (6670 ms operation).
SYNC request 1319 dispatched at 31650 ms; its replacement preceded the
6210 ms reply. The reopen before SYNC saw offset 41. WRITE returned 41 bytes
once, SYNC returned success once, and the HELLO cluster/entry was published
once. `fsck -vn` accepted an independent copy of the closed image, mtype
returned the 41-byte HELLO.TXT, and mdir listed both new files. The image is
conservative FAT (free-summary hint uninitialized), not a clean audit.

**Remaining finding.** The owner reopened, then closed, HELLO.TXT with the
same token from a different task identity than the one that opened it. The
service keeps the opening identity on the descriptor, so that close reports
an error, the service row stays live, and unmount is refused with `EBUSY`.
This is a reachable post-operation lifetime defect on the default
`vfs_c2e_candidate` path. No correction was applied: the kernel close
lowering should name the process that opened the description, not the task
that issued the syscall, but that change needs its own tests and a fresh
native matrix. The failed image and serial are preserved.

| Gate | Result |
| --- | --- |
| DELAYED-WRITE-BEYOND-5S | PASS for shared-table worker replacement. The alias-only run remains in `sea2-clean-race` |
| DELAYED-SYNC-BEYOND-5S | PASS for token/result association; clean unmount FAILED |
| CONCURRENT-CLOSE-AND-REUSE | PASS for WRITE and SYNC; the service-row lifetime is not closed |
| OPERATION-RESULT-ASSOCIATION | PASS: one accepted reply per original token |
| OFFSET-CONTENT-CHECK | PARTIAL: WRITE/SYNC offsets and image contents verified, no clean audit |
| NO-DUPLICATE-MUTATION | PASS for the parked HELLO operation |
| CLEAN-UNMOUNT | FAILED (`EBUSY` after final reference close) |
| INDEPENDENT-IMAGE-CONSISTENCY | PARTIAL: fsck and mtype pass on a copy; free-summary hint uninitialized |
| GENUINE-DELAYED-FAILURE | Historical PASS from the 3B media-error and indeterminate runs |
| NATIVE-REGRESSION-GATES | Historical PASS from the 3B matrix; reuse after these edits not run |
| HW-USB-11C-ADMISSION | **BLOCKED** |

The earlier matrix results remain historical evidence for the pre-edit build.
An ordinary kernel build was restored; final ELF SHA-256
`601035f17bd307a3c96729a042f803f27ca630a75efaf65e4ef505a1d09c3219`
contains no probe marker. Production and physical writable readiness remain
**BLOCKED**.
