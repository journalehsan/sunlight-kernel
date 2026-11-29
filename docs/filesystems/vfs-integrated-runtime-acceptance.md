# VFS-C2K7C ordinary integrated runtime acceptance

**PARTIAL.** The 1-vCPU guest ran the authenticated Native and Helios
shared filesystem workload and confirmed ACPI S5. The mandatory integrated
gate remains **FAIL**. The 2- and 4-vCPU repetitions are **BLOCKED** by the
1-vCPU gate and their execution is **NOT_RUN**.

The runner uses the C2K7B ordinary release configuration with
`SUNLIGHT_TRUST_LEGACY_STATE=1`. It remasters the Limine ISO with the
source-built kernel and puts a disposable FAT32 `SUNSTATE` in the first
VirtIO slot. A second disposable FAT32 device supplies the normal
`/mnt` workload volume. Each attempt used fresh images. The runner
compiles both variants of the existing shared namespace workload and uses
the ordinary shell, executable acquisition, and StorageCtl entry points.
It requires QEMU exit zero after the final VFS census and the ACPI S5
marker. See the [results ledger](vfs-integrated-runtime-acceptance-results.json)
for the individual runs and evidence paths.

## Workload results

The account session launched the independent `hello-linux` application
and received its musl output with exit status zero. The same authenticated
shell ran the shared application pair from the writable FAT attachment.
The Native creator and verifier ran as PIDs 42 and 44. The Helios
workload ran as PID 43 and entered Linux ELF mode. All three exited zero.
The staged script used the ordinary authorized `/state/users/0` directory
as cwd. Relative file reads and writes verified cwd inheritance. The
Native creator sought to offset zero and verified that append wrote at
EOF, then synchronized the file. Both personalities exercised private
file-backed mappings and verified that dirty private bytes left the file
unchanged. Helios checked service mountinfo and statfs for `/mnt` and
`/state`. It read its input byte from the auxiliary image and wrote its
result byte through the service-owned stdout on the state image.

## Ordinary runtime findings

- The first authenticated KV command reached SunShell and returned
  `command not found`. The account child had a retained VFS receipt,
  but publication cleared the VFS root metadata when removing privileged
  image roles. Role removal now precedes retained publication. The
  account membership still commits under the existing broker lock.
- The next run acknowledged inline PUT, displayed an empty GET, and
  recorded `grated\x00\x00` for the synthetic value `integrated`.
  The daemon now reads PUT values at the packed byte offset. The
  client reads the native GET reply's explicit length and value bytes.
- SunShell's authenticated bundle lookup needed file I/O while the
  TTY waited for its keyboard reply. Enter processing now uses the
  existing deferred IPC response. Shutdown completes that input
  response before calling power control. Shell navigation uses the
  existing authoritative chdir and getcwd route.
- The root StorageCtl applet launched but its first mount inventory
  returned `-1`. Session spawn had overwritten the already derived
  lookup profile with the parent's profile. The root-only embedded
  applet grant now reaches the child. The ordinary shell then attached
  the auxiliary volume manually, observed a new mount ID, withdrew
  it, and observed its absence.

## Remaining admission failures

- **Protected boot attachment.** The trusted first parent publishes as
  `/state`. The observed ordinary storage inventory has `/state` and
  `/mnt`. The first-parent selector assigns one protected target and
  uses `/state` in place of `/boot` for this trusted volume. Limine
  supplies immutable boot resources separately. The default fstab's
  auxiliary mount was automatic. A required persistent PARTUUID
  entry was **NOT_RUN** under the ordinary configuration.
- **Btop.** The authenticated shell displayed `command not found: btop`
  after validating the bundle metadata. The terminal bundle validator
  opens the program with Native `O_NOFOLLOW`, which the ordinary copied
  Native OPEN flag mask currently rejects. Direct authenticated launch of
  the executable path returned `cannot execute`. The checked-in Btop ELF is
  2,754,744 bytes and the retained executable snapshot limit is
  2,097,152 bytes. These are independent constraints for this artifact.
  The snapshot limit and bundle policy are preserved.

## Shutdown and regression evidence

The ordinary shell sent `shutdown`. The final census observed zero
service descriptions, references, active leases, committed attachments,
pending blocks, pending transport requests, pending flushes, DMA mapping
users and unresolved parents. Both live VirtIO devices retained 20,480
bytes of device DMA each. Reclaimed DMA was zero. The kernel confirmed
settlement before S5 and QEMU exited zero.

Read-only FAT checks passed for both closed images. The state image
reports an uninitialized free-cluster summary and exits zero. The
independent KV parser verified every record CRC, the exact workload
record `public:c2k7c = integrated`, and an empty `broker.store`.
Independent readback also matched all four auxiliary seed files and the
state payloads `users/0/SHARED.TXT = native+n+h` and
`users/0/RESULT.TXT = R` byte for byte.

Both unchanged ownership guards passed before and after with zero findings
and zero additions. The separate login-screen shutdown regression passed
on the same release. All 21 parallel descriptor tests, 125 capability tests,
176 IPC tests, 45 TTY tests, 18 UAC tests, 27 KV library tests, 55 hosted
SunShell tests, three release builds and the no-default-features check passed.

Keep the tmpfs and three-layout partition fixture ports, Native C/C++
matrix, broader hosted libc failures and stalls, and isolated mapping
and mount observation regressions tracked independently. C2K7C grants
no new acceptance to those gates.
