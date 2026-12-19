# SUNLIGHT-IDLE-03 — VFS blocking receive, 19 December 2026


## Measurements

Run from repository root: python3 target/idle-03/run.py target/idle-03/new --ordinary --smoke --mode long. IDLE-02 collector, PC BIOS KVM2, 2 GiB, 1280×800 VirtIO 2D, damage-only, no NIC, disposable BOOT/MEDIA, TSC and one-shot verified by serial. Tasks launched only after +240. Parallel guests and builds introduce host noise. QMP reads stable telemetry and host schedstat; no task CPU inferred from host usage. Ledger includes wallpaper-ready through +30/+60/+180 and settled +60 to +90/+120/+240. Core idle is per CPU; host and task figures use two-core capacity.

| +60–240 s | Guest % | VFS % | VFS ms | Display % | Host vCPU % | QEMU % |
|---|---:|---:|---:|---:|---:|---:|
| IDLE-02 | 54.49–57.96 | 44.71–45.22 | — | — | 53.47–54.48 | — |
| p2 | 11.17 | .284 | 1019 | .347 | 10.47 | 11.56 |
| p6 | 11.32 | .285 | 1027 | .342 | 10.56 | 11.68 |
| p7 | 10.40 | .267 | 959 | .267 | 10.52 | 11.63 |
| p9 | 10.33 | .259 | 932 | .237 | 10.59 | 11.64 |
| p10 | 9.92 | .244 | 878 | .233 | 10.16 | 11.18 |

MemoryDB stayed at zero additional charge. VFS private bytes 96,571,392 at both boundaries in each run. All five ended blocked and reached S5. p1/3/4/5/8 used ticks and were excluded. Below 15% throughout these settled averages; below 10% once; never below 5%. No zero-client desktop or continuous allocation trace. Stable private bytes cannot prove zero heap churn.

Separate cpu_accounting_diag guest, seconds 30–90: 59 reports spanning 60.39 s; 990 copied file completions, 16.39/s. Zero reported empty try drains, no VFS receive expirations, 14.55 IPC wakes/s. Empty hint drains are not receive attempts. No exact per-task dispatch, receive-entry, successful endpoint message, lease-check or queue-residence counter. Reports cost ~365 ms each on average; use ordinary CPU for acceptance.

| Diagnostic task | CPU % | wakes/s | receive expiries/s |
|---|---:|---:|---:|
| Vortex 40 | 4.058 | 14.62 | 1.63 |
| audiod | 1.071 | 91.73 | 91.12 |
| sunlightd | .913 | 127.37 | 18.18 |
| init | .908 | 102.89 | .24 |
| tty_server | .828 | 97.74 | 90.13 |
| timer_server | .356 | 91.17 | 0 |
| Vortex 38 | .332 | 22.04 | 4.68 |
| Display | .316 | 10.15 | .02 |
| Account broker | .279 | 45.89 | 45.89 |
| VFS | .251 | 14.55 | 0 |

PID 40 alone completed 198 opens, 198 stats, 396 reads and 198 closes. Vortex wallpaper worker calls load_desktop_config and load_desktop_icon_overrides on a 500 ms wait cycle, both reading /root/.config/sunlight/desktop.toml. Two reads of configuration per cycle with five operations each explain the nominal 20/s; path attribution is source inference. Investigate change notification there and input/audio timeout obligations separately. Panel and notifications lack separate reliable attribution. niced .0071%, networkd .0046%, net_server .0013%, timed .0011%, MemoryDB zero. IPC wakes are not message counts. No other service changed.

## Performance refusal

Matched native probe on IDLE-02 ordinary and this ordinary release, FAT 512 KiB fixture, one guest each. Serial I03 in before/after. Idle means client silence; Vortex remains active. First stat after 1/10/60 seconds: 3.94/4.71/3.06 → 10.88/7.86/2.89 ms (one each). Nearest-rank tails and maxima in ledger. Loaded phase launches a 64-read child, not continuous guaranteed overlap.

| Median ms | Polling | Blocking | Polling with child | Blocking with child |
|---|---:|---:|---:|---:|
| stat | 3.44 | 9.99 | 4.50 | 9.99 |
| open + close | .99 | 9.95 | 2.18 | 1.94 |
| 64 B | .66 | 9.90 | .68 | 10.01 |
| 4 KiB | 1.48 | 9.91 | 1.44 | 10.02 |
| seek + read | 2.20 | 19.69 | 2.15 | 19.97 |
| enumerate | .45 | 9.95 | .47 | 9.82 |
| 512 KiB incl. FNV | 277.71 | 1241.11 | 271.92 | 1201.63 |

32 samples per cell except enumeration 16 and sequential 1. Quiet throughput 1.80 → .40 MiB/s. Mixed phase wall time .807 → 3.191 s including launch, logging and reap. No independent device-only completion timing. The 10 ms steps match last_wake_tick coalescing and the BSP 100 Hz readiness scan. A copied publication does not enqueue an ordinary endpoint message. Once parked, the owner cannot make the next synchronous read immediately runnable itself. A separate discarded trial yielding after successful completions improved quiet 4 KiB to 3.37 ms but enumeration remained 9.83 ms and sequential took 621 ms. It did not fix the wake boundary. No polling fallback or kernel change. An immediate publication wake requires separate transport work outside scope.

## Compatibility and limits

- Both guests produced independent host FNV-1a 2398395845 twice, child exit 0 with an open FD, /tmp create, write, dup, seek/overwrite, append, rename, reopen (aXcd), truncate to zero, unlink and negative stat. Both reported file sync Unsupported, directory sync Failed, /mnt mkdir Failed and subsequent NoEntry. Preserve those baseline failures. No forced mid-I/O death, delayed device, hot removal, outstanding S5, inheritance or exact descriptor/namespace/IPC settlement credit. No native USB matrix. Normal S5 and independent completion without a subsequent client request were observed.
- KVM1, KVM4, coarse, Q35 OVMF KVM2 and corrected periodic override passed health and S5. Initial periodic image mismatch failed telemetry; retained. TCG1 reached Tasks but cursor positioning failed. Desktop runs show Tasks, Files and Terminal; apps also showed Edit, Calculator, Calendar and System Preferences. Reminders and Recorder presentation unverified. No full picker, navigation, save/reopen or repeated closure matrix.
- Melody Mina audio2 reached EOF and reaped all three players with zero reported underruns. Last sampled positions WAV 5896, Ogg 1823, MP3 2816 ms, not exact durations. Initial audio harness expected an absent boot tone. MEDIA-04 original probe submitted 120/150 frames in 5 s each at 320×240/24 and 640×360/30. Intervals median/P95/max 40.09/50.24/166.95 and 30.37/40.36/42.57 ms. I/O stage medians 10.79/8.07 ms, not isolated VFS latency. Cleanup 3/0/0/0, matched allocation counts, exit 0. Both on tick fallback. No controlled additional file load, independent decoder stall count or physical presentation claim.
- Ordinary and diagnostic builds passed. Host logs tests, more and media: 855 passed, 1 failed, 3 libc secret_store filtered. VFS boot_root_seed_precedes_registration_and_writable_service_publication unwrapped None in unchanged file_channel.rs:111; baseline status unconfirmed. No full workspace pass. Only VFS main.rs, directory/attachment/native.rs and the two IDLE-03 documents are milestone changes.

## Decisions

1. Idle correction: pass under ordinary desktop traffic.
2. Blocking/wakeup: observed pass for ordinary work; lifecycle partial.
3. Storage completion: partial; controlled pending cases open.
4. Filesystem compatibility: partial; failures above remain.
5. Interactive performance: fail.
6. Production: blocked by latency and incomplete lifecycle coverage.
7. IDLE-04: investigation only; no optimization acceptance.
8. IDLE-05: blocked; system targets and responsiveness not jointly met.
**Engineering candidate only.** Idle CPU passes; interactive performance fails. The release results below are for the direct blocking variant. See [ledger](sunlight-idle-03-results.json). Raw commands, inputs, serial logs, host schedstat, telemetry snapshots, screenshots, builds, discarded experiments and test logs are in `target/idle-03/`. IDLE-01 and IDLE-02 remain historical evidence. Existing uncommitted MemoryDB startup parking and damage-only composition are included.

## Execution and ownership

Kernel default vfs_c2k2b2_candidate transitively selects vfs-c2i1-candidate and vfs-c1e2-test. Despite the name this is the **ordinary release**. See kernel/build.rs and services/vfs_server/Cargo.toml. Previously after each drain it ran ipc_try_recv, process_yield on None, then immediately repeated (polling.rs). IDLE-01 measured ~7,048 empty attempts/s. The non-c1e2 branch already used ipc_recv and ipc_reply_and_wait and is unchanged.

```text
services/vfs_server/src/main.rs::_start
  seed RAMFS, tmpfs pages, fstab, self-tests, authenticated registration
  |
  +-> drain_retention -> runtime/control.rs::poll_control_inner
  |     snapshot/status by epoch, retire, up to 16 NEXT per epoch
  |     root/cwd, inheritance, caller/description release, reply/ack
  |   drain_stats -> authenticated active epoch, <=64 next/input/complete
  |   drain_files -> reap cancelled leases, optional disconnect withdrawal
  |     <=64 file_next -> RetainedStorage::dispatch or dispatch_file
  |     synchronous device I/O / namespace work -> copied completion
  |   optional USB acquire/read/revoke; fixture-only exit/withdraw checks
  |   checked receive on registered ep:
  |     FIFO request -> handle_request -> ipc_reply -----------------+
  |     kernel control hint -> no ordinary reply -------------------+
  |     scheduled lease/probe deadline or cancellation -------------+
  |     fatal receive failure -> log and exit                       |
  +----------------------------------------------------------------+
```

The normal c1e10 path separates file draining from lifecycle work; older builds may additionally pull eight files per retained registration. Bounded passes retain channel order. Malformed input, withheld test replies, stale registrations and failed copies keep their existing break/continue and kernel cancellation semantics. No new replay of dispatched mutations. The d2b withdrawal check precedes the wait so intentional endpoint destruction can run its fixture. The c2j1a sentinel remains checked after drains.

**Why blocking is possible.** kernel/src/ipc/mod.rs and ipc/vfs_registration/wakeup.rs check the ordinary FIFO and then the authenticated owner/endpoint under scheduler serialization before parking. Pending caller delivery, unsent retention, releases, ready stat and pullable file frames across that owner's epochs produce a level hint. The BSP retries readiness including after the check/park boundary. This covers bounded backlog, mapping cleanup, process exit and settlement when pullable. A hint consumes neither NEXT nor reply ownership. The badge-zero, no-payload discriminator in ipc/src/vfs_rpc/retention/transport.rs excludes ordinary stamped senders. No separate multiplexor or application notification is required. A status-only change without work is observed at the next drain; there is no new registration event subscription.

One ordinary owner endpoint. Checked ipc_recv_result handles WouldBlock handoff internally. No server-created deferred reply. Ordinary requests are handled and replied before another drain or receive, so copied storage calls do not run under a newly acquired ordinary reply target. ipc_reply still uses the original kernel binding and ignores the result as before. Caller cancellation, generation checks and reaping remain transport-owned. Legacy resolver lookup inside handle_request is unchanged; nested success is not inferred. Fusing reply and wait would skip the intervening drain. No new rights, kernel mechanism, shared memory retention, cache sweeper, dirty-data timer or idle allocation loop. Ordinary SHM handling stays in the request path. A dead receive capability exits instead of retrying forever.

**Storage.** RAMFS/tmpfs execute inline. FAT Device::read_block/write_block/flush in directory/attachment/native.rs call the lease transport or USB volume synchronously. No independent completion queue is drained by the outer loop. PREPARE can retain a reservation; ABORT/PUBLISH consume it, while cancellation (0x10b) and USB disconnect (0x110) are queried state, not FIFO messages. These exceptions require maintenance: use the existing one-second USB cadence for outstanding lease checks and probe retries. Each ordinary drain already rechecks them. No scheduled wake for ordinary settled mounts. USB eligibility follows disconnected_attachment, including its exclusion of protected or uncertain media. The optional read profile keeps its existing acquire/read/revoke attempt. No durability change: unmount and SETTLE_SHUTDOWN still check active descriptions, retained state, barriers, grant revocation and unresolved DMA; a refusal is not successful settlement. SunFS codec tests are not live mounting evidence.

HR-06A.4 accepted syscall 196 within the native envelope, including quiet blocking, FIFO, cancellation and replacement. It did not qualify this consumer. ipc_recv_until is confined to these real obligations; both absolute and indefinite waits share control readiness. Deadline capacity or clock failures are not silently treated as timeouts. The additional lease detection delay and fatal receive path remain unqualified. Historical SMP iretq and other guest failures remain open.

