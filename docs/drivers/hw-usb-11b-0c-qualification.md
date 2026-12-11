# HW-USB-11B-0C — attachment-bound authority preflight

**PARTIAL. HW-USB-11B-1 remains BLOCKED.** On stock SeaBIOS/1 the registered VFS obtained two independent SM grants for one disposable attachment. The actual USB provider checked them after lease commitment. This was a no-mutation admission experiment: no WRITE(10) or SYNCHRONIZE CACHE CDB, no writable filesystem, and no physical writes.

## Native result

The runner attached a fresh read-only fixture copy after firmware preparation, controller claim and endpoint readiness. Before login the registered VFS read sector zero. StorageCtl subsequently requested a normal FAT attachment **after login**. Client authentication for grant issuance used the registered service and the live VFS → controller owner → storage manager call chain, not the shell's credentials. Pre-login writable acquisition was not demonstrated.

In the verified run VFS was Peer(3,50,25), provider Peer(9,56,36), controller 1, connection 3, source 1. VFS reserved its target and acquired the existing attachment lease. During staging, USB bound its existing reservation slot to lease 1/provider grant 5 after SM checked the VFS READ grant and the kernel's prepared lease. SM issued grant 4 (WRITE LBAs 2–5) and grant 5 (FLUSH covering all 131072 sectors); both limited to 1024 bytes, epoch 4353401647498867527. Provider handles and SM grant numbers are separate namespaces. VFS retained both SM numbers. Following normal publication and lease commitment, its next backend read checked both scopes at the provider with the same lease. No media command is implemented by this check.

README.TXT (24 bytes, FNV f230b3d8dbfc106b) and DATA.BIN (8192 bytes, FNV 4a275d4d2552d325) verified through the provider; filesystem mutation returned errno 30. Withdrawal revoked the parent and its child grants; one lease release was logged. Audit: 64 sectors read, parent Vacant with zero pending blocks, retained data and unresolved bindings. S5/exit 0. Only CDB opcodes 00/12/1a/25/28 appeared.

The first replacement attempt **FAIL**ed with errno -5: the host record allowed generation 6, but this topology reconnected at 4. Admission refused the new child grants. The correction changed only the host's expected connection. The retry rejected the stale descriptor, committed fresh lease 2 on source 2, checked new grants 7/8, verified replacement contents and released leases 1/2 once each. Both parents Vacant; 82 read sectors, the same five opcodes, S5/exit 0. The held-description removal run also withdrew and shut down, using the earlier preflight ISO. These tests did not remove a device during a submitted mutation.

Whole-image SHA-256 before and after were identical for A (`f48d7e01abe6ce9f3a71127cf9ff3aa45839ecae71c5189832352eb0870f2642`) and B (`2514f1f01736c491798499b44cbda7469efc09d2f7de5ce667c151efe0225766`). Verified ISO: `b6f2cbcf1e496a78e2eea96bfa94d37d19b468bfd4e1efc4030682906bf96d1b`.

| Gate | Status | Boundary |
|---|---|---|
| TRUSTED-VFS-WRITE-AUTHORIZATION | PASS | Separate provisioned service grant; native committed scope check. |
| TRUSTED-VFS-FLUSH-AUTHORIZATION | PASS | Independent whole-device scope; native committed check. |
| PRE-LOGIN-WRITABLE-AUTHORITY | PARTIAL | Service authentication independent of login; only READ exercised before login. |
| ATTACHMENT-BOUND-EXCLUSIVE-LEASE | PARTIAL | Existing slot bound to genuine lease; filesystem lease remains read-only. |
| ATOMIC-OWNERSHIP-ADMISSION | PARTIAL | Busy for active or retained requests; no native competing client or acquisition-timeout settlement proof for this binding. |
| NATIVE-PROVIDER-ENFORCEMENT | PARTIAL | Provider and SM validate attached scopes; no VFS hardware mutation dispatch. |
| PREEXISTING-RAW-GRANT-REJECTION | PARTIAL | Provider predicate tested; fresh rerun of archived diagnostic owner scenario, not a native contender against VFS. |
| AUTHORIZED-VFS-BLOCK-WRITE | BLOCKED | Preparation requires FAT mount and root-chain validation; a raw fixture cannot reach commitment. |
| AUTHORIZED-VFS-FLUSH | BLOCKED | Scope checked, no barrier submitted. |
| EXACT-MODIFIED-REGION | NOT_RUN | Both full images unchanged as required for preflight. |
| EXACTLY-ONCE-LEASE-RELEASE | PARTIAL | Exact normal/replacement release counts; no uncertain acquisition or writable hardware settlement. |
| REMOVAL-DURING-EXCLUSIVE-OWNERSHIP | PARTIAL | Bound preflight reservation and held descriptor, fresh replacement authority; no outstanding mutation. |
| OWNER-EXIT-DURING-IO | NOT_RUN | No owning-service termination with a mutation in flight. |
| ISSUER-FAILURE | NOT_RUN | No native attachment issuer termination/restart. |
| PROVIDER-FAILURE | NOT_RUN | No provider crash/restart while bound. |
| CONTROLLER-FENCING | NOT_RUN | No native fencing or DMA reclamation evidence for the new authority. |
| FAT-QUARANTINE-INTEGRATION | BLOCKED | Existing FAT namespace quarantine does not notify the provider of uncertain metadata. |
| QUARANTINE-BYPASS-REJECTION | PARTIAL | Existing hosted FAT containment; no shared quarantine surviving release/reconnect or reboot. |
| READ-ONLY-VFS-REGRESSION | PASS | Fresh pre-login read, real mount, file reads, clean unmount, removal and replacement. |
| VFS-OWNERSHIP-GUARDS | PASS | Both audits: zero references and zero growth. |
| HW-USB-11B-1-ADMISSION | BLOCKED | No writable filesystem lease, end-to-end quarantine or mutation settlement qualification. |

## Reproduction and scope

Artifacts under `target/hw-usb-11b-0c`: verified and replace-retry contain command.json, serial.log, commands.trace, shutdown.json and hashes.json. The failed replace directory is retained. For disposable copies of the 11B-0B FAT images:

```sh
D=target/hw-usb-11b-0c
export SUNLIGHT_USB_PROVISION=1 SUNLIGHT_USB_DIRECT_QEMU=1 SUNLIGHT_USB_FIRMWARE_QEMU=1 SUNLIGHT_USB_RUNTIME=1 SUNLIGHT_USB_VFS_READ=1 SUNLIGHT_INPUT_DIAGNOSTICS=1 SUNLIGHT_USB_VFS_PREFLIGHT=1
cargo build --offline -p sunlight-kernel
SUNLIGHT_INPUT_CAPTURE=usb SUNLIGHT_INPUT_CAPTURE_SERIAL=1 tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel "$D/verified.iso"
python3 tools/test_hw_usb_11a_1.py "$D/verified.iso" "$D/A.img" "$D/verified" --preflight --cpus 1
python3 tools/test_hw_usb_11a_1.py "$D/verified.iso" "$D/A.img" "$D/replace-retry" --preflight --cpus 1 --case replace --replacement "$D/B.img"
python3 tools/audit_hw_usb_11a_3.py "$D/verified" mount
python3 tools/audit_hw_usb_11a_3.py "$D/replace-retry" replace
```

Fresh hosted: 21 FAT, 141 filesystem, 5 SM, 51 USB library tests passed. The SM test covers absence of a bound parent, independent rights/ranges, missing provisioning, wrong role/incarnation, stale connection, cascading and duplicate release. It seeds the bound parent directly; the native guest exercises kernel attestation. The historical hosted VFS failure and unexplained cycle-14 mount-stress failure remain open. Native malformed WRITE and physical qualification remain NOT_RUN.

Fresh regressions on archived binaries: protected FAT (`test_vfs_protected_boot_poweroff.py`, 0B read.elf) passed S5 and both closed-image checks. Independent raw diagnostic WRITE/FLUSH (`test_hw_usb_06.py`, 0B lease.iso, --reconnect --future --authority --runtime --takeover --cpus 1) and transport-disabled ordinary guest (10B ordinary-current.iso, --future --authority --issuer-loss --runtime --takeover --cpus 1) passed. Their CDBs and media comparisons are separate from VFS.

Changes for 0C: ipc/src/{block_grant,usb_storage}.rs, kernel/build.rs, kernel/src/{arch/x86_64/syscall,vfs_n1j_test}.rs, services/sunlight-sm/src/block.rs, services/sunlight-usb-mouse/src/{lease,storage_ipc}.rs, services/vfs_server/src/{usb_volume,directory/attachment/native}.rs, tools/test_hw_usb_11a_1.py and this report. Earlier working-tree changes retained. No automatic retry of uncertain mutations or changes to hardware settlement. Retire any uncertain qualification fixture until independent verification and explicit readmission; no persistent quarantine is implemented.
