# VFS-C2K4A production VirtIO storage readiness

The coordinated candidate discovers ordinary legacy-I/O VirtIO block devices
and uses the existing authenticated Ring 3 ownership path on 1, 2, and 4
vCPUs. The native matrix uses two guest runs per CPU count. The startup run
checks required fstab admission. The I/O run checks manual mount and
withdrawal, payload and synchronization, independent settlement, and ACPI S5.
Production activation remains **BLOCKED** by the unchanged ownership guards.

## Discovery and ownership

The first supported PCI block function still follows the existing boot
selection rules. The coordinated path walks the same PCI scan for secondary
functions, excludes the first function and conflicting I/O BARs, and
initializes each eligible secondary through the existing VirtIO block driver.
It registers the physical parent before validating and registering extents in
the existing block registry. The settled transport is transferred under that
parent's identity to the existing lease adapter. The device incarnation,
queue and bounce allocation move with the transport. The selector and
disposable-sector checks remain scoped to the older qualification paths.

StorageCtl resolves configured PARTUUIDs against the registered extents.
Lease admission revalidates the source, extent and parent. The authenticated
VFS service publishes and withdraws the FAT attachment. A configured target
uses the existing fstab rules. The protected boot lease still controls
ordinary boot reads and denies writes and manual mount manipulation. USB
continues through its existing transport.

## SMP

The one-CPU assertion originated in the disposable N1J initializer
(`b8ffc60e0`). It remains on that initializer. Ordinary PCI setup and boot
reads finish on the bootstrap processor before AP startup. The handoff checks
for an idle queue, zero DMA mapping users, settled I/O, and the required
geometry and operations. Requests and retirement take the existing transport
ownership lock. The block driver polls its used ring and uses its existing
DMA fences. The driver has no interrupt completion consumer competing for the
queue. Queue reset and DMA reclamation retain their existing contracts.

Native SMP runs exposed a separate copied-file continuation race. An exact
reply can mark the blocked caller Ready on another CPU while the caller's CPU
still owns it. The caller can then reach its next syscall before a scheduler
handoff. File and stat admission, and the shared cwd join, now accept Ready
for the locally owned caller. A queued Ready caller remains ineligible. A
retry of an unfinished file continuation parks the existing request under the
scheduler lock. Request identity, authorization and completion checks still
apply. The host regression covers an exact reply before handoff, rejection of
a queued caller, and publication of the next request.

The test census counts the workload's authenticated close acknowledgements
by caller identity. StorageCtl also opens and closes fstab during bootstrap.
Its close may complete as a standalone acknowledgement or through the
existing file-owner retirement barrier, depending on scheduling.

## Evidence

The [results ledger](vfs-production-virtio-readiness-results.json) links the
native and host runs, ownership inventories, and preserved failed attempts.
Evidence files are under `target/vfs-c2k4a.Yk2nJf`. The guests used fresh
source-built kernel and embedded service artifacts, the existing isolated
Limine/QEMU infrastructure, and newly seeded disks without a VirtIO selector
or marker. The I/O verifier checks the reported online CPU count, ordered
service and shutdown markers, and closed images using `fsck.fat -n`,
`mtype`, and whole-image comparison against the predicted bytes.

```sh
env -u SUNLIGHT_VFS_C2B_PCI SUNLIGHT_VFS_SHARED_NAMESPACE_TEST=1 \
  cargo build --offline -p sunlight-kernel --release --features vfs_c2j3a_native_io_test
python3 tools/test_vfs_protected_boot_io.py \
  target/x86_64-unknown-none/release/sunlight-kernel target/vfs-c2k4a-repro \
  --shared-namespace --busy --cpus 4
```

| Guest | Required fstab admission | Manual I/O, sync, withdrawal and S5 | Closed FAT images |
| --- | --- | --- | --- |
| Dual VirtIO, 1 vCPU | PASS | PASS | PASS |
| Dual VirtIO, 2 vCPUs | PASS | PASS | PASS |
| Dual VirtIO, 4 vCPUs | PASS | PASS | PASS |
| USB and VirtIO, 2 vCPUs | NOT_RUN | PASS | PASS |

The startup guests published protected `/boot` on parent 1 and required
`/mnt/parent-a` and `/mnt/parent-b` on parents 2 and 4 before init admitted
base services. They verified the boot payload and compared both closed
partition extents byte-for-byte. With parent B absent, TTY reached login
readiness and init held service admission. The harness stopped the startup
guests after those observations. The native I/O guests supplied settlement
through S5. A single guest combining both workloads was **NOT_RUN**.

At the I/O workload checkpoint, each run had 16 matching descriptor opens
and acknowledged closes. The manual withdrawal left the secondary parent
vacant and the protected boot attachment live. The guest mounted the
secondary again, rejected shutdown with one live description and reference,
then retried successfully. Both parent leases were vacant before S5, with
zero pending block and transport requests, zero retained data, no flush
pending, and no unresolved transitions. Each VirtIO parent had zero DMA
mapping users and retained its four queue pages and one bounce page
(20,480 bytes). The mixed guest retained 20,480 bytes per transport and
reported the existing USB mapping-user representation. No transport DMA was
reclaimed during orderly shutdown.

The focused host suites, all 21 parallel descriptor tests, and all three
release builds passed. Native regressions covered shared Native and Helios
paths, mutable executable acquisition, service-owned stdio inheritance,
KV recovery and authorization, and unexpected VFS retirement.

The broader C2K4 production cutover remains **PARTIAL**. Strict inventory failed with 71 references before and after. No-growth failed
with the same four findings before and after. The ordinary boot guard
continues to block production activation. Historical C2K4 evidence and the
failed C2K4A SMP attempts remain available.
