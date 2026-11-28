# VFS-C2J1A-Native physical VirtIO ownership qualification

**PASS.** The isolated C2B runner uses QEMU with one vCPU, 2 GiB of RAM and three
separate VirtIO block functions. The boot FAT disk at `00:0a.0` is read-only.
Two disposable writable MBR disks at `00:0b.0` and `00:0c.0` have separate FAT32
images, volume serials and deterministic contents. Both FAT extents start at
LBA 2048 and span 129,024 sectors of 512 bytes. The candidate resolves them
through PCI discovery and the runtime storage registry.

| Disk | PCI BDF | Registry parent | FAT source | Authenticated lease sequence | Retained DMA |
| --- | --- | ---: | ---: | --- | ---: |
| A | `00:0b.0` | 2 | 3 | 1, 3, 5 | 20,480 bytes |
| B | `00:0c.0` | 4 | 5 | 2, 4, 6 | 20,480 bytes |

The installed transports retain **40,960 bytes** in aggregate. Each queue and
bounce allocation remains at the same physical address through withdrawal and
exact-image retirement. The registry keeps both physical parents fenced after
lease cleanup. This measurement covers the two installed transports.

## Guest transactions and cleanup

- The fixture uses explicit StorageCtl preparation and publication. Two
  distinct mounts commit concurrently. Both StorageCtl inventory operations
  agree with Linux mountinfo on each mount ID and source. Linux statfs
  reports FAT magic, 512-byte units, and the expected total and free blocks.
- Both whole-device IDs and both partition aliases are fenced from the legacy
  FAT constructor. The authenticated path rejects requests from a foreign
  caller against both live lease IDs, mismatched lease IDs in preparation
  replies, stale caller incarnations and registration epochs, substituted
  sources for occupied targets, and reads and writes immediately outside each
  extent. A settled lease ID cannot be used after release.
- Withdrawing A synchronizes it, settles and releases its lease, removes its
  authoritative mount row and waits for Linux to observe the missing row and
  statfs `ENOENT`. B keeps its mount ID and lease and accepts ordinary reads
  and writes. A returns with a new mount ID and lease and its exact payload.
  The reversed case exercises the same ordering with B withdrawn and A live.
- A final explicit withdrawal of both mounts is acknowledged by Linux before
  reattachment. After a second exact readback, the service exits with two
  committed attachments, two live leases and one fixture file description on
  each parent. Each transport flushes and reaches vacant state after exact
  service image retirement. Preparations, active leases, committed attachments,
  outstanding commands, mapping users, retained command data and pending
  flushes all reach zero. Native and Linux views fail closed, the held
  descriptors are consumed, and the guest verifies zero global service
  description rows and references before ACPI poweroff.
- The retirement run exercises confirmed flush and settlement. Injected I/O
  failure and uncertain-settlement fencing in the two-device guest are
  **NOT_RUN**.

## Independent image checks

The runner waits for guest-initiated ACPI poweroff. It extracts each FAT
extent independently and runs `fsck.fat -n` on both initial and closed volumes.
The closed volumes contain exactly `KEEP.TXT` and two data files. Disk A has
`A.TXT` and `ALIVE.TXT`, each containing `physical-parent-A`. Disk B has
`B.TXT` and `BLIVE.TXT`, each containing `physical-parent-B`. The seed files
contain `seed-parent-A` and `seed-parent-B` respectively. The verifier checks
for foreign payload bytes anywhere in each volume. It checks the exact changed
sector set, mirrored FAT sectors, FSInfo hints, the unchanged partition
prefix, and the boot image's SHA-256 before and after the guest.

| FSInfo fixture | Native result | Closed FAT sectors changed per disk |
| --- | --- | --- |
| Unknown | **PASS** | 32, 1025, 2018, 2020, 2021 |
| Populated | **PASS** | 1, 7, 32, 1025, 2018, 2020, 2021 |

The unknown and populated single-device C2B replays also pass their
unchanged verifier, including C1E10–C1E12 publication, persistence, mmap and
settlement. The hosted multi-device service suite, authenticated registration
suite and parallel incarnation-aware descriptor suite pass. The fixture
iterations changed only qualification code and instrumentation.

## Reproduce

Build the fixture service with `vfs-c2j1a-native-test` in a separate Cargo
target directory. Use the C2B user-space linker flags, then embed that ELF
with the existing C2B PCI allowlist. Set the runner's `--fsinfo` option to
`unknown` or `populated`.

```bash
evidence=target/vfs-c2j1a-native
mkdir -p "$evidence"
RUSTFLAGS='-C link-arg=-Tservices/user-space.ld -C relocation-model=static -C target-cpu=x86-64-v2 -C no-redzone' \
    cargo build -p sunlight-vfs-server --release --features vfs-c2j1a-native-test \
        --target-dir "$evidence/service-build"
cp "$evidence/service-build/x86_64-unknown-none/release/sunlight-vfs-server" "$evidence/service.elf"
strip --strip-debug "$evidence/service.elf"
SUNLIGHT_VFS_N1J_ELF="$PWD/$evidence/service.elf" SUNLIGHT_VFS_C2B_PCI=00:0b.0,00:0c.0 \
    cargo build -p sunlight-kernel --features vfs_c2j1a_native_test
python3 tools/test_vfs_n1h.py --c2j1a-native --fsinfo unknown \
    --kernel target/x86_64-unknown-none/debug/sunlight-kernel
```

The [machine-readable evidence](vfs-native-multi-virtio-qualification-results.json)
indexes the guest logs, closed images, independent verification and failed
attempts. The existing C2B verifier and ordinary boot guard retain their
original behavior.

## Ownership gates

Both unchanged audit modes return **FAIL**. `--check` inventories 71 references.
`--no-growth` reports the same four historical sites.

| Site | Remaining ownership |
| --- | --- |
| `storage::mount` | Legacy FAT construction for supported USB and unreserved media. |
| `linux_procfs::mountinfo_snapshot` | Legacy topology for unrouted Linux callers. |
| `sys_linux_statfs` | Legacy capacity for unrouted callers. |
| `process::mmap::sys_mmap` | Legacy readable descriptions remain reachable. |

Ordinary boot is **NOT_RUN**. Historical C2C checksum verification remains
**BLOCKED** because the original manifest is unavailable. Automatic startup
publication, USB lease integration and boot FAT migration remain outside
this qualification.
