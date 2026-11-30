# VFS-C2K7F: Supported runtime SMP qualification

**PASS** for integrated ordinary Ring-3 VFS operation at 1, 2 and 4 vCPUs
with one protected attachment, `/state`, and an ordinary auxiliary FAT
attachment at `/mnt`. Focused Btop accounting remains **PARTIAL**.

The three guests ran the same workload on a fresh release ELF built with the
existing `SUNLIGHT_TRUST_LEGACY_STATE=1` opt-in. The runner used the existing
Limine ISO as a boot wrapper, replacing its kernel ELF, and formatted two
disposable FAT images per guest. QEMU used software emulation.

| Gate | 1 vCPU | 2 vCPUs | 4 vCPUs |
| --- | --- | --- | --- |
| Authenticated VFS registration, root, protected state, fstab before base services | PASS | PASS | PASS |
| Authenticated session, persistent KV and independent Helios executable | PASS | PASS | PASS |
| Shared Native and Helios workload: mutable ELF acquisition, inherited cwd and service stdio, sync and append, private mappings | PASS | PASS | PASS |
| Linux mountinfo and statfs, manual attachment and withdrawal | PASS | PASS | PASS |
| Btop dashboard, verified mounted capacity, absence after withdrawal and relaunch, both exits zero | PASS | PASS | PASS |
| Final census, ACPI S5, read-only FAT checks and exact payloads | PASS | PASS | PASS |

The independent Helios probe checked both mount targets in mountinfo and
sampled both with Linux statfs. At all CPU counts, `/mnt` had 129022 total
and 128979 free 512-byte blocks, or 66,059,264 total and 22,016 used bytes.
The unchanged Btop 1.4.5 dashboard displayed 62.9 MiB total and 21.5 KiB
used. The read-only FAT check independently counted 43 allocated clusters.
`/state` had 129022 total and 129011 free 512-byte blocks; StorageCtl also
listed its protected attachment. The TTY truncates the mountinfo dump, so
the logs do not contain the complete raw `/state` row.

Btop's fixed-width mountinfo parser can skip a valid row with zero optional
fields. The absent `/state` dashboard row does not show a kernel metadata
defect. Qualification kept the supported per-user config
(`use_fstab=False`, `only_physical=False`, `show_io_stat=False`) and made no
runtime or metadata corrections. Foreground PIDs 51 and 66 were recorded
in each integrated guest. The process lifecycle and final whole-service
census do not measure per-image acquisition buffers, descriptors, or
references before, during and after Btop, or separate those counts from
background service traffic. Exact accounting and the historical theme
directory trace remain **NOT_RUN**. The ordinary logs carry no per-image
census; this milestone did not add runtime instrumentation.

A separate 1-vCPU replay withdrew and reattached the auxiliary volume
from a second authenticated terminal tab, then withdrew it again. The
same Btop PID 51 stayed open, refreshed to a disk pane without `/mnt`,
and exited zero after `q`. That guest also passed settlement and closed
FAT verification. Same-process refresh was **NOT_RUN** at 2 and 4 vCPUs;
withdrawal followed by relaunch passed at all three counts.

The pre-S5 census was zero descriptions and references. Each parent was
vacant with no committed attachment, active lease, pending request or
flush, transport work, DMA mapping user, or unresolved obligation.
Each retained 20,480 bytes of device DMA and reclaimed zero bytes.
QEMU exited after the ACPI shutdown marker. Read-only `fsck.fat -n` passed
for both images at each count; state had an uninitialized FSInfo free
summary and the checker independently counted 129011 free clusters. The
runner read back exact `public:c2k7c=integrated` KV data, empty broker
records, `SHARED.TXT=native+n+h`, `RESULT.TXT=R`, and the six seeded
auxiliary files including both probe binaries.

Regression evidence includes both unchanged ownership guards, 364 focused
host library tests, 101 VFS service tests, 122 registration and lifecycle
tests, all 21 parallel descriptor tests, ordinary/isolated I/O/service-loss
release builds, and the no-default-features check. Isolated release builds
do not by themselves qualify isolated guest workloads.

Dual protected `/boot` and `/state` publication remains **BLOCKED** on
verified boot-media provenance. The tmpfs and three-layout partition
fixture ports remain **PARTIAL**. Fresh Native C/C++ and isolated mapping
and mount observation replays were **NOT_RUN**. Broader hosted libc
failures and stalls remain historical **FAIL** evidence and were not
rerun. No findings here change those verdicts.

See the [results ledger](vfs-supported-runtime-smp-qualification-results.json).
Raw evidence is under [target/vfs-c2k7f](../../target/vfs-c2k7f/).
The initial sandboxed attempt failed to bind its QMP socket; the log is
preserved separately from the three passing runs.
