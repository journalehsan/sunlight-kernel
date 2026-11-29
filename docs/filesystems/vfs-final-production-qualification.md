# VFS-C2K7 production qualification

**Ownership PASS. Production qualification PARTIAL.** The normal guarded
Phase 3.0 boot passed. The 1-vCPU startup-to-shutdown attempt failed; there
is no accepted integrated result at any CPU count. The
[results ledger](vfs-final-production-qualification-results.json) distinguishes
fresh evidence from the prior [C2K6E closure](vfs-final-residual-ownership-retirement.md).

The 1-vCPU guest booted the ELF from the normal guarded build with private
VirtIO FAT fixtures. Its serial log shows authenticated VFS registration,
namespace readiness, committed parents 1 and 2 with leases 1 and 2, fstab
completion before base service admission, and both session readiness markers.
Those markers do not prove authenticated login or application execution.
The fixture supplied boot and auxiliary disks without a trusted state
volume. The ordinary KV service reported `persistent startup failed: Access`.
The isolated I/O runner did not drive a login or a shutdown on the ordinary
image and timed out after 90 seconds. This attempt does not establish a
shutdown defect or a KV defect with correctly provisioned media.

The final counters for descriptor rows, references, leases, requests and
mapping users are unobserved. The two committed leases are attachment
evidence only. QEMU was stopped by the timeout, and the runner did not
reach its independent FAT integrity and exact payload checks.

Ring 3 owns runtime path resolution, root and cwd authority, filesystem
state, open descriptions, FAT attachment and persistence, and the
authoritative mount and capacity inventory. The obsolete kernel namespace,
disk wrapper, filesystem constructors and namespace fallbacks remain
retired. Ring 0 retains immutable bootstrap provenance and ELF loading,
block extent validation and privileged transport, authenticated IPC and
descriptor integration, mapping mechanics and poweroff. Neither ownership
guard nor any runtime implementation changed.

Fresh hosted descriptor tests passed all 21 cases with 21 test threads.
The focused FAT, filesystem and IPC suites passed 14, 130 and 176 cases,
respectively. The ordinary, isolated and service-loss release builds and
the no-default-features check passed. The broader serial hosted libc run
passed the two previously reported allocator and dirent failures, then
timed out with the default secret-store options test as its last printed
test. This identifies the observed stall boundary; it does not explain
the prior parallel failures or establish the cause of the stall.

Complete the integrated runner with explicit authorized state provisioning
and normal authenticated application launch before extending its 1-vCPU
result to 2 and 4 vCPUs. Close the tmpfs and three-layout restart fixture
ports, the private mmap and observation gates, and the remaining regression
rows independently. Raw evidence is under `target/vfs-c2k7`; historical
fixture evidence remains in place.
