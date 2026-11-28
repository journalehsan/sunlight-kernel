# VFS-C2J2B automatic USB service publication

The opt-in `vfs_c2j2b_candidate` feature adds boot-discovered USB MSC parents
to the existing authenticated ownership authority and init's existing
`storagectl fstab` pass. Production defaults retain their previous routing.
Automatic USB publication is **PASS** in the isolated guest. Overall status
is **PARTIAL** while the unchanged gates block ordinary boot.

## Discovery and publication

USB discovery registers each supported xHCI storage controller's LUN and
validated partition aliases in the existing storage registry. The candidate
examines every supported boot-discovered parent using its registered
geometry and fstab policy. The existing C2J2A explicit fixture
remains available under its original features.

A configured GPT selection must resolve to one eligible bounded extent on
the parent. The configured path must match exactly. An unconfigured
reservation requires one eligible FAT extent, whether GPT, MBR or a raw
volume at LBA zero. Reservation requires a successful USB flush. A flush
failure leaves the discovered rows visible and their transport unavailable,
so a present configured volume still fails readiness. Controller DMA remains
pinned. The first USB disk outside the reservation remains eligible for the
existing legacy manual path.

The C2J1B implicit pass selects only one reserved source at `/mnt`. Two
eligible reservations suppress implicit publication, including across
transport types. Configured FAT entries claim the implicit target and the
existing first-disk partition precedence is preserved. The configured pass
continues to apply all entries and uses the existing required and optional
semantics. Independently started TTY does not depend on fstab success.

Reservation precedes init and fences the physical parent and all aliases
from legacy construction. The existing authenticated VFS registration binds
the USB disk, media identity and transport to the reserved parent. StorageCtl
requests FAT preparation for the selected source and target. The service
uses the authenticated bounded lease and publishes by consuming the exact
preparation receipt. An accepted N1D commit precedes the fstab success
diagnostic. A failed preparation settles its lease, and a publication error
uses the existing receipt abort path. Unmount and explicit reattachment
continue to use the existing transactions. The native observer waits for
Linux to acknowledge withdrawal before each reattachment.

USB and VirtIO have separate registry parents, lease state, DMA and mount
incarnations. USB removal invalidates the old parent and aliases before
controller reset. The kernel returns the DMA pages only after confirmed
reset. Each native reset test checks physical frame ownership before and
after return and measures the free-page delta while holding the PMM lock.
A physically attached replacement remains outside admission until a new
boot discovery. Runtime USB hotplug discovery is outside this milestone.

## Constructor and guard accounting

The pre-existing USB automatic legacy producer was the configured GPT pass
in init's `storagectl fstab`, via `legacy_storage_ctl`. Eligible USB GPT
requests now dispatch to the authenticated service. The implicit GPT, MBR
and raw USB cases extend the existing C2J1B producer. They previously had no
implicit USB producer. USB discovery itself probed block geometry and
partition tables and did not construct FAT.

| Historical finding | Remaining source scope |
| --- | --- |
| `storage::mount` | Manual USB raw, MBR and GPT outside reservation, legacy fstab dispatch for unreserved sources where existing policy permits it, unreserved VirtIO manual/fstab dispatch, and the early fencing probe. |
| `linux_procfs::mountinfo_snapshot` | Legacy Linux topology. Service-owned USB and VirtIO use authoritative mount snapshots. |
| `sys_linux_statfs` | Legacy Linux capacity. Service-owned mounts use the existing service capacity route. |
| `process::mmap::sys_mmap` | Legacy readable descriptions. Service-backed mappings continue through the existing service path. |

The borrowed bootstrap FAT share, persistent boot FAT in `init_kernel_vfs`,
first-disk probe and storage qualification remount retain their source
constructors. Candidate-path retirement removed no global constructor.
The unchanged final-removal and no-growth audits both **FAIL** with 71
references and the same four historical findings before and after. Their
complete outputs compare byte-for-byte. Ordinary guarded boot is **BLOCKED**.
The historical C2C checksum verification remains **BLOCKED** by the missing
original manifest.

## Isolated native qualification

The runner uses one vCPU, 2 GiB and disposable USB and VirtIO images, with a
separate read-only boot disk. The initial attachments in successful cases
come from init. The checked-in runner verifies transaction ordering, parent
and lease identities, exact mount targets, both StorageCtl inventories,
Linux mountinfo and statfs, duplicate and conflicting requests, independent
withdrawal and reattachment, and fail-closed service retirement. The mixed
fixture powers off before independent `fsck.fat -n` and exact payload checks
on each extracted FAT volume. It also checks changed FAT sectors, GPT
metadata and the read-only boot digest.

| Native check | Result |
| --- | --- |
| Implicit USB GPT, MBR and raw FAT | **PASS**. Commits preceded success diagnostics. The raw lease began at LBA zero. Each closed image passed read-only FAT and exact seed checks. |
| Two independently discovered USB controllers competing for `/mnt` | **PASS**. Both reserved; neither published. |
| First VirtIO partition competing for `/mnt` | **PASS**. The legacy boot partition kept precedence, the USB parent remained reserved, and both images stayed unchanged. |
| Configured USB and VirtIO GPT pair, unknown and populated FSInfo | **PASS**. Initial publications were automatic. Both mounts passed authoritative inventory, Linux mountinfo and statfs, duplicate and conflict rejection, withdrawal, reattachment, persistence and service retirement. |
| Malformed implicit USB and malformed configured parents in each direction | **PASS**. The malformed lease was released without a commit. In each configured pair the healthy parent committed, TTY started, and init reported degraded readiness. |
| Physical USB disconnect and replacement after automatic publication | **PASS**. The retired incarnation and aliases were fenced, the old descriptor rejected I/O, and VirtIO remained usable. The replacement image digest stayed unchanged. |
| Injected second-parent publication failure | **PASS** in the hosted compensation test. Native injection is **NOT_RUN**. |

The mixed fixture verified `KEEP.TXT` on each parent and wrote
`A.TXT` and `ALIVE.TXT` with `physical-parent-A`, and `B.TXT` and
`BLIVE.TXT` with `physical-parent-B`. It checked those exact bytes on
the closed images. The malformed fixtures verified the healthy volume's
seed and FAT structure and the malformed volume's unchanged digest.

The mixed fixture retains 20,480 bytes of USB DMA and 20,480 bytes of
VirtIO DMA independently. The two normal retirements settle with zero
commands and mapping users and retain their transport buffers. The
disconnect and physical replacement fixtures return five USB pages
(20,480 bytes) after confirmed reset, leaving zero USB DMA retained.
VirtIO remains usable and withdraws independently. Forced in-flight xHCI
timeout and reset failure are **NOT_RUN**.

The focused storage and transport suites passed 420 tests, the service
suite passed 98, registration passed 121, automatic selection passed three,
and the parallel descriptor suite passed all 21. Production, candidate
and compressed-resource kernel release builds passed. Fresh C2J1B
automatic two-VirtIO and C2J2A explicit USB/VirtIO replays also passed.
The dedicated historical C1E10–C1E12 guest matrices were **NOT_RUN** in
this milestone. The mixed case exercised the shared publication and
settlement paths.

The [results index](vfs-automatic-usb-service-publication-results.json)
records individual dispositions, logs, native measurements and preserved
failed attempts. The first implicit verifier runs used a stale embedded
StorageCtl binary and failed on the diagnostic label. The first configured
malformed-pair fixture omitted the target directories from its service
image. The reruns passed. The first explicit replay build referenced a
missing service ELF and passed after correcting the fixture path.

## Reproduction

Build and embed StorageCtl before building the fixture kernel.

```bash
flags='-C link-arg=-Tservices/user-space.ld -C relocation-model=static -C target-cpu=x86-64-v2 -C no-redzone'
RUSTFLAGS="$flags" cargo build -p sunlight-utils --bin storagectl --release
```

Follow the [C2J1B service build](vfs-automatic-virtio-service-publication.md)
with `vfs-c2j1b-native-test` on the service and `vfs_c2j2b_native_test` on
the kernel. Set `SUNLIGHT_VFS_C2B_PCI=00:0a.0,00:0c.0` for the boot and
VirtIO functions. Run `tools/test_vfs_n1h.py --c2j2b-usb --c2j1b-native
--fsinfo unknown --kernel <fixture-elf>` and repeat with populated FSInfo.
For physical removal replay, build the service with
`SUNLIGHT_VFS_C2J2A_USB_UNPLUG=1` and add `--c2j2a-usb-unplug` or
`--c2j2a-usb-replace` to the runner.

For implicit USB cases use the `vfs-c2i1-candidate` service and
`vfs_c2j2b_candidate` kernel with `--c2j2b-usb --c2j1b-implicit` and one
of `mbr`, `gpt`, `raw` or `invalid-mbr`. Add `--c2j2b-ambiguous` to the
implicit MBR case to attach two USB candidates. Use
`--c2j2b-boot-precedence` to give the read-only first disk an eligible MBR
partition. For the configured
malformed pair, use the native mixed kernel and service so the fixture has
both mount target directories. Run the mixed fixture with
`--c2j2b-invalid-parent a` or `--c2j2b-invalid-parent b`.
