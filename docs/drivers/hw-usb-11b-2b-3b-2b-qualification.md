# HW-USB-11B-2B-3B-2B: final shared descriptor settlement

**Native settlement PASS at 2 vCPU.** The [2A probe](hw-usb-11b-2b-3b-2a-qualification.md)
asked to detach while its own README descriptor was still live. The refusal
was correct. No further production lifecycle defect was demonstrated.
Only disposable probe copies changed; the existing table ownership,
accepted-operation identities, retirement path and busy checks were preserved.

| Gate | Result | Evidence |
| --- | --- | --- |
| LIVE-DESCRIPTOR-UNMOUNT-PROTECTION | PASS | Both A guests returned -16 before close. |
| SURVIVING-PARTICIPANT-CLOSE | PASS | Owner 44 closed fd 3 after worker 45 exited and access succeeded. |
| FINAL-PARTICIPANT-EXIT | PASS | Worker 46 exited; owner 45 read and exited without closing. Controller 44 waited for status 0. |
| EXACTLY-ONCE-RELEASE | PASS | One VFS row removal per bound token: close in A, owner retirement in B. |
| ZERO-LIVE-DESCRIPTORS | PASS | After removal a weak observer reported zero strong references to each tested description. |
| CLEAN-UNMOUNT | PASS | First post-settlement request succeeded in all four guests; reopening README failed. |
| NATIVE-SEABIOS | PASS | sea2-finalA1 token 123; sea2-finalB1 token 142. |
| NATIVE-OVMF | PASS | ovmf2-finalA1 token 121; ovmf2-finalB1 token 154. |
| INDEPENDENT-IMAGE-AUDIT | PASS | Four post-S5 fsck.fat -vn and audit_usb_fat_clean.py (0 rounds) runs exited 0. Each had 26 allocated clusters, matching FAT copies and expected file bytes. |
| HOSTED-REGRESSIONS | PARTIAL | Registration 155/155; vfs-c2e-candidate shared ordering 1/1; FAT 26, FS 144, SM 6, USB 82 passed. Default VFS 105 passed; historical boot_root_seed_precedes_registration_and_writable_service_publication failed. |
| VFS-OWNERSHIP-GUARDS | PASS | audit_vfs_cutover.py --check and --no-growth exited 0. |

Each run used a fresh FAT image. After bounded worker completion polling,
the survivor sought fd 3 to zero and read Sun. In B the separate controller
used waitpid and allowed at most 1024 detach attempts, yielding only on
EBUSY. All four recorded detached attempt=0 after release. The external
harness bounded guest execution. Each serial log shows ACPI S5 and each
shutdown.json records status 0. Counts are per guest and description,
not global VFS counts or evidence for arbitrary concurrent orderings.

Evidence under target/hw-usb-11b-2b-3b/: settle/ and settleB/ wrapper
sources, finalA1 and finalB1 builds and ISOs, run directories named above
(serial.log, shutdown.json), adjacent .before.img, .img, .pre, .out,
.fsck and .audit files. Earlier failed attempts including both life1
runs remain intact. No new native failure. Hosted logs: settle-test0
through 3 (registration, both guards, default VFS), settle-suite and
settle-focused. settle-test4 selected zero tests and is excluded.
Ordinary offline sunlight-kernel build passed (settle-ordinary);
the restored ELF contains neither LIFE nor FINAL probe marker.

Six-cell regression matrix NOT RUN. HW-USB-11C and production and
physical writable readiness remain BLOCKED pending the complete matrix.
