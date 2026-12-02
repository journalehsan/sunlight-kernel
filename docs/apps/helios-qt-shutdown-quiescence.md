# HELIOS-QT-20: shutdown quiescence

**PARTIAL.** Ordinary release shutdown passed on one vCPU with a live
description at the request boundary, exact settlement before S5, and QEMU
exit 0. See the [results ledger](helios-qt-shutdown-quiescence-results.json)
for the qualification limits.

## First divergence

In [QT-19](helios-qt-post-lifecycle-settlement.md), the lifecycle-only
capture reaches zero kernel descriptions and references, then arrives at
shutdown with five undispatched CLOSE publications (IDs 33206–33210,
tokens 501–497). The first failing transition is `publish_file`:
it treats the nonempty publication table as a terminal admission refusal
before the service can pull the shutdown request. `service_file` maps the
refusal to EIO. The shutdown syscall does not retry it. The boot helper
yields indefinitely after rejection; the TTY shell reports rejection.
VFS subsequently destroys the last two inodes without settling either
lease. The original full-workload failure only captured zero references;
its publication state is unknown.

A read already published before shutdown can still receive and consume its
authenticated reply. Replay finds the existing publication before it
reaches the new-publication admission check. Final FD removal queues a
separate CLOSE, which the VFS service pulls in request order and replies
to on its ordinary runnable service loop. The owner of the close does
not park. Queue retirement also occurs on errors and timeout, so an
empty publication table alone does not prove the VFS description is gone.

## Correction

The existing `SETTLE_SHUTDOWN` publication now parks the caller while
ordinary file admission remains closed. VFS can pull other publications
while the shutdown publication waits. It can pull shutdown once it is
the only publication and the kernel description and reference census is
zero. CLOSE, storage abort, reply consumption and lifecycle cleanup
remain available. The existing publication deadline bounds the wait and
now logs a shutdown timeout. No locks are held while the caller is parked.

VFS checks its own file description tables and retained storage
preparations before beginning withdrawal. It synchronizes each attachment,
settles the transport, withdraws the backend and finishes the lease.
The final kernel inventory and S5 check remain in place. No reference
counting changed. The feature-disabled immediate ACPI path is unchanged.

The separate deferred transport settlement path handles retired service
images. Its exact-image notification only makes the binding eligible;
`settle_retired` runs in the idle loop. The
[single-core retirement report](../filesystems/vfs-single-core-retirement-closure.md)
documents cases where UP never entered the eligible worker. Normal QT-19
closes and live-service lease withdrawal do not use that worker. This
change provides no new progress guarantee for service image retirement.

## Validation

The ordinary release guest reported one description/reference at request
and zero at pre-S5, both leases vacant, and no pending transport, mapping
users, flush or retained data. The pass exercises transient drainage but
does not deterministically hold a file reply at the request boundary.
Serial evidence is under `target/helios-qt-20`.
The traced lifecycle replay reached shutdown with zero references and
five, two and four queued closes on one, two and four vCPUs respectively.
On UP the five request IDs exactly match the QT-19 failure. All three
replays settled both leases, reached S5 and exited QEMU with status 0.
The full workload reached S5 and QEMU exit 0 with and
without tracing on one, two and four vCPUs. The traced four-vCPU full
workload had no occupied publication slots at request; this is an observed
empty queue, not a separate deterministic acknowledgement fixture.
The held-description fixture timed out and returned EIO without reaching
S5 on one, two and four vCPUs.

Both unchanged ownership guards passed. Serial host suites passed for
kernel (228), IPC (176) and filesystem (139). VFS had 99 passes and
reproduced the historical boot-root host failure. The QT-18 preserved
hashes still match. Other historical failures remain in the
[QT-18 ledger](helios-qt-immutable-shared-mmap-results.json).
Immutable MAP_SHARED and Qalculate remain gated on shutdown qualification.
