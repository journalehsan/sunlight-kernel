# HW-USB-11C-4A — Desktop filesystem access (2026-12-14)

**BLOCKED for desktop mutations.** The admitted FAT attachment was writable.
The three Files actions needed permission to create under /mnt. The ordinary
user policy deliberately returns EROFS there. This is not evidence of a FAT
fault, a read-only remount or a production defect.

## Authority trace

1. Storage manager (`services/sunlight-sm/src/block.rs`) controls the
   whole-device grant. VFS (`services/vfs_server/src/usb_volume.rs`) requires
   the writable profile and matching binding, checks scopes and gates block
   writes. Read admission does not supply write authority.
2. Public StorageCtl inventory is discovery. The mount row identifies the
   attachment but does not advertise caller rights or effective write mode.
   In `ipc/src/storage.rs` and `kernel/src/arch/x86_64/syscall.rs`
   (has_storage_admin, sys_storage_ctl, open and namespace forwarding),
   administration requires UID zero **and** StorageAdmin on the current
   process. Launching the root-only storagectl helper does not transfer its
   authority to Files. Login, mount success and choosing Paste are not grants.
3. VFS `services/vfs_server/src/directory.rs` checks namespace mutations
   and guarded creation using authorize_write. For a missing destination,
   `sunlight-fs/src/vfs/anchored.rs` resolves the leaf and calls the guard
   before exclusive creation. The user decision in `sunlight-fs/src/policy.rs`
   permits tmp, eligible home trees and owner-specific data. Even root's
   home privileges exclude /mnt. VFS supplies no scoped capability or UAC
   approval; the policy's UAC runtime branch covers /run. The separate
   mounted-runtime exception requires storage administration. The result
   is DeniedImmutableRoot → ReadOnlyFilesystem → errno 30.
4. Limit: existing non-truncating write opens use mode checks and do not
   universally invoke the create guard. This is not a session consent
   mechanism. No inference of universal write denial or attempt to modify
   existing seed data through that path.

## Evidence and gates

Historical [11C-4](hw-usb-11c-qualification.md) evidence in
`target/hw-usb-11c-4/`: SeaBIOS and OVMF, Q35, two vCPUs. Both attempt 4
serial logs contain three mutation denials and authenticated writable receipt.
All attempts retained. New native runs and full matrix NOT_RUN because the
required desktop authorization path is absent.

| Gate | Result | Scope |
|---|---|---|
| DESKTOP-ACCESS-CONTRACT | PARTIAL | Ordinary reads and local writes supported; no removable session write contract. |
| EROFS-ROOT-CAUSE | PASS | Policy explains folder, paste destination and text creation denials on both guests. |
| EXISTING-AUTHORIZATION-SUPPORT | BLOCKED | No supported user delegation for these actions. |
| APPLICATION-ACCESS-POLICY | PASS | Observed refusals match policy. Files retains ordinary filesystem access only. |
| READ-ONLY-ENFORCEMENT | PARTIAL | Read profile and scope gates preserved; prior read-only images unchanged. New negative GUI probes NOT_RUN. |
| WRITABLE-QEMU-DESKTOP-ACCESS | BLOCKED | Admission PASS; effective mode presentation incomplete. Open and Unmount do not indicate writability. |
| GUI-FILE-OPERATIONS | PARTIAL | Prior creation and inbound copy FAIL as operations, correctly reported with unchanged listing. Attempt 5 outbound copy and editor reopen PASS on both. Authorized USB mutations BLOCKED; rename/delete NOT_RUN. |
| RESOURCE-SETTLEMENT | PASS | Prior attempts 4/5: sync, withdrawal, lease release, absent mount, zero descriptions/refs, vacant parent, S5 and host exit 0. No changed-volume claim. |
| INDEPENDENT-FAT-AUDIT | PASS | Four historical clean fsck.fat -vn reports; all four hashes rechecked against pristine 460f03f404a569e2dc1a125253690d73797a5141ae5101aa2240d0152792570b. |
| REBOOT-PERSISTENCE | BLOCKED | No successful USB mutation to replay. |
| REQUIRED-ARCHITECTURAL-DEPENDENCIES | BLOCKED | Review and implementation required below. |

## Proposal for review only

Have a trusted session owner convey explicit consent for a verified principal,
mount incarnation and operation set to VFS. Intersect consent with live SM
admission, filesystem support and normal permissions. Enforce on resolved
objects, both rename endpoints and existing descriptors; invalidate on
logout, revocation, withdrawal or replacement. Never key rights by /mnt alone.
Expose caller-effective operations separately from media mode, including
unknown and unsupported states. Files should refresh on identity changes and
report authoritative results. No raw access, administration or broader
admission. Formatting disabled. Physical and production writes BLOCKED.

## Regression evidence

`target/hw-usb-11c-4a/`, offline hosted x86_64 Linux: Files native-svg
34 PASS, one ignored (files); SM 6 and UI 278 PASS (services). Default VFS
105 PASS, historical boot_root_seed_precedes_registration_and_writable_service_publication
FAIL (services). libc file_ops 9 PASS including reservation and write failures;
copy correction preserved. Full libc PARTIAL (libs): 128 passed, secret_store
default_options_are_private_and_bounded and path_policy_rejects_traversal_and_staging_names
still outstanding after 60 seconds. Service suites ran separately.
Both audit_vfs_cutover.py --check and --no-growth PASS (check, growth).
Ordinary cargo build --offline -p sunlight-kernel PASS (ordinary).
