# HW-USB-11B-1 — First native writable USB FAT filesystem

The mandatory fault-latch preflight **FAIL**ed. If a quarantine request fails to reach the provider, VFS contains the affected FAT attachment locally, but provider admission can reopen after the filesystem slot is retired. The milestone stopped at the preflight. No native image was built or booted, no USB fixture was attached, and no native filesystem mutation was attempted.

Baseline source was `0278e50534c46851d3acdcd4988388e3b3ffd760` with a clean working tree. HW-USB-11B-0A, HW-USB-11B-0C, and HW-USB-11B-0D supply the prior qualification record. The production source stayed at that baseline. This run added a hosted probe and this report.

## Original attempt before HW-USB-11B-0E and 0F

### Fault-latch preflight

The existing hosted tests ran from the current source. They exercised the FAT first-failure latch, synchronous block-device notification, provider admission logic, and VFS containment. Their uncertain parent directory-entry mutation applied 60 bytes at operation 8 and returned an error. The mutation trace was:

```text
Write(1), Write(7), Flush, Write(8), Write(9), Write(12), Write(12), Write(10)
```

LBAs 1 and 7 hold FSInfo, 8 and 9 are the FAT copies, 12 is the initialized child directory, and 10 contains the parent directory entry. Both FAT copies retained the allocated cluster and the parent entry retained the applied cluster pointer. Assertions covered zero compensating writes or cluster release, no further backend I/O through the attachment, successful description closure, and refusal to synchronize the uncertain attachment during withdrawal. With provider quarantine latched, the tests rejected raw WRITE, whole-device FLUSH, and writable lease reacquisition while preserving reads and provider retirement admission.

The native source audit located the acknowledgment gap:

1. [The VFS block adapter](../../services/vfs_server/src/directory/attachment/native.rs#L68) calls [the synchronous quarantine IPC client](../../services/vfs_server/src/usb_volume.rs#L65). On a timeout or rejection it logs the error and returns from the notification hook without establishing a provider fence.
2. [The provider handler](../../services/sunlight-usb-mouse/src/storage_ipc.rs#L389) sets the latch after validating the request. A dropped reply after that point leaves the latch set. A request that never reaches that point leaves it unset.
3. [Provider grant retirement](../../services/sunlight-usb-mouse/src/storage_ipc.rs#L470) checks pending work and manager authority, then removes the VFS slot. It does not require confirmation of a quarantine fence before removing the slot. Once the slot is absent, [provider admission](../../services/sunlight-usb-mouse/src/lease.rs#L15) has neither the filesystem reservation nor the quarantine latch to deny a subsequent otherwise authorized writer.

The added hosted probe exercised real FAT and VFS containment with a model of both IPC timeout outcomes and used the production provider admission function after modeled slot retirement. In each case the application mutation returned an error, local VFS containment held, and the description closed without further backend I/O.

| Hosted timeout case | Provider admission after modeled retirement |
| --- | --- |
| Handler ran, acknowledgment lost | WRITE and FLUSH grant requests, exclusive acquisition, WRITE, and FLUSH denied. |
| Request never reached the handler | Those admission checks returned success given otherwise valid authority. This is the fail-closed violation. |

The probe asserts the observed behavior so a green Rust test result records a reproduced failure of the safety invariant. Transport loss and slot retirement were modeled. The run did not exercise the live IPC transport or dispatch any SCSI command. The existing native USB VFS adapter explicitly remains read-only, and the previous preflight's WRITE grant covered diagnostic LBAs 2–5. Neither provides the filesystem-wide authorization required here.

## Commands and results

```sh
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-fat -p sunlight-fs -p sunlight-usb-mouse --lib -- --test-threads=1
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-sm --lib
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-fat -p sunlight-fs -p sunlight-usb-mouse --lib -- --test-threads=1 --nocapture
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
```

Baseline suites passed 25 FAT, 142 filesystem, 58 USB service, and 5 storage manager tests. The rerun with the timeout probe passed 25 FAT, 142 filesystem, and 59 USB service tests. Both VFS ownership guards reported zero Ring 0 ownership references, with zero new references in the no-growth check.

The failed attempt was the mandatory preflight's undelivered-quarantine case. There were no native attempts. Native build identity, application operation logs, authenticated block requests, USB/SCSI completion traces, image hashes, and independent host FAT checks are unavailable because execution stopped before native build and fixture preparation.

### Original attempt status

| Gate | Status | Evidence |
| --- | --- | --- |
| MANDATORY-FAULT-LATCH-PREFLIGHT | FAIL | Unconfirmed quarantine can leave provider admission open after slot retirement. |
| QUARANTINE-NOTIFICATION-FAILURE-SAFETY | FAIL | The hosted timeout probe reproduced the distinction between a lost reply and an undelivered request. |
| OPT-IN-WRITABLE-FAT-PROFILE | BLOCKED | No writable FAT profile implemented after the preflight failure. |
| ATTACHMENT-BOUND-EXCLUSIVE-OWNERSHIP | PARTIAL | Hosted provider and manager checks passed. Native milestone replay NOT_RUN. |
| NATIVE-READ-WRITE-FAT-MOUNT | BLOCKED | Preflight failed. |
| NATIVE-APPLICATION-FILE-CREATION | NOT_RUN | |
| NATIVE-APPLICATION-FILE-WRITE | NOT_RUN | |
| CROSS-CLUSTER-FILE-WRITE | NOT_RUN | |
| FILE-CONTENT-INTEGRITY | NOT_RUN | |
| FAT-METADATA-INTEGRITY | NOT_RUN | Hosted containment checked mirror retention under an injected failure. Native image consistency was not assessed. |
| FILESYSTEM-SYNC | NOT_RUN | |
| WRITE-FLUSH-ORDERING | NOT_RUN | |
| CLEAN-UNMOUNT | NOT_RUN | |
| EXACTLY-ONCE-LEASE-SETTLEMENT | NOT_RUN | |
| ORDINARY-S5-SHUTDOWN | NOT_RUN | |
| INDEPENDENT-HOST-FAT-VERIFICATION | NOT_RUN | |
| FILE-PERSISTENCE-AFTER-REBOOT | NOT_RUN | |
| NO-KERNEL-USB-DATA-PATH | NOT_RUN | |
| NATIVE-FILESYSTEM-FAULT-LATCH | NOT_RUN | |
| NATIVE-QUARANTINE-BYPASS-REJECTION | NOT_RUN | |
| READ-ONLY-REGRESSION | NOT_RUN | Prior native read-only evidence is recorded in HW-USB-11B-0D. |
| VFS-OWNERSHIP-GUARDS | PASS | Both checks passed. |
| FIRST-WRITABLE-FAT-EXPERIMENT | BLOCKED | Preflight failed. |
| FULL-WRITABLE-FAT-QUALIFICATION | BLOCKED | Preflight failed. |
| PRODUCTION-WRITE-READINESS | BLOCKED | |
| PHYSICAL-WRITE-READINESS | BLOCKED | |

## Preserved baseline limitations

Pre-login writable authorization and integrated outstanding filesystem mutation failure remain PARTIAL. Native malformed WRITE and invalid-CSW qualification remains incomplete. Quarantine is volatile across reboot. Physical DMA settlement remains NOT_RUN, and no physical power-loss durability claim was made. Native regression replays for competing writers, stale generations, read-only disconnect withdrawal, protected FAT, and ordinary-build write disablement were NOT_RUN for this milestone. Historical hosted VFS, mount-stress, TTY, and harness failures remain recorded in their prior reports.

## Changed files

- `services/sunlight-usb-mouse/src/quarantine_tests.rs` adds the hosted acknowledgment-loss and request-loss probe.
- `docs/drivers/hw-usb-11b-1-qualification.md` records this run.


## Resume after HW-USB-11B-0F

The opt-in `SUNLIGHT_USB_VFS_WRITABLE_FAT=1` mode extends the existing
provisioned QEMU profile. The authenticated VFS binds its exclusive lease
before exposing a writable FAT adapter. The provider accepts the full-volume
WRITE child and independent whole-device FLUSH child only for the bound
attachment, on the fixture identified by the existing QEMU boot record. The
raw contender keeps the diagnostic LBA 2–5 WRITE grant. Ordinary and physical
diagnostic VFS paths retain read-only USB FAT adapters.

VFS checks both child grants against the committed lease and sends file I/O
through the existing copied USB block protocol. Each filesystem WRITE is one
sector. The provider checks the relevant child grant at admission and dispatches
through the existing request-outcome and DMA-settlement path. FAT handles the
filesystem writes and their barriers. A failed or ambiguous operation poisons
the mount, and VFS never resubmits that mutation. The provider reservation
remains independently enforceable if a quarantine notification is lost.

Withdrawal moves the mount to Closing before synchronization and requires zero
open descriptions. The provider invalidates its flush proof on every accepted
mutation. It seals the exact reservation only after a successful settled FLUSH,
with no pending request, quarantine, or closed mutation transport. The seal
denies further WRITE and FLUSH before VFS revokes grants and releases the kernel
lease. VFS obtains the authenticated clean receipt while the provider fence is
still held. A separate authenticated request authorizes clearance after receipt
confirmation. If the receipt request or query cannot establish the result,
VFS sends no clearance. A lost clearance reply is resolved by a status query
that cannot clear the fence. The read-only no-mutation protocol remains separate.

The live storage-manager restart gate remains PARTIAL. VFS replacement has
hosted evidence only. USB provider replacement remains BLOCKED. The native
filesystem fault-injection gate remains NOT_RUN. The fixture is QEMU-only and
the experiment makes no physical power-loss durability claim.

### Commands and preserved attempts

Evidence directory for this resume is `target/hw-usb-11b-1-resume/`.
Current source is based on `0278e5053` with the pre-existing uncommitted
HW-USB-11B-0E and 0F changes and the changes listed below.

```sh
dir=target/hw-usb-11b-1-resume
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-usb-mouse -p sunlight-fat -p sunlight-fs -p sunlight-sm --lib -- --test-threads=1 --nocapture
rustc --edition=2021 --test kernel/src/usb_direct_grant.rs -o "$dir/controller"
"$dir/controller"
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
bash "$dir/prepare.sh" experiment
bash "$dir/build-profile.sh" writable
python3 tools/test_hw_usb_11a_1.py "$dir/writable.iso" "$dir/experiment.img" "$dir/first" --preflight --writable --contender --fat-mode write --cpus 1
bash "$dir/prepare.sh" actual
bash "$dir/build-profile.sh" writable-final
python3 tools/test_hw_usb_11a_1.py "$dir/writable-final.iso" "$dir/actual.img" "$dir/native" --preflight --writable --contender --fat-mode write --cpus 1
```

The build script runs `cargo build --offline -p sunlight-kernel` and
`tools/make_hybrid_iso.sh` with USB input and serial capture. Both profiles
set `SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1
SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_USB_VFS_READ=1 SUNLIGHT_INPUT_DIAGNOSTICS=1`.
Writable builds also set `SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_VFS_PREFLIGHT=1
SUNLIGHT_USB_WRITE_TEST=1 SUNLIGHT_USB_VFS_CONTENDER=1
SUNLIGHT_USB_VFS_WRITABLE_FAT=1`. The harness uses stock SeaBIOS, Q35, one
vCPU and one xHCI controller. It waits for the firmware handoff and Ring 3
controller claim before adding the USB disk. The fixture script runs
`mkfs.fat -F 32 -s 1`, installs both original files with `mcopy`, and checks
the closed image with `fsck.fat -vn`, `mdir`, and byte comparisons using
`mtype` before guest boot.

- `first/` **FAIL**. Kernel SHA-256
  `fa3015db158e901e0b451d5f20e0542a8ebbb81c9edae88ad0e0e658eaf797ae`,
  ISO SHA-256
  `3bd2c8e72f23ed1e39f80d40d2c656a2b4b31e7a162c4c52e44224b45499d52f`.
  The provider reserved lease 1, verified the whole-volume child grants, and
  denied the independent contender. The app verified both fixture files,
  then selected the removal branch for the new mode and timed out. The
  harness stopped the guest. The full-image comparison was identical at
  `c4d79920c27c4e0777e58c4d4544c10be0aede740db86645ad8355eb739d4424`.
  No WRITE(10) or SYNCHRONIZE CACHE command appeared. The original fixture
  and failed attempt are preserved separately.

### Resume changes

- `ipc/src/usb_storage.rs` and `kernel/build.rs` define and track the opt-in
  profile and authenticated withdrawal operations.
- `services/sunlight-sm/src/block.rs` preserves diagnostic contender scope
  while issuing the authorized attachment extent.
- `services/sunlight-usb-mouse/src/lease.rs` and `storage_ipc.rs` enforce
  child grants, settled FLUSH, sealing, receipt confirmation and clearance.
- `services/vfs_server/src/usb_volume.rs` and
  `directory/attachment/native.rs` connect the existing FAT block adapter and
  authenticated release path.
- `sunlight-utils/src/bin/storagectl.rs` uses ordinary native file calls for
  fixture readback, file creation and writes.
- `tools/test_hw_usb_11a_1.py` drives the isolated write and readback boots.
  This report preserves the historical failed reproduction above.

### Current-source preflight and native evidence

The final hosted run (`host-sealed.log`) passed 235 tests (25 FAT,
142 filesystem, 63 USB provider, 5 storage manager). The original
IPC-loss probe still reproduces the legacy no-fence result and now verifies
that production fence admission denies all 20 caller/operation combinations
in each loss case after retirement. The FAT first-failure, provider fence
retention, authenticated no-mutation withdrawal, stale identity and
competing-writer tests passed. The added seal regression verifies that a
new mutation invalidates the previous FLUSH, that the seal closes admission
and that a retained receipt alone cannot clear the fence. Both standalone
controller ownership tests and both VFS guards passed. The two guards
reported zero existing and zero new Ring 0 ownership references.

The first automated launch after the final build stopped at an evidence
filter that searched for denial in the historical no-fence trace line.
No QEMU process started. The corrected filter required 20 production
denials in each loss case. The tests and their assertions were unchanged.

Final writable kernel SHA-256
`4992f1263d7bd8603cee77a8e52b9b313a9248123e29061e888d7d21a0fb0a87`.
Final writable ISO SHA-256
`2267b276d26df7843a6f2e623c581413c6668dddc1b7f194aa0696d5b325b806`.

The exact ISO reserved PCI `00:04.0` before the legacy probe and the Ring 3
provider claimed it after firmware handoff. Runtime identities were VFS
`Peer(3, 50, 25)`, provider `Peer(9, 56, 36)` and the independent contender
`Peer(43, 92, 102)`. The provider reserved parent grant 7 and lease 1 on
controller 1, connection 3, then checked committed child generations 6
(WRITE) and 7 (FLUSH) across 131072 sectors from LBA 0. The independent
contender's acquisition returned BUSY and its WRITE and FLUSH returned
DENIED before the application started creating files. The native trace
shows only the Ring 3 controller servicing the disk and contains no
`[USB-MSC]` activity.

In `native/serial.log`, request 75 (WRITE generation 6) wrote the root
directory at LBA 2050 before `created /mnt/HELLO.TXT`. Requests 102 and 104
updated FSInfo and request 105 flushed it before FAT allocation. Requests
107 and 109 wrote FAT copies at LBAs 32 and 1041. Requests 110 and 112
initialized and wrote HELLO.TXT sector 2068, and request 114 updated its
directory entry. The app closed and reopened HELLO.TXT (41 bytes) and
STRIDE.BIN (3073 bytes), compared both byte for byte, and verified the
original README.TXT and DATA.BIN before and after the mutations.
`native/commands.trace` contains 56 WRITE(10) and two SYNCHRONIZE CACHE
commands. The host auditor matched every command in order to a successful
settled Ring 3 request and to the appropriate authenticated child grant.

```text
[USB-BLK] SYNC10 request=525 grant=7 connection=3 controller=1 lba=0 bytes=0 submission=PossiblySubmitted result=Ok(()) outcome=0 dma_settled=true
[VFS-SHUTDOWN] synchronized writable USB FAT lease=1
[USB-ATTACH] sealed grant=7 lease=1
[VFS-SHUTDOWN] revoked USB grant lease=1
[VFS-N1O] released lease=1
[USB-ATTACH] clean grant=7 lease=1 committed=true
[USB-FAT] authenticated writable receipt confirmed
[USB-ATTACH] clear grant=7 lease=1 committed=true
[VFS-SHUTDOWN] confirmed writable USB withdrawal lease=1
[ACPI] Writing S5 0x2000 to PM1a_CNT 0x604
```

Release, clean receipt commit and fence clearance each appeared once.
`storagectl usb-write-fat` and QEMU both exited 0.

### Closed-image verification

```sh
python3 "$dir/verify.py" actual native > "$dir/verify.log" 2>&1
```

The auditor ran `fsck.fat -vn`, `mdir`, and `mtype` on the closed backing
image in read-only mode. It compared all four file payloads, the mirrored
FATs, directory records, allocation chains, and every before/after sector.
`fsck.fat` exited 0 and reported the free cluster summary as uninitialized,
consistent with FAT invalidating the cached counters in both FSInfo copies.
No repair was performed.

- Before SHA-256 `71a435cec52e1d3f710371b117ee46368d380f1ab5fd483cec4feddd6e07ae04`
- After SHA-256 `4992cc90b11a3f7a91187c30fbf59d83c5c5a298d7c19d5a413602c66f064338`

Exactly 13 sectors changed. FSInfo changed at LBAs 1 and 7, FAT mirrors
at 32 and 1041, and the root directory at 2050. HELLO.TXT occupies cluster
20 (LBA 2068). STRIDE.BIN occupies clusters 21–27 (LBAs 2069–2075).
Both original directory records, allocation chains and data sectors were
identical. No other sectors changed.

### Fresh read-only boot

```sh
bash "$dir/build-profile.sh" readonly-final
python3 tools/test_hw_usb_11a_1.py "$dir/readonly-final.iso" "$dir/actual.img" "$dir/reboot" --fat-mode readback --cpus 1
```

The kernel SHA-256 was
`e45efe0d05ade6c733a257409cfed18bf769bb9ceb8aaba3745c807387d87fd2` and
the ISO SHA-256 was
`a8668d2b6d7393aea4ea5c863313b4062742b8c1d2848d99eca563129f57ab35`.
An earlier `readonly.iso` was built while the source was being corrected
and was superseded before boot. The final guest used a fresh SeaBIOS boot
with one vCPU, no writable provisioning, and a read-only QEMU backing node.
The native VFS rejected mutation with errno 30. The application reopened
both new files, verified all bytes, and verified the original fixtures.
Unmount and ordinary S5 succeeded, QEMU exited 0, and the SCSI trace
contained no mutation CDB. The full image SHA-256 remained
`4992cc90b11a3f7a91187c30fbf59d83c5c5a298d7c19d5a413602c66f064338`.

### Resume qualification status

| Gate | Status | Evidence |
| --- | --- | --- |
| MANDATORY-PREFLIGHT | PASS | 235 current-source hosted tests, two controller tests, and exact-build native contender rejected before the first file mutation. |
| NATIVE-WRITABLE-FAT-MOUNT | PASS | Authenticated exclusive VFS mount at `/mnt` with independently checked child grants. |
| NATIVE-APPLICATION-FILE-CREATION | PASS | Ordinary native exclusive create of HELLO.TXT and STRIDE.BIN. |
| NATIVE-APPLICATION-FILE-WRITE | PASS | Ordinary native writes with matched provider requests and SCSI commands. |
| MULTI-CLUSTER-FILE-WRITE | PASS | STRIDE.BIN covers seven clusters. |
| FILE-CONTENT-INTEGRITY | PASS | Exact application, host and read-only reboot payload checks. |
| FAT-METADATA-INTEGRITY | PASS | Independent mirror, directory, chain, FSInfo and full-image sector audit. |
| FILESYSTEM-SYNC | PASS | Closing VFS mount synchronized successfully before the provider seal. |
| WRITE-FLUSH-ORDERING | PASS | Final SYNC10 request 525 completed after all writes and before the seal. |
| AUTHENTICATED-MUTATED-WITHDRAWAL | PASS | Seal, verified grant revocation and release, authenticated receipt, then clearance. |
| EXACTLY-ONCE-LEASE-SETTLEMENT | PASS | One lease release, one clean receipt commit and one clearance commit in the writable boot. |
| ORDINARY-S5-SHUTDOWN | PASS | S5 and QEMU exit 0 in both successful boots. |
| INDEPENDENT-HOST-FAT-VERIFICATION | PASS | Read-only dosfstools/mtools inspection and complete before/after sector classification. |
| PERSISTENCE-AFTER-REBOOT | PASS | Fresh read-only guest verified both new files and both originals. |
| NO-KERNEL-USB-DATA-PATH | PASS | Exclusive Ring 3 owner, no incumbent USB mass-storage activity, exact SCSI correlation. |
| VFS-OWNERSHIP-GUARDS | PASS | Strict and no-growth checks both report zero findings. |
| FIRST-WRITABLE-FAT-EXPERIMENT | PASS | One successful disposable-image mutation boot followed by host verification and fresh read-only boot. |
| FULL-WRITABLE-FAT-QUALIFICATION | BLOCKED | Native filesystem fault-injection remains NOT_RUN and restart/recovery coverage remains limited. |
| PRODUCTION-WRITE-READINESS | BLOCKED | Qualification applies to the provisioned QEMU profile. |
| PHYSICAL-WRITE-READINESS | BLOCKED | Physical media writes and physical power-loss durability remain unqualified. |
