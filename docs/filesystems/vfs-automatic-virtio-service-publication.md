# VFS-C2J1B automatic VirtIO service publication

**PASS** for automatic service-owned publication in the isolated guest.
Overall acceptance is **PARTIAL** while the ordinary ownership guard blocks
boot. The opt-in kernel feature `vfs_c2j1b_candidate` enables implicit publication
during the existing init `storagectl fstab` pass. The pass continues to resolve
configured GPT PARTUUIDs against the authoritative storage registry. The new
StorageCtl operation returns the reserved source for the single implicit
`/mnt` target. Ordinary boot still uses the existing ownership gate.

## Selection and ownership

| Automatic source | Selection and target |
| --- | --- |
| Configured GPT on a reserved non-boot VirtIO parent | The exact PARTUUID, bounded registry extent and configured target. Separate parents can publish to separate configured targets. Multiple configured extents on one parent and ambiguous PARTUUIDs are refused. |
| Unconfigured GPT or MBR on a reserved non-boot VirtIO parent | One eligible registered extent on the parent and one reserved source for the implicit `/mnt` target. |
| Raw FAT on a reserved non-boot VirtIO parent | The parent row at start LBA zero and the registered capacity, with the same implicit `/mnt` selection. |
| First VirtIO boot device | The existing boot share and persistent FAT policy, including `/boot`, trusted `/state`, and the historical first-disk partition case. Its PCI function cannot become an authenticated non-boot reservation. |
| Other VirtIO and USB | Existing discovery and manual behavior. The implicit pass considers only designated, reserved VirtIO parents. |

The existing allowlist, disposable marker, block geometry, flush and write
requirements govern reservation. A configured fstab claims the `/mnt`
subtree, so the implicit pass adds no mount when a configured FAT entry
exists. A first-disk partition with precedence under the existing
reservation policy retains its boot path. Invalid fstab, multiple eligible
implicit sources, and the runtime storage test's automatic-mount exclusion
suppress implicit selection.

Startup discovers and registers physical devices and their aliases, then
reserves their transports before any competing legacy filesystem attachment.
The authenticated VFS registration binds each transport. Once init has
retained root metadata, it launches the existing privileged fstab pass.
StorageCtl submits the selected source and target for preparation. The
service validates the root-owned empty target and constructs FAT over the
authenticated bounded lease. The client publishes using the exact returned
receipt and reports success after the commit acknowledgement. Publication
error aborts that receipt through the existing compensation path. A
reapplication checks for the exact source and target before attempting a
transaction.

The required-versus-optional rules come from the existing fstab policy.
`nofail` permits an absent entry. A present but unmountable configured entry
still blocks readiness. The implicit `/mnt` attempt is optional and runs
before init continues its ordinary service loop. The exact bootstrap
fstab launch retains its existing admission exception, and TTY uses its
independent startup path. The transaction is scoped to one parent, source,
lease, caller and mount incarnation. Legacy fencing stays installed on all
aliases when the authenticated service retires.

## Constructor accounting

The implicit non-boot GPT, MBR and raw cases now reach service-owned FAT
through the startup coordinator. Configured GPT publication already used
the fstab transaction when the C2I1 reservation succeeded. The legacy
constructors remain visible at their original source sites, and no eligible
reserved source reaches them. The previous candidate exposed the unconfigured
reservations to manual StorageCtl without a startup producer.

The first-disk probe and borrowed boot-share constructor are in
`init_block_and_fat`. The persistent first-disk constructor is in
`init_kernel_vfs`, and the partition remount constructor belongs to the
storage qualification. `legacy_storage_ctl` still calls `storage::mount`
for manual and fstab requests that reach the unreserved legacy path,
including supported USB raw, MBR and GPT media. USB still depends on
the kernel transport and FAT backend.

| Historical finding | Disposition |
| --- | --- |
| `storage::mount` | Open for unreserved manual/fstab, USB and the early fencing probe. |
| `linux_procfs::mountinfo_snapshot` | Open for legacy Linux topology. |
| `sys_linux_statfs` | Open for legacy Linux capacity. |
| `process::mmap::sys_mmap` | Open for legacy readable descriptions. |

The unchanged VFS final-removal and no-growth gates both **FAIL** before and
after, with 71 references and the four historical findings. The D35 ownership
audit also **FAILS** on its pre-existing `timer_server` and
`sunlight-swapd` independent-fallback findings. The C2C checksum is
**BLOCKED** by the missing original manifest.

## Isolated qualification

The dual GPT fixture uses one vCPU and 2 GiB. Its initial publications come
from init's fstab pass. The observer checks both authoritative inventories,
Linux mountinfo and statfs, then runs the existing bidirectional withdrawal
and explicit reattachment sequence. Linux acknowledges withdrawal before each
reattachment. After service retirement the fixture checks the fail-closed
paths and verifies closed images separately. The single-parent runner checks
the implicit producer and includes a malformed FAT BPB to exercise native
preparation compensation. Hosted coverage injects a publication conflict on
a second parent while the first remains committed.

| Check | Result |
| --- | --- |
| Configured GPT pair, unknown and populated FSInfo | **PASS** in both variants. Both initial transactions committed before their fstab success diagnostics. |
| Implicit GPT, MBR and raw FAT | **PASS**. All three reached `/mnt` through init. The raw source used LBA zero. |
| Malformed MBR FAT volume | **PASS** for compensation. The optional startup attempt reported failure, released its lease with zero pending commands and mapping users, and init completed the pass. |
| Publication conflict while an unrelated mount is committed | **PASS** in the hosted service test. Native injection of a second-parent publication failure is **NOT_RUN**. |
| Two-parent uncertain transport settlement | **NOT_RUN**. Native retirement exercised confirmed flush and settlement. |
| Ordinary guarded boot | **BLOCKED** before QEMU by the unchanged ownership gate. |

The two-GPT runs measured **20,480 bytes** of retained DMA on each transport
and **40,960 bytes** in aggregate. The same queue and bounce addresses were
observed at retirement. Both parents retired with zero live leases,
attachments, commands and mapping users. The guest checked zero global
service description rows and references before shutdown. This accounting
covers installed bindings. The single-parent cases retained 20,480 bytes.

After guest-initiated poweroff, `fsck.fat -n` passed on both extracted
volumes in each FSInfo run. The verifier checked the per-parent seed and
write payloads, changed FAT sectors, GPT metadata on both ends of each disk,
and the read-only boot disk's SHA-256. The first failed attempts are retained
with their serial logs and fixture diagnostics.

Fresh C2J1A-Native and C2B replays passed with both FSInfo variants.
C2B preserved the corrected withdrawal acknowledgement and the existing
C1E10–C1E12 publication, persistence and mmap checks. The focused storage,
transport, FAT, filesystem and IPC suites passed 420 tests. The service
suite passed 97, registration passed 121, and the parallel descriptor
suite passed 21. Production, candidate and compressed-resource kernel
release builds passed.

## Reproduce

Build the embedded `storagectl` before the kernel and use the existing
isolated ISO runner. The boot BDF is deliberately included in the allowlist
to exercise its exclusion.

```bash
evidence=target/vfs-c2j1b
mkdir -p "$evidence"
flags='-C link-arg=-Tservices/user-space.ld -C relocation-model=static -C target-cpu=x86-64-v2 -C no-redzone'
RUSTFLAGS="$flags" cargo build -p sunlight-utils --bin storagectl --release
RUSTFLAGS="$flags" cargo build -p sunlight-vfs-server --release \
    --features vfs-c2j1b-native-test --target-dir "$evidence/service-build"
cp "$evidence/service-build/x86_64-unknown-none/release/sunlight-vfs-server" "$evidence/service.elf"
strip --strip-debug "$evidence/service.elf"
SUNLIGHT_VFS_N1J_ELF="$PWD/$evidence/service.elf" SUNLIGHT_VFS_C2B_PCI=00:0a.0,00:0b.0,00:0c.0 \
    cargo build -p sunlight-kernel --features vfs_c2j1b_native_test
python3 tools/test_vfs_n1h.py --c2j1b-native --fsinfo unknown \
    --kernel target/x86_64-unknown-none/debug/sunlight-kernel
```

Repeat with `--fsinfo populated`. For the implicit cases, build the service
with `vfs-c2i1-candidate` and the kernel with `vfs_c2j1b_candidate`,
using the boot BDF and one data BDF in the allowlist. Run the same tool with
`--c2j1b-implicit gpt`, `mbr`, `raw` or `invalid-mbr`.

The [results](vfs-automatic-virtio-service-publication-results.json) index
the logs, release builds, ownership inventories and prior failed attempts.
