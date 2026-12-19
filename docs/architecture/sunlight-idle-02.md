# SUNLIGHT-IDLE-02 — 19 December 2026

MemoryDB consumed zero additional charged nanoseconds in all four admitted KVM2 settled windows. Guest busy fell from 100% to 54.49–57.96%. Native database readiness remains blocked. See [measurements](sunlight-idle-02-results.json) and target/idle-02/ for serial, commands, health, screenshots, times, binary snapshots, build and test logs and probes.

## Why startup fails

The ordinary PC BIOS fixture has BOOT and MEDIA, no trusted persistent state. The initramfs entry in sunlight-fs/src/ramfs.rs is not proof of a live durable namespace. Kernel main.rs selects the protected /state target for a primary SUNSTATE superfloppy with SUNLIGHT_TRUST_LEGACY_STATE=1. VFS stages and commits the leased FAT volume (directory/attachment/native.rs); the supervisor starts MemoryDB as root after VFS. In trustedFresh and trustedExisting both lease commits preceded DB startup. Providing the volume alone does not fix this.

1. Ordinary p2 serial: PID 36 root stat request 32 returned errno 2. Native libc mkdir mode 0700 then returned Access, **EACCES 13**. The same denial occurs on fresh trusted storage. Kernel sys_mkdir routes namespace mutation to the VFS file channel. DirectoryPair::mutate calls mkdir_beneath, which authorizes before creation. authorize_write uses Actor::User, even for UID 0. sunlight-fs/src/policy.rs denies service state without scoped authority; runtime.rs maps OperationNotPermitted and PermissionDenied to 13. service_errno_raw preserves 13. This path lacks service-scoped admission; it is not evidence of a read-only FAT device or a startup race.
2. With the directory precreated by mmd on a disposable trusted disk, lookup succeeded. dir_sync failed: syscall 154, kernel/src/arch/x86_64/syscall.rs sys_dir_sync returns EIO (5) for valid paths without invoking a filesystem barrier. libc reports Failed. This independent defect blocks even preprovisioned startup. No supported healthy native path was found. The older native source comment describing FAT sync is not the live syscall route.
3. Previously mkdir lost the error as Io and yielded forever. Only PersistenceUnavailable used an unchecked private receive loop. Now only NoEntry triggers creation; stat, mkdir and sync log their native error before conversion. All explicit identity, activation and DB startup failure loops use suspend_startup in wiseowl-memorydb/src/bin_parts/wiseowl-memorydb-native-body.rs. A single unpublished owner endpoint blocks without a deadline. Zero token, checked receive failure or unexpected delivery exits 1 instead of repeating. The IPC helper handles kernel WouldBlock handoff internally. The unrelated panic handler and healthy protocol are unchanged.

No storage notification subscription exists here. Parking holds the process and one private endpoint, publishes no readiness, and avoids repeated writes, allocations, logs and timers. Recovery requires restart after provisioning; no timed retry or second writer. The sunlightd unit specifies on-failure, 1 s, burst 5 per 60 s; the parked process does not trigger it. No volatile fallback, identity generation or adoption before the durability gate. Native service authorization, directory barriers and subsequent persistence need separate qualification. No access rule was changed.

## CPU and host

IDLE-01 archived ABI 5 baseline vs current ordinary release ABI 6, same common telemetry prefix, PC BIOS KVM2 2 GiB VirtIO 2D damage-only 1280×800, qualified TSC / LAPIC one-shot. Separate concurrent boots, not isolated latency trials or identical source revisions. Rebuilt the native service with tools/build.sh flags before kernel packaging and verified embedded bytes. Ordinary ELF SHA256 8761e26d84aa4523331cdb35d925a57169ac80fcba4784975e0506c4bdd9398c. Run guest.py under target/idle-02 from repo root with a new output directory and --ordinary --smoke --mode long. report.py uses IDLE-01's decoder. Tasks starts only after +240. Excluded p1 (ticks). Desktop ready to +60 is settling; startup before wallpaper is not separately timed. Windows below begin at +60. Percent of two CPUs except per-core idle. QEMU sums surviving threads; vCPU is a subset. JSON includes absolute ns, ready-relative cuts, actual intervals, per-core idle, host queue delay and original baseline deltas.

| Run | Seconds | Busy | Idle 0 | Idle 1 | DB | VFS | Display | vCPU | QEMU |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| p2 | 30.00 | 60.71 | 76.58 | 2.01 | 0.00 | 44.00 | 0.47 | 52.24 | 53.37 |
| p2 | 60.00 | 59.75 | 78.04 | 2.47 | 0.00 | 44.45 | 0.51 | 53.10 | 54.11 |
| p2 | 180.00 | 57.96 | 81.03 | 3.05 | 0.00 | 44.71 | 0.42 | 53.47 | 54.50 |
| p3 | 30.00 | 61.46 | 76.29 | 0.79 | 0.00 | 43.94 | 0.58 | 52.05 | 53.16 |
| p3 | 60.00 | 59.99 | 79.16 | 0.86 | 0.00 | 44.30 | 0.50 | 53.09 | 54.09 |
| p3 | 180.00 | 57.94 | 82.73 | 1.39 | 0.00 | 44.71 | 0.38 | 53.51 | 54.52 |
| p4 | 30.00 | 54.77 | 90.39 | 0.06 | 0.00 | 45.13 | 0.25 | 54.71 | 55.79 |
| p4 | 60.00 | 54.77 | 90.39 | 0.07 | 0.00 | 45.08 | 0.27 | 54.71 | 55.77 |
| p4 | 180.00 | 54.49 | 90.91 | 0.11 | 0.00 | 45.22 | 0.24 | 54.47 | 55.49 |
| p5 | 30.00 | 55.02 | 89.97 | 0.00 | 0.00 | 44.99 | 0.26 | 54.79 | 55.87 |
| p5 | 60.00 | 54.95 | 90.00 | 0.09 | 0.00 | 44.97 | 0.25 | 54.83 | 55.88 |
| p5 | 180.00 | 54.50 | 90.86 | 0.14 | 0.00 | 45.10 | 0.23 | 54.48 | 55.51 |

Before: DB 137.69–138.40 CPU s (38.31–38.38%), VFS 43.96–44.46%, Display 0.33–0.42%, host vCPUs 97.47–97.90%. After: VFS rose slightly to 44.71–45.22% (160.36–162.79 s). One core remains nearly saturated. Differences include host contention and current-tree changes.

Separate cpu_accounting_diag boot wake (ticks): PID 36 generation 85, one startup opcode 19 completion. From 10.375 to 63.717 guest seconds runtime remained 16,006,153 ns, wakes and IPC wakes stayed at two, no expiries or subsequent file completions. Includes post-idle UI activity. State 2 and unchanged runtime support continuous blocking. No retry or recurring heap work in the parked path. Per-task dispatch count, runnable/blocked durations and allocation counts are not exported; zeros for those would be guesses.

## Qualification and limitations

- A/B/G: trustedFresh and trustedExisting isolate creation and synchronization. C/D: ordinary missing volume and unprovisioned storage fail closed. E/F/I: hosted recovery.py used a read-only sysfs parent (actual denial 13, not EROFS) and non-directory parent (20); no listener. Restoring a writable parent required restart, then stats succeeded. No live remount or native recovery credit.
- Healthy hosted service: host1.log shows a newly created directory, identity, active database, Unix listener, framed replies, concurrent stats clients and idle socket wait. Linux schedstat stayed at 6,148,435 ns and 96 slices with five descriptors at 30/60/180 s (0% additional CPU). Restart recovered revision 2. First probe incorrectly expected privileged payload reads to fail after deletion. Corrected host2 on fresh storage verified create, superseding update, three reads after restart, tombstone commit, retained privileged tombstone, metadata rejection and unchanged IDENTITY/ROOT digest. SIGTERM teardown is not a graceful DB shutdown. No native registration, reply-and-wait, successful idle or healthy shutdown credit.
- H: one, p2–p5, four, override, coarse, trustedFresh and trustedExisting passed guest health, visible desktop, Tasks launch and last-window closure, Files and Terminal presentation, interactive input and ACPI S5 while DB waited. No independent service stop acknowledgement. Preliminary empty/existing third-drive attempts timed out without S5; only parent 1 committed. Initial periodic packaging missed its ISO; override verified compatibility-override. Early fresh/prepared launch attempts preceded ELF availability. Failed evidence retained.
- Host tests: 94 MemoryDB including process exclusion, 8 identity, 29 sunlightd, 194 IPC including VFS interfaces, 147 filesystem. Native SDK/libc: two secret_store tests stalled beyond 60 s; stopped the combined run and passed 127 with that module filtered. No full-suite pass. Ordinary, diagnostic and trusted releases built.

## Yield inventory and decisions

VFS main.rs:312 repeatedly tries receive after channel drains and yields on empty; preserve continuation and shutdown wakeups in 03. sunlightd wait_for_spawn_cap and sunlight-kbd TTY lookup can yield indefinitely if dependencies never appear. sunlightd stop and tty_server desktop waits have deadlines. Audiod capture try-receive follows timed receive; keyboard normally blocks or uses repeat deadlines. Timer server uses reply-and-wait. Init runtime_resource withdraw is a test-only refusal loop. MemoryDB panic still yields; no panic observed. These are source classifications, not additional measured defects.

1. Idle CPU: pass for failed startup.
2. Storage correctness: blocked on service authority and sync.
3. Healthy operation: hosted functional pass; native blocked.
4. Failure behavior: pass for observed failures; dynamic recovery unsupported.
5. Compatibility: focused desktop pass; full production acceptance open.
6. IDLE-03: ready for independent VFS design only.

Only the native body and these two documents changed for this milestone. IDLE-01 evidence and concurrent edits retained.
