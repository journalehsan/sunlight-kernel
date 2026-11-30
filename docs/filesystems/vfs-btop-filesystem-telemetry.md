# VFS-C2K7E2: Btop filesystem telemetry

**PARTIAL.** The configured dashboard displays verified FAT capacity and
usage on `/mnt`. The trial uses the unchanged Btop 1.4.5
executable (SHA-256 `6632acc21bb187f692df3fe09c13a36ce97fe5775698bcc937342603801cce29`).
No kernel, VFS, mount metadata, or application executable change is needed
to test the application filters.

The upstream v1.4.5 Linux collector (`src/linux/btop_collect.cpp:2009`)
reads `/proc/self/mountinfo`; it does not discover mounts via `/proc/mounts`
or `/etc/mtab`. Its default `use_fstab=True` requires the exact mount point
to appear as field two in a non-comment fstab record. With fstab disabled,
`only_physical=True` instead admits filesystem types selected through
`/proc/filesystems`. A separate exact mount point filter can also restrict
the result. The qualification fixture disables both admission filters and
I/O graphs using the supported per-user configuration.

The same collector assumes exactly one optional mountinfo field. A legal
ten-field row can therefore shift the parsed filesystem type and source,
and formatted extraction can consume the next row's first token before
discarding its remainder. This is an application parser limitation. Do not
add fictitious propagation tags or duplicate mounts to accommodate it.
The decoded mount target goes to `statvfs`, which uses Linux `statfs` in
the static musl build. The major/minor device number is used separately
for I/O statistics; a canonical device path is not required for capacity.

The independent ordinary guest probe returned these values before the
configured capture (unit, total blocks, free, available):

| Target | Unit | Total blocks | Free | Available |
| --- | ---: | ---: | ---: | ---: |
| / | 4096 | 16384 | 16381 | 16381 |
| /mnt | 512 | 129022 | 128979 | 128979 |
| /state | 512 | 129022 | 129011 | 129011 |

The serial terminal clips the probe output after 200 bytes. The visible
first row has target `/root/Downloads`, type and source `tmpfs`, and no
optional mountinfo fields. These are independent authenticated Helios
observations; they do not establish which bytes Btop read.

The [configured dashboard](../../target/vfs-c2k7e2/telemetry/btop.png)
shows `mnt` at **62.9 MiB** total and **21.5 KiB** used. The independent
probe gives 66,059,264 total bytes and 22,016 used bytes
(`512 × (129022 − 128979)`), which agree at Btop's display precision.
The dashboard also shows Downloads at 64.0 MiB and zero used; that mount
was identified in mountinfo but was not independently sampled for capacity.
The protected `/state` mount is absent from the pane. The observed row
order starts with Downloads then state, consistent with the parser skipping
the second row. The dashboard exited with status 0 after `q`.

StorageCtl removed `/mnt`, attached the same device under a new mount
identity, and removed it again. A fresh Btop process showed
[root and swap with no mnt row](../../target/vfs-c2k7e2/telemetry/btop-withdrawn.png)
and exited zero. This tests a fresh discovery after withdrawal; live
refresh in the same process was not exercised. ACPI S5 followed the
zero-obligation census, and independent checks verified both closed FAT
images and exact payloads. The runner still exits nonzero for its
protected `/boot` assertion, as expected with the existing single-target
`/state` policy. Dual protected storage remains **BLOCKED**.

The isolated service-loss guest reached the Native `read_dir` rejection
assertion after the VFS withdrawal and then emitted the pathname-rejection
marker. The fault runner passed its settlement and both closed-image FAT
checks. Both unchanged ownership guards passed before and after. Hosted
filesystem, ABI, registration, lifecycle and 21 parallel descriptor tests
passed, as did all three release builds and the no-default-features check.

The historical theme-directory failure and status 139 remain in the
[preceding report](vfs-dual-protected-storage-btop-closure.md). This run
did not reconstruct its original syscall sequence or capture an exact
per-Btop acquisition and descriptor census.

See the [results ledger](vfs-btop-filesystem-telemetry-results.json).
