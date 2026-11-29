# VFS-C2K7B: Ordinary login and shutdown

**PASS** for both ordinary 1-vCPU acceptance cases. Login-screen poweroff
completed independently before the authenticated shell run. Both used the same
ordinary release ELF, the unchanged ownership guards, and separate disposable
VirtIO FAT images with the trusted SUNSTATE volume in the first slot.

## Login

C2K7A reached the registered UAC service and submitted the synthetic
development account credentials through the ordinary login form. The first
failure was UAC's `open("/etc/passwd")` while handling
`AUTH_PASSWORD_SESSION_OP`. The copied VFS transport rejected admission
because UAC still held the incoming IPC reply target. The account reader
mapped that failure to storage unavailable and UAC returned authentication
failure before reading shadow, comparing a password, or issuing a grant.
This explains why changing key pacing or checking the embedded hash did
not resolve the rejection.

Allow the existing trusted authentication broker's OPEN, READ, and CLOSE
to run while it owes an IPC reply. Use the same rule on initial admission,
continuation, and terminal wakeup. VFS still checks namespace identity and
access permissions; UAC still reads the live account files, verifies Argon2id,
and issues a one-time grant bound to the pending requester. The final guest
logged authenticated login, an account-backed TTY session, and the running
sunshell endpoint. Both guests also logged the existing shadow access denial
for an unprivileged user.

## Shutdown

The last completed step in the preserved trace was the kernel's initial
inventory. The next dependency was admission of the settlement RPC. TTY
called power control before replying to the synchronous keyboard driver
request, so VFS rejected it before any parent synchronization. The runner
timed out waiting for QEMU to exit; the rejection was in the guest runtime.
An intermediate run proved shell entry and exposed the same IPC barrier on
the shell command path: sunshell owed TTY a key reply and its `noreturn`
assembly trapped when power control returned.

Both callers now acknowledge the input IPC before requesting shutdown.
Sunshell can return from a rejected shutdown without trapping. The shutdown
barrier and kernel pre-S5 check are unchanged. Persistent KV closes its
descriptions per operation and syncs writes before acknowledgment; there is
no separate KV daemon shutdown acknowledgment. Settlement waits for the
copied file channel and description table to be empty. In both runs the
service synchronized each attachment, began lease settlement, withdrew the
attachment, and released the lease before replying. The kernel independently
checked the final inventory before issuing ACPI S5.

| Final inventory | Login screen | Authenticated shell |
| --- | ---: | ---: |
| Service descriptions and references | 0 / 0 | 0 / 0 |
| Active leases and committed attachments | 0 / 0 | 0 / 0 |
| Pending blocks, transport requests, and flushes | 0 / 0 / 0 | 0 / 0 / 0 |
| DMA mapping users and unresolved parents | 0 / 0 | 0 / 0 |
| Device DMA retained / reclaimed (bytes) | 40,960 / 0 | 40,960 / 0 |

Both runs completed fstab before spawning base services, registered the
persistent KV daemon, and exited QEMU successfully after settlement.
Read-only FAT checks passed for both closed images in each run. The state
images report an uninitialized free-cluster summary and exit with status
zero; independent directory listings show both KV backing files.

Both ownership guards passed before and after. The 21 parallel descriptor
tests, 45 TTY tests, 18 UAC tests, 176 IPC tests, three release builds and
the no-default-features check passed. The historical failed attempts
and prior isolated recovery, namespace admission, and storage settlement
qualifications remain separate. The broader workload and SMP matrix were
not run. See the [ledger](vfs-ordinary-login-shutdown-closure-results.json)
for paths to the serial logs, image checks and preserved failures.
