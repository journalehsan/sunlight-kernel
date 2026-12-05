# SUNLIGHT-KV-01 qualification

**PARTIAL.** The ordinary migrated daemon starts and serves existing clients
on a diskless desktop and with protected FAT state. Full application and
regression qualification is tracked below.

## Original failure

An ordinary diskless ISO boot with two TCG vCPUs reached authenticated VFS
registration, namespace binding, fstab completion, and the login screen.
Sunlightd launched the embedded `/sbin/sunlight-kv`. Both probes for the old
logs returned `ENOENT` (2). The first storage open in the default build targeted
`/state/sunlight-kv/kv.store`. VFS rejected the attested request with `EACCES`
(13) because the path did not resolve into a protected FAT attachment.
The daemon reported `persistent startup failed: Access` and exited with
status 1 before endpoint registration. After an ordinary root login,
`sunlight-kvctl get public:kv01` reported `sunlight-kv daemon not running`
and exited with status 1.

The default kernel feature selected persistent KV for every boot, although
protected state publication depends on the boot configuration. VFS readiness
and caller identity were already established. The first failing boundary was
the trusted OPEN backend check in [VFS directory dispatch](../../services/vfs_server/src/directory.rs#L367).
Boot and request evidence is in `target/sunlight-kv-01/before/uefi.log`.
An intermediate build tried the admin-only `LIST_MOUNTS` operation and received
`EPERM` (1). The final build uses the existing read-only `INVENTORY_MOUNTS`
operation without changing the service capability profile.

## Changes and storage contracts

- Init publishes the authenticated namespace and applies fstab before
  Sunlightd starts KV. KV enumerates the committed mount table through
  StorageCtl and chooses the backend once per daemon lifetime. Protected
  `/state` uses the existing FAT log paths. The diskless path uses both
  original log names in the VFS-owned root tmpfs. Startup errors prevent
  registration, and the existing service manager owns restart scheduling.
- The kernel applies its existing embedded KV attestation to the two exact
  live-session filenames. VFS checks the retained root, root tmpfs mount,
  and private parent metadata for session logs. The protected FAT checks
  still apply to the state paths. VFS denies ordinary log opens and guards
  the session filenames and directories against ordinary mutation.
- Native KV uses authenticated OPEN, READ, SEEK, WRITE, and CLOSE for each log
  and FILE_SYNC for FAT. Both logs retain their record framing, CRCs, ACLs,
  and namespace separation. Recovery distinguishes clean EOF from partial
  records, invalid records, and read errors. It closes the descriptor on
  either result. An uncertain append prevents later writes to that log in
  the same daemon, and a damaged tail prevents reopening. FAT startup still
  refuses to overwrite a nonempty live-session log.
- PUT and DELETE acknowledge a mutation only after the backend operation
  succeeds. The existing internal error code (12) preserves a failure reply
  for app deletes. Calendar and Reminders recognize the current SHM2
  missing-key code (10) as well as the older code (2).

## Validation

Native runs used QEMU x86-64, TCG, OVMF, and 2 GiB RAM. `/dev/kvm` was absent.
Tests used isolated guests and disposable FAT images. Logs, transcripts and
captured images are under `target/sunlight-kv-01/`.

| Validation | Status | Evidence |
| --- | --- | --- |
| Ordinary ISO before repair | FAIL | Authentic daemon exited on `EACCES` and the existing client returned status 1. |
| Ordinary boot after repair, 1, 2 and 4 vCPUs | PASS | Authenticated mount inventory, session recovery, KV registration, login and ACPI S5 on all three. See `session-1-repeat`, `session-2` and `session-4`. |
| Existing client CRUD and empty value | PASS | Values `first` and `second` were read back, tombstoned and reported missing. An empty value was returned as a successful empty reply. |
| 100 mixed requests and repeated clients | PASS | 25 successful PUT, GET, PUT, DELETE sequences through separate `sunlight-kvctl` processes, with client reaps and diagnostic requests before and after. |
| Concurrent requests | PASS | Two independent `sunlight-kvctl` writers ran in one native pipeline. Both exited 0, and later clients read back their distinct keys. |
| Session daemon restart | PASS | `sunlightctl restart sunlight-kv` restarted the daemon, which recovered the original key on the same tmpfs. |
| Session reboot durability | BLOCKED | Root tmpfs is volatile. Session log guarantees end at shutdown. |
| Protected FAT daemon data and ordinary reboot | PASS | The same disposable state image returned the previously written key on the second boot. Update and delete succeeded. Both FAT checks and orderly shutdowns passed. |
| Native 1 KiB and 4 KiB values and broker isolation | PASS | The existing C2K2B2 two-boot fixture recovered both broker payloads and the general record, denied direct broker log access, passed the existing exact record decoder and reached S5. See `fixture-0` and `fixture-1`. |
| Ordinary access to session backing logs | PASS | Both native `cat` probes denied access, and a hosted VFS test confirmed even UID 0 requires attestation and that the description drops its backend reference. |
| General namespace and per-key ACL regressions | PASS | Hosted KV storage and ACL tests passed, including independent caller identities, broker exclusion and replayed tombstones. |
| Startup before VFS readiness | NOT_RUN | Ordinary boot ordering was observed. Early launch before VFS publication was not injected. |
| Storage-open fault | PASS | A directory at the log path returned `EISDIR` (21), reported as `IsDir`. The client reported the daemon unavailable, and shutdown recorded zero descriptions and refs. |
| Torn-log replay | PASS | A single incomplete header byte after good data caused startup to fail, with no registration. Offline comparison confirmed the complete input log stayed byte-identical. |
| Write failure | PARTIAL | Full FAT produced `State append failed log=0: Failed`. The existing TLS seed client reported failure and the original log bytes stayed identical. The full and near-full images did not reach an authenticated CLI session, so post-failure client reads and recovery remain unqualified. |
| Interrupted write and client exit during a request | PARTIAL | Torn-record replay covered an offline interrupted-write result. In-flight write interruption and active-request client termination were not injected. |
| Resource accounting | PARTIAL | The workload ran on both tmpfs and protected FAT and reaped the independent clients. The protected FAT workload ended with zero descriptions and refs, no active lease and zero unresolved I/O. Per-operation IPC handle, allocation and live-heap settling were not measured. |
| Calendar desktop | PARTIAL | Launched from desktop search and displayed `Loaded from sunlight-kv` in `desktop-virtio/calendar-ready.png`. QMP and monitor motion through both the PS/2 and USB mouse left the captured desktop unchanged, so the editor could not be opened. Event mutations, relaunch checks and application-level reboot persistence remain unqualified. |
| Reminders desktop | PARTIAL | Launched from the native desktop Terminal and displayed `Loaded from sunlight-kv` in `desktop-virtio/reminders-loaded.png`. The pointer input blocker left create, edit, completion, delete and relaunch unqualified. |
| Reminders notification scheduling | BLOCKED | Scheduling from reminder time remains unsupported in the existing application. |
| Calendar host library | PASS | 9 passed. |
| Reminders host library | FAIL | 11 passed, 1 failed. `date_and_time_validation_is_strict` rejects slash dates in the assertion, while the existing parser accepts them. |
| KV daemon host library and client build | PASS | 27 KV tests passed. The host client built and has no unit tests in this test target. The legacy native feature also built. |
| IPC, filesystem and VFS registration host tests | PASS | 176 IPC, 139 filesystem and 145 registration tests passed. |
| VFS descriptor regression | PARTIAL | New attested-session open and close test passed. The broader VFS suite retained one failure in `boot_root_seed_precedes_registration_and_writable_service_publication`. |
| Strict VFS ownership and no-growth guards | PASS | Both reported zero ring-0 ownership findings. Guard unit tests passed. |
| D35 ownership inventory | FAIL | The same duplicate-spawn findings occurred before and after for `timer_server`, `sunlight-swapd`, and `sunlight-kv`. Historical gates and the test-only launch path were preserved. |

An interrupted append can leave a torn suffix. The current native VFS API
does not provide an authenticated truncate-to-offset operation for repairing
that suffix. The daemon fails closed on reopen and preserves the log bytes
for offline recovery. A fully written record whose sync or reply fails can
have an uncertain outcome. SUNLIGHT-KV-01 remains open until the outstanding
application workflows and relevant gates have passing evidence.

## SUNLIGHT-KV-02 follow-up

The table above records the original run. Follow-up artifacts are under
`target/sunlight-kv-02/`. The native reruns use the retained ordinary KV-01
release ISOs. The current Calendar and Reminders sources also build as native
release binaries. The guest screenshots therefore qualify the retained app
binaries, and the changed Reminders parser is covered by the current hosted
tests and native compile.

### Desktop input

QMP `query-mice` identified the active QEMU PS/2 mouse as relative. At the
1280×800 VirtIO scanout, QMP relative motion `(50, -35)` moved the cursor
hotspot from `(640, 400)` to `(664, 376)` after the compositor's per-report
clamp. The original fixture negated Y before submitting QMP relative input.
With that feedback loop, a target above the cursor drove it down toward the
scanout edge. The sprite matcher eventually failed before the fixture sent
either button edge. The fixture also assumed the arrow sprite stayed active
over text fields. A Reminders capture identified the text cursor at a
different hotspot. The fixture now tracks both sprites and gives TCG scanout
more time to reflect each injected report.

The protected FAT guest's `fat-app/input.trace` records relative QMP events
and the resulting PS/2 packets, including paired left press and release
packets. The guest services route those packets through the kernel IRQ12 raw
byte queue, the PS/2 decoder, TTY's active-desktop router, and display's
focused-window pointer routing. The native UI event loop delivers the
resulting click to application hit-testing. `gui/calendar-after-buttons.png`
shows a changed Calendar date after a click. `session-app/calendar-editor.png`
and `fat-app/calendar-editor.png` show Calendar's New Event editor after a
toolbar click. `session-app/reminders-editor-retry.png` and
`fat-app/reminders-editor.png` show the Reminders editor after Add Task.
Native keyboard events are visible in serial, and Ctrl+Enter was used after
pointer entry to the editors. Available keyboard controls did not provide an
independent path into both editors.

The original editor blocker is a **test infrastructure defect**. The
successful relative PS/2 path uses the compositor's actual scanout pixels
and ordinary focused windows. Absolute tablet input and the historical USB
attempt were not used for desktop qualification. TTY and mouse-router
timeouts and delayed frames still occurred under TCG. The remaining
intermittent input delivery behavior is **PARTIAL**.

### Regression triage

| Gate | Status | Classification and impact |
| --- | --- | --- |
| Reminders date validation | PASS | At the original `sunlight-reminders/src/lib.rs:727`, `!valid_date_str("2026/07/08")` failed both at baseline `e9046cfa0` and before the repair. Commit `fedb17d21` intentionally added slash input and normalization to hyphenated storage. The expectation was stale. The digit parser separately accepted malformed components such as `0x`; it now rejects non-ASCII digits and mixed separators while preserving slash normalization. All 12 hosted tests pass. See `pre-host.log`, `reminders-before.log`, and `host-after.log`. This affects editor date validation and indexes, independent of KV framing or authority. |
| Broader VFS library | FAIL | With default features, `boot_root_seed_precedes_registration_and_writable_service_publication` calls `RESOLVE_PATH` at `services/vfs_server/src/runtime/tests/file_channel.rs:563`. The candidate dispatch arm is compiled out, so the helper unwraps `None` at line 108. With `vfs-c2e-candidate` enabled, the same test reaches line 592 and expects `ENOENT` (2) for `/etc/gitconfig`; the current boot root supplies a readable seed file and the request returns 0. Both failures reproduce on `e9046cfa0`. These are a pre-existing feature mismatch and stale seed expectation in an unrelated test. The strict KV attestation and descriptor settlement test passes with the production VFS features. See `vfs.log`, `pre-host.log`, `vfs-candidate.log`, `pre-vfs-candidate.log`, and `vfs-kv-guard.log`. |
| D35 ownership inventory | FAIL | `tools/audit_d35_ownership.py:236` reports `timer_server`, `sunlight-swapd`, and `sunlight-kv` in both inventories. The entries are the feature-gated zram lifecycle/pressure launches and the persistent-KV qualification launch in init. The ordinary KV path remains the supervised Sunlightd unit. This is a pre-existing source-census finding. The gate, launch paths, and baselines remain in place. See `d35.log`, `pre-d35.log`, and both inventories. |

### Storage selection and settlement

- **PASS** for both startup choices. The guest logs show authenticated mount
  inventory reaching the VFS runtime before the daemon reports
  `Session storage ready` on a diskless guest or `State storage ready` with
  protected FAT. The read-only inventory reports committed device
  attachments. A bare root-tmpfs `/state` directory is not an attachment.
- **PASS** for the selected paths and guard review. VFS admits the exact
  attested session log paths only under the retained root tmpfs and private
  parent metadata. The FAT path must resolve into the protected, sourced
  `/state` FAT attachment. Ordinary session log opens were denied again.
  The strict and no-growth guards reported zero findings.
- **PASS** for normal lifecycle. Init performs the required publication
  before the managed daemon starts. Selection is fixed per daemon lifetime.
  Protected attachment withdrawal through the ordinary unmount path is
  refused by VFS. Shutdown synchronizes and retires the attachment after
  descriptions settle. A new daemon evaluates inventory again. No automatic
  transfer between stores is part of this contract.
- **PASS** for failure-path source review. Inventory errors and an
  unprotected inventory row at `/state` fail startup. OPEN and replay errors
  fail the selected backend before registration. A failed FAT append returns
  failure on the same backend. The historical full-volume and torn-tail
  evidence above remains applicable.
- **PARTIAL** for detailed resource accounting. The protected FAT native
  control reached ACPI S5 with zero file descriptions and references, no
  active lease, and no unresolved block operation. No per-request settling
  measurement was made for IPC handles, allocations, or live heap.
- **NOT_RUN** for concurrent mount publication during the inventory scan,
  injected inventory-permission failures, and interrupted in-flight writes.
  Ordinary publication ordering and protected withdrawal rules are the basis
  of the production lifecycle contract.

### Extended application session failures

The long diskless run exposed two failures after the original pointer
coordinate problem was resolved. Calendar eventually logged
`[CALENDAR] panic` while it was polling Reminders previews. Both apps used
fixed 512 KiB bump allocators that discarded every deallocation, including
the temporary keys, values, and lists allocated during preview refreshes.
Both now use the existing reclaiming userspace allocator. The retained panic
handler did not log its location, so the exact allocation that triggered the
panic is unknown.

The same guest returned a daemon error for `sunlight-kvctl stats` while
inline `sunlight-kvctl get app.calendar.index/all` still returned `1`. The
stats dispatch emits that error when its reply SHM allocation fails.
After an ordinary managed restart, stats and the inline read succeeded
again. The session log and transcript preserve both outcomes. This
distinguishes the observed reply-allocation failure from loss of the stored
record. The reply-page lifetime predates KV-01. In baseline `e9046cfa0`
and in this tree, GET_SHM2 and stats allocate daemon-owned pages and
`finish_reply` does not unmap that owner view. The consumer releases its
own mapping. This is a separate shared-memory settlement limitation. The
exact resource limit hit in the guest was not measured, and the reply
protocol was left in place.

On protected FAT, Reminders displayed `Saved in memory only` after a save
and edit, but the CRC-checked closed-image log contains both `tern` and
`tern two` and the latter reopened after a power cycle. A store operation
spans several KV requests and an error does not establish that all writes
failed. Reminders now reports unconfirmed KV saves, updates and deletes.
The exact failed request for the original status is unresolved. The current
app also demonstrated normal successful status and reloaded a reminder
date entered with slashes as `2026-12-06` with time `09:15`. See
`fat-app/reminders-created.png`, `fat-app.records.log`,
`fat-reboot/reminders-recovered.png`, and
`current-fat/reminders-date-reloaded.png`.
