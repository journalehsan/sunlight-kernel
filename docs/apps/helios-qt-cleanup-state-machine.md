# HELIOS-QT-26: Persistent cleanup ownership

**Implementation: PASS. Host integration: PASS. Native qualification: NOT RUN.**
The production authenticated VFS file channel now reserves a cleanup record
before dispatching a sealed backing acquisition. Ring 3 retains the sealed
range through an independent handle, using the existing tmpfs primitive.
QT-26 adds no frame acquisition, VM lease, Linux mmap path, or application
startup. A VM or application consumer is outside this milestone.

[The kernel file channel](../../kernel/src/ipc/vfs_registration/file.rs)
limits backing records to 32 within the existing 64 publication slots.
Admission returns capacity before publishing when either bound is full.
Each obligation carries the boot-unique request ID, exact caller image and
exact service registration (including owner, incarnation, image, and epoch).
Delivery copies are performed outside lifecycle locks.

| State | Transition |
| --- | --- |
| Reserved | Eligible for dispatch. Cancellation before delivery removes ownership. |
| Dispatched | Waits for the exact acquisition result even after cancellation, caller exit or timeout. A known copy failure may return it to Reserved. |
| Acquired | Success owns an independent service handle. Abandonment or explicit release queues cleanup. A late success for an abandoned or failed caller queues cleanup immediately. |
| ReleasePending | Retains the same exact release request after rejection, failed copy or acknowledgement timeout. |
| AwaitingAcknowledgement | Holds the obligation after release dispatch; only the exact successful reply settles it. |
| Settled | Removes cleanup ownership; a caller that still needs its terminal failure can consume that outcome separately. A proven acquisition refusal also ends ownership. |

[The service](../../services/vfs_server/src/runtime.rs) keys the retained
handle by caller image and acquisition request within the authenticated
registration. Release works without the source descriptor or caller
registration and can be retried after the first release already closed the
handle. Endpoint withdrawal does not acknowledge release. The kernel retains
unresolved rows and their registration identity; a replacement cannot adopt
or acknowledge them. An unreachable original service can therefore consume
cleanup capacity and ultimately produce admission failures. QT-26 does not
infer settlement from service disappearance.

The direct host integration exposed an accounting defect at the
[VFS retain boundary](../../sunlight-fs/src/vfs.rs): retain allocated a handle
without incrementing the mount's open-handle count, while close decremented
it. The fix adds the missing increment after successful retain. The PMM and
tmpfs sealed inode primitive are unchanged.

The host suite exercised the production kernel adapter and service dispatcher,
including source descriptor close, caller retirement, exact release, duplicate
release, and return to the baseline handle count. The direct transport tests
cover capacity, cancellation, timeout, late and duplicate completion, failed
delivery and retry, duplicate acknowledgement, and registration retirement.
Both unchanged ownership guards passed. See the [results ledger](helios-qt-cleanup-state-machine-results.json)
for the commands and separate verification outcomes.
