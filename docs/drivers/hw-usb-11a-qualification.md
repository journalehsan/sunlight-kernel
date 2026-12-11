# HW-USB-11A — Read-only USB VFS qualification

**PARTIAL.** This change adds grant admission policy. A native FAT mount
and application read have not been demonstrated.

HW-USB-10C-1 requires evidence that SM issues a read lease to the attested
VFS before login, that publication keeps that lease bound to the discovered
device generation, and that removal invalidates the mount and outstanding
reads without transferring authority to a replacement. The writable
qualification gaps are independent of these three requirements.

The opt-in `SUNLIGHT_USB_VFS_READ=1` profile adds a distinct request to
the existing USB block endpoint. The provider admits only port 3 with
512-byte logical blocks and positive SCSI write-protect evidence. SM
offers information and single-sector reads inside the reported capacity
only. It binds the grant to the existing authenticated provider and client
incarnations, port, connection generation and controller generation. The
kernel derives the VFS role from its trusted service flag and active
registration, matching the process, incarnation and address space. The
issuer's diagnostic and mutation requests cannot issue grants to this role.

Changed source: `ipc/src/{block_grant,usb_storage}.rs`,
`kernel/build.rs`, `kernel/src/arch/x86_64/syscall.rs`,
`kernel/src/ipc/vfs_registration.rs`,
`services/sunlight-sm/src/block.rs`, and
`services/sunlight-usb-mouse/src/{storage_ipc,usb_mouse/storage}.rs`.

The existing native VFS FAT attachment uses a kernel-backed device lease.
The remaining integration needs a Ring 3 provider binding in that attachment
flow, publication in the existing storage inventory, and an authenticated
removal notification that withdraws the namespace through the existing VFS
lifecycle. The provider's existing stale-device and retained-result checks
alone cannot withdraw cached filesystem metadata or retire open descriptions.
No mount was published, so there are no guest identities, block or mount
traces, fixture hashes, or native attempts to report.

```sh
SUNLIGHT_USB_VFS_READ=1 cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-ipc -p sunlight-sm -p sunlight-block -p sunlight-usb-mouse --lib --features sunlight-usb-mouse/usb_write_test
python3 tools/audit_vfs_cutover.py --check
python3 tools/audit_vfs_cutover.py --no-growth
git diff --check
```

312 hosted tests passed, including VFS role separation and grant scope,
generation, incarnation and revocation checks. Both guards reported zero
findings; the whitespace check passed.

| Gate | Status |
|---|---|
| READ-ONLY-VFS-ADMISSION | PARTIAL |
| TRUSTED-VFS-SERVICE-AUTHORIZATION | PARTIAL |
| PRE-LOGIN-BLOCK-ACCESS | NOT_RUN |
| USERSPACE-BLOCK-PUBLICATION | BLOCKED |
| STORAGE-LEASE-OWNERSHIP | BLOCKED |
| READ-ONLY-FAT-MOUNT | BLOCKED |
| NATIVE-DIRECTORY-OPERATIONS | NOT_RUN |
| NATIVE-FILE-READ | NOT_RUN |
| CROSS-CLUSTER-FILE-READ | NOT_RUN |
| FILE-CHECKSUM-INTEGRITY | NOT_RUN |
| READ-ONLY-ENFORCEMENT | PARTIAL |
| CONCURRENT-FILE-READERS | NOT_RUN |
| OPEN-FILE-LIFECYCLE | NOT_RUN |
| CLEAN-UNMOUNT | NOT_RUN |
| REMOVAL-WITH-OPEN-FILES | NOT_RUN |
| REMOVAL-DURING-FILE-READ | NOT_RUN |
| STALE-MOUNT-REJECTION | NOT_RUN |
| RECONNECT-AND-REMOUNT | NOT_RUN |
| SUNLIGHT-FILES-INTEGRATION | NOT_RUN |
| NO-KERNEL-USB-DATA-PATH | NOT_RUN |
| NATIVE-FIRMWARE-CPU-MATRIX | NOT_RUN |
| FIXTURE-INTEGRITY | NOT_RUN |
| RESOURCE-SETTLEMENT | NOT_RUN |
| ORDINARY-SHUTDOWN | NOT_RUN |
| PROTECTED-FAT-REGRESSION | NOT_RUN |
| VFS-OWNERSHIP-GUARDS | PASS |
| HW-USB-11B-WRITABLE-VFS-READINESS | BLOCKED |

HW-USB-10C-1 remains PARTIAL: downstream keyboard modifier acknowledgment,
stale writable grants after reconnect, and native malformed WRITE remain
unqualified. Physical DMA settlement remains NOT_RUN; production and
physical writable storage remain BLOCKED. Prior qualification logs and
failures retain their original status.
