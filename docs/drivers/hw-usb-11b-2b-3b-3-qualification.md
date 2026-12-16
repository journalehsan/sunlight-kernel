# HW-USB-11B-2B-3B-3 — Native admission review

**HW-USB-11C is BLOCKED.** The six configurations were exercised. A failed
contender handshake prevents a clean writable qualification. No production
change or repair. All new evidence is under `target/hw-usb-11b-2b-3b-3/`
(D); earlier sibling directories are historical only.

| Gate | Status | Scope |
|---|---|---|
| BUILD-PROVENANCE | PASS | Source, profile, embedded ELF and fixture manifests below. |
| NATIVE-READ-MATRIX | PASS | SeaBIOS and OVMF 1/2/4, all six mount audits passed. |
| NATIVE-WRITABLE-STRESS-MATRIX | FAIL | Five clean pairs passed; OVMF 1 failed before the writer. All six stress image audits passed; five reboot pairs passed. |
| NATIVE-FAULT-MATRIX | PASS | Both fault classes passed in all six cells. |
| NATIVE-DETACH-MATRIX | FAIL | 28/30 passed; two attempts never reached removal. |
| NATIVE-REPEATABILITY | PASS | Ten consecutive paired boots each for SeaBIOS 2 stress and OVMF 2 clean. |
| AUTHORITATIVE-OPERATION-COMPLETION | PASS | Two delayed WRITE/SYNC pairs, exact accepted replies. |
| SHARED-DESCRIPTOR-LIFECYCLE | PASS | Focused two-core probes on both firmware paths. |
| EXACTLY-ONCE-RELEASE | PASS | Bound tokens in explicit close and final exit probes only. |
| RESOURCE-SETTLEMENT | FAIL | OVMF 2 stress reboot returned EBUSY on withdrawal. |
| INDEPENDENT-IMAGE-AUDITS | PARTIAL | All stress and focused audits passed. Five HID audits failed their trace check. |
| REBOOT-PERSISTENCE | PARTIAL | Five clean pairs passed. OVMF 2 stress bytes verified, unmount failed. |
| ORDINARY-BUILD-REGRESSIONS | PASS | Both ordinary PS/2 and protected virtio disk controls passed within their respective profiles. |
| HOSTED-REGRESSIONS | PARTIAL | Default VFS FAIL (historical); other listed suites PASS. |
| VFS-OWNERSHIP-GUARDS | PASS | Both zero. |
| HW-USB-11C-ADMISSION | BLOCKED | Withdrawal, HID evidence and incomplete detach/contender outcomes. |
| PHYSICAL-WRITABLE-READINESS | BLOCKED | Hardware NOT_RUN. |
| PRODUCTION-WRITABLE-READINESS | BLOCKED | Independent production qualification NOT_RUN. |

## Identity and replay

Dirty HEAD 4645bf4c8fcd4b4445be034b71e317370b944b89, 0.3.10431-alpha.3,
rustc 1.98.0-nightly (8954863c8), offline debug x86_64-unknown-none.
D/source.sha records working files before this report; manifest SHA-256
6dce55e3f420bb6c8b65969b8f44544e171eda60a3eccebdde4a8a44aa932a09.
D/build and profiles record flags; ordinary uses no USB overrides.
D/{ordinary,read,readback,write,fault}.sha record kernel and build-output
digests (ordinary ISO in embedded.tsv). Build cache binaries are not
necessarily the embedded payloads. D/matrix.log records each returned
driver status, including failures. Per-stem .pre includes virgin hashes;
command.json, serial.log, hashes.json and shutdown.json where produced.
Do not infer a pass from a missing status or an unfinished job.

QEMU 11.1.4, SHA-256:

- bios-256k.bin b7dea28b1ab93d43f427232f5f6ab07c828fd97765d9b1daaf1b1712b39946e2
- OVMF_CODE.4m.fd cbabb20bb33d960f9106e0d76cd0668000ffc5bbcc2de3717eb4db7806532801
- OVMF_VARS.4m.fd 5d2ac383371b408398accee7ec27c8c09ea5b74a0de0ceea6513388b15be5d1e

## Final evidence

D/identity.py produced payloads.tsv (SHA-256
89a7c4f921c4d76f1f5dda78a31261aeb62feb8dba4ca05282b0be42796907cc),
including per-profile kernel and ISO digests, embedded ELF offsets,
lengths through section tables, hashes and identifying strings. Strings
are hints, not unique identifiers. This supersedes preliminary cache
comparisons. D/all-fixtures.tsv covers 256 images, digest
c00d9fb8d0283676e50c49aeddc250b562ab3f3c21978cf329154dba10ea8a87.
D/ordinary-final restored the unwrapped ordinary build, kernel SHA-256
701dfd8900f139e8f260811a722cbbcbfd0fd5d8d8e188ea93e55c36408bc3c0.
The earlier ordinary control ELF was separately built. No binary
reproducibility claim. D/probe-build records isolated instrumentation.

S = SeaBIOS, O = OVMF. P = PASS, F = FAIL. Clean, matrix and stress
include a separate read-only boot. HID includes the strict trace audit.

| Profile | S1 | S2 | S4 | O1 | O2 | O4 |
|---|---|---|---|---|---|---|
| Read, one-round matrix | P | P | P | P | P | P |
| Clean | P | P | P | F | P | P |
| 64 operations | P | P | P | P | F | P |
| HID during WRITE and FLUSH | F | F | F | F | P | F |
| Media error, indeterminate | P | P | P | P | P | P |
| Idle detach | P | F | P | P | P | P |
| Idle replacement | P | P | P | P | F | P |
| Open, open replacement, in-flight | P | P | P | P | P | P |

D/matrix.log contains 96 outcomes. The 24 initial socket cases were
blocked before guest evidence by Unix listener permissions. D/socket.log
records fresh -socket attempts, including both containment audits and
flight withdrawal. Both protected controls similarly failed QMP bind;
both -socket controls passed guest poweroff and two closed-image checks
using read.elf. Ordinary PS/2 controls used ordinary.iso. D/pairs checks
both shutdown statuses, verified HELLO/STRIDE and unchanged remount
digests in repeat1–10. These passes do not erase failures elsewhere.

## Focused two-core results

D/{sea,ovmf}-2-b2-race: WRITE/SYNC request/token pairs 1386/137,
1401/141 and 1296/119, 1306/122 respectively. WRITE held 26330–32530
and 26000–32200 ms; SYNC used the 6200 ms hook. Both final closes
and fd reuse occurred between dispatch and reply per guest. Accepted
results were 41 bytes once and SYNC success once, with one competing
close winner and post-reap seek to zero. Independent clean audits passed.

D/{sea,ovmf}-2-settle: live unmount -16, survivor read Sun at zero,
tokens 129/130 released by close. In settleB both token 131 rows
were released by exit after the opener was reaped; controller waited
for owner 45. Each tested release recorded refs=0 and first subsequent
detach succeeded. All four audits passed. These scoped observations
do not prove settlement for the failed stock reboot.

## Failure ledger

sea2-idle: USB-BLK-CLIENT Denied, application -5 before remove armed.
ovmf2-idle-new: no expected USB PCI claim. Neither proves detach or
replacement isolation. Cause unresolved. Five -hid-socket guest runs
reached post-run audit but failed the exact 11212 HID slot sequence
within a held request. Only O2 passed. This fails the overlap evidence
requirement; it does not by itself demonstrate lost physical input.
Preserve events.jsonl, serial and images. No assertion was weakened.

D/ovmf2-stress.audit PASS: 1985 requests, 287 mutations/flushes.
The readback boot verified HELLO (41), STRIDE (3073) and both seeds,
then reported -16 instead of unmounted (storagectl.rs:545, UNMOUNT).
This is a guest failure, not just a missing harness marker. The busy
resource and whether it would settle later are unknown. No successful
S5 on that boot. Retire the fixture; post-reboot SHA-256 still matches
491ff525fc80256af5f84e23c9a1f39bec2db8059bfb50f75071f3fb3f9aeb93.
Do not assume a recurrence of the earlier descriptor defect.

D/ovmf1-clean.log missed USB-CONTENDER result=PASS. Serial 1834–35
shows the contender launch; 3938 records reconnect signal timeout.
The waiter needs /tmp/usb-vfs-bound before testing denial. The log
does not establish why the handoff failed or that competing mutations
were admitted. No demonstrated production defect or proven harness cause.
Retired without reboot; before and after SHA-256 both
3667357135ddd2df99e052fb1f436157b0a9ac0fd75f754cbd775e43d5d63338.

[3](hw-usb-11b-2b-3-qualification.md) sea2-stress and ovmf2-clean
remain unexplained: allocated data without directory publication.
[3A and 3B](hw-usb-11b-2b-3a-qualification.md) demonstrated the
five-second accepted-operation deadline defect separately. Its correction
does not establish the cause of either original interruption. Preserve
the [cross-thread](hw-usb-11b-2b-3b-1-qualification.md),
[opener exit](hw-usb-11b-2b-3b-2-qualification.md),
[live README](hw-usb-11b-2b-3b-2a-qualification.md) and
[settlement](hw-usb-11b-2b-3b-2b-qualification.md) records separately.
Any production correction requires new provenance and replay of all
profiles, lifecycle probes, repetitions, ordinary and hosted checks.

## Hosted and ordinary evidence

D/test0 registration 155 passed. D/test1 and test2: audit_vfs_cutover.py
--check and --no-growth zero remaining/new. D/test3 FAT 26, FS 144,
SM 6, USB mouse 82 passed. VFS 105 passed, one FAIL:
boot_root_seed_precedes_registration_and_writable_service_publication.
D/focused vfs-c2e-candidate shared_open_exit_and_close_orderings_settle_one_backend_handle
1 passed. D/test4 ordinary build, ordinary.log and current/1cpu-ordinary
show desktop readiness and shutdown requested through ACPI S5.
