# SUNLIGHT-IDLE-01 — idle CPU audit, 19 December 2026

**The desktop is saturated without Tasks Monitor.** In three fresh KVM2 boots, both cores accumulated zero halt time from desktop +60 to +240 seconds. VFS and MemoryDB together accounted for 82–83% of machine capacity. The host independently recorded 1.95–1.96 CPU seconds per second in KVM threads. This is a reproducible high-load reference, **not** a low-noise qualification environment. Neither screenshot is a baseline. In particular the reported 41.6% Display share did not persist here.

## How to read the evidence

[Machine-readable ledger](sunlight-idle-01-results.json). Raw files under `target/idle-01/`: per-run serial, QEMU command and identity in results.json, health, input, screenshots, binary telemetry and monotonic host thread samples in times. The initial workspace was dirty at 332d37c54bbe1c3f05543f0e2c3b736236d8a0af. Reused the archived **ordinary** DISPLAY-LATENCY-03 release (ABI 5, damage-only), not the later trace image or an assumed reproduction of today's tree. SHA-256:

- ELF 0a1b8b3c46e037a1e4154e02082bad11cc1b59c6fddd54412da305ad42dc2eae
- auto ISO 705d7c513256ec987b2ce62a747137e1f6f69ead87a00acbe17cdb3e17c4caef
- periodic ISO cf82e44849c4e9b63cc87bc89b2f125978aa325d0d2c124429c9ca2dcc12dd7c

From repository root: `python3 target/idle-01/collect.py target/idle-01/fresh --ordinary --smoke --mode long`. Requires retained display-latency-01/03/05 and time-hr-05f fixtures. PC BIOS, KVM host +invtsc, 2 GiB, 2 CPUs, no NIC, HDA null backend, fresh 64 MiB BOOT and MEDIA snapshot drives with the same dormant probe and shutdown utility, no provisioned identity state. Login and Vortex wallpaper decode mark desktop start; desktop.png confirms 1280×800 VirtIO 2D. Admission by serial, not requested flags. Guests disposed by harness termination; no shutdown credit. Independent instances ran concurrently on a 16-logical-CPU host with other trials/builds. Host wait is material; do not treat these as three isolated latency trials.

## Accounting audit

[Scheduler](../../kernel/src/sched/mod.rs#L1187) charges open task intervals using monotonic nanoseconds, checkpoints voluntary yield, and projects the current interval at snapshot time. [Idle clocks](../../kernel/src/sched/accounting.rs#L30) independently bracket STI/HLT through interrupt entry or return, including an open halt at read. The per-core seqlock can fall back to prior counters after contention. Busy is elapsed minus halt, including scheduler, kernel, interrupt and any host descheduling outside halt. Syscall and interrupt time can accrue to the current task while charging is open. There is no independent IRQ or scheduler nanosecond bucket. Do not label the entire residual kernel time.

[Publication](../../kernel/src/telemetry.rs#L278) caps at 64 task rows and 64 cores. ABI 6 appends uptimes; the prefix used here is common. The collector reads the ELF .telemetry section by QMP memsave, validates magic/version and an unchanged even u32 sequence; it does not pause the VM or launch a GUI sampler. Samples are publications, not instantaneous reads. [Reader](../../sunlight-telemetry/src/lib.rs#L628) matches u32 PID and low 32 generation bits, baselines new rows, uses saturating u64 deltas and groups thread runtimes before division. A generation wrap can alias. Group IDs and individual rows are retained in the ledger; do not sum parents and groups. Exits, truncation, charging boundaries and skew can leave unmatched time. [Arithmetic](../../ipc/src/cpu_accounting.rs#L34) uses u128 products and clamps positive basis points to 1–10000. Tasks Monitor renders these values and complementary idle; visual rounding and tiny positive floors need not sum to 100.

Task share = Δruntime / (Δsample time × online CPUs); per-core = Δbusy / Δelapsed; system = ΣΔbusy / ΣΔelapsed. Legacy pre-v4 totals estimate from rows. One full CPU on KVM2 is 50% machine. The analyzer checks busy + idle = capacity before rounding. The independent task sum leaves 10.87–11.08 percentage points unexplained. System saturation is well supported; precise attribution is incomplete.

Logical global ticks advanced at 100/s. The published timer_irqs field copies core.timer_ticks from Scheduler::tick; it is not an independent physical vector counter. Early one-shot paths can service deadlines without an ordinary scheduling tick. Do not multiply interrupts by 10 ms or infer work by sampling the current PID at tick boundaries. Such sampling aliases periodic work and misses short dispatches. Coarse fallback quantizes runtime itself. Ordinary zero schedule/wake fields are gated, not measured absence. No direct IPI count, continuous queue integral, or hardware residency MSR was collected.

## Ordinary release

| Boot, +60–240 s | Busy cores % | VFS % | DB % | Display % | residual pp | switches/s | host KVM % | host runnable wait % |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| p1 | 100 / 100 | 43.96 | 38.38 | 0.41 | 10.89 | 1245 | 97.47 | 2.10 |
| p2 | 100 / 100 | 44.24 | 38.35 | 0.33 | 11.08 | 1243 | 97.85 | 1.77 |
| p3 | 100 / 100 | 44.46 | 38.31 | 0.42 | 10.87 | 1367 | 97.90 | 1.69 |

Host percentages divide Linux schedstat runtime or queue delay by wall time × guest cores. Surviving QEMU main threads took 0.84–0.87% on this scale; graphics is mixed with device emulation, not separately identifiable. Short-lived workers may be missed. The Python collector used 8.1–8.7 ms CPU per 180 s; endpoint publication costs 628–775 µs. Capture latency is in the ledger, not a causal estimate of observer perturbation. Infrequent screen dumps occur outside sustained windows.

The same release at +60–90 s measured KVM1 100% (coarse), KVM4 56.97% (one-shot), KVM8 30.35% and KVM12 20.58% (qualified TSC but periodic topology fallback). KVM2 override and forced coarse both selected ticks/periodic and measured 100%; Q35 OVMF selected TSC/one-shot and measured 100%. The wide guests show spare CPUs can halt. Changing topology changes placement and timer eligibility; it does not eliminate the two recurring tasks.

Launch through login readiness took 17.34–21.46 host seconds; login to wallpaper took 1.35–1.67 s. Boot and service initialization are ordered in serial but lack independent CPU cuts. The first usable publication was at guest 2–4.02 s. In p1 Display fell from 1.89% in the first five seconds to 0.18% at 15–30 s; machine busy stayed 100%. After +240 s, 200 alternating relative pointer inputs about 50 ms apart raised Display from 0.40% to 0.88%, returning to 0.39% over 15 s. This is input injection, not an input-to-photon measurement.

## Independent attribution

**MemoryDB.** [Native startup](../../wiseowl-memorydb/src/bin_parts/wiseowl-memorydb-native-body.rs#L45) stats /state/wiseowl-memorydb, tries mkdir on error, then requires directory sync. The primary logs show the DB stat returning errno 2 and identity storage unavailable: Io. The mkdir failure maps to Io; the underlying mkdir errno is not established. The separate PersistenceUnavailable branch parks privately. The observed generic error branch at line 480 instead yields forever before identity detection, store initialization, endpoint registration or ipc_recv. It stays runnable without work. No DB client, empty receive, timeout, scan, allocation churn, housekeeping, checkpoint, flush or read/write payload is required in that loop. These zeros follow from control flow, not counters on a functioning database. Healthy startup would block in receive/reply-and-wait at line 661. Its workload and durability were not exercised.

**VFS.** The apparent blocking path is misleading. Kernel default vfs_c2k2b2_candidate transitively enables vfs_c2i1_candidate; [build.rs](../../kernel/build.rs#L652) forwards vfs-c2i1-candidate, which [implies](../../services/vfs_server/Cargo.toml#L731) c1e12 → c1e11 → c1e10 → c1e7 → c1e2-test. [The active loop](../../services/vfs_server/src/main.rs#L282) drains retention, stat and file channels, tries endpoint receive, yields on empty and repeats. A successful copied operation can share a turn with an empty endpoint check. A simple switch to blocking could strand continuations: preserve hints, rechecks, retirement and shutdown. No periodic whole-filesystem scan was established.

In the separate current-tree release with cpu_accounting_diag (diag2, ABI 6), 60 report windows ending at guest seconds 30–90 covered 59.997 s. VFS averaged 45.25%, 7,048 empty try-receives/s, 0 empty blocking drains/s, 0.017 hints/s and 808,225 transport bytes/s. Transport includes protocol copies, not disk data. Use raw completions rather than summing truncated integer rates.

| File channel client → VFS | Open | Stat | Read | Close | Other | Total/s |
|---|---:|---:|---:|---:|---:|---:|
| Vortex shell PID 40 | 240 | 240 | 480 | 240 | 0 | 20.00 |
| MemoryDB PID 36 | 0 | 0 | 0 | 0 | 0 | 0 |
| Remaining observed callers | 0 | 0 | 0 | 0 | 0 | 0 |

That pattern is consistent with four open/stat/two-read/close sequences per second. Counters do not establish filenames or redundant content. No write or enumeration completions on this channel; separate root stat, path walks, SHM, cache and deferred-cleanup CPU are not decomposed. The sustained VFS work is consistent with self-polling, not a database cascade. No fraction of runtime was assigned to individual turns.

**Memory separately.** PID 3 held 96,563,200 private bytes (92.09 MiB). Serial PT_LOAD immediately after VFS spawn shows 0x58cefa8 bytes (88.81 MiB) of read-only image, plus text 0x843e5 and writable segments including 0x42070 memory size. The embedded filesystem seed and constants are mapped image data. Private physical ownership does not imply a live heap or an active file cache. Tmpfs uses 512 KiB chunks with a slot bitmap; unused slots can remain resident. Metadata, stack, request buffers, allocator retention, active data and reserve cannot be separated exactly from these page totals. No capacity change is indicated.

## Activity and dependencies

The separate edges build uses wrap.py on a source copy under target, recording cumulative PID-pair counters after successful enqueue, ordinary reply helper success, and yield syscall entry. No per-event printing. Only PIDs below 64, no incarnation key, deferred replies and non-call transports not covered. Reply OK does not guarantee client consumption. See ledger edges for counts and exact intervals; diag2 file transport is a separate run. Do not merge PIDs across boots.

From 21.000 to 31.020 guest seconds before Tasks launched, MemoryDB 36 yielded 279,141 times (~27,858 iterations/s), VFS 3 yielded 84,244 times (~8,408/s). These are voluntary dispatch requests, not necessarily switches. DB had no ordinary calls in this interval. Independent diag2 wake deltas for both were zero while consuming most CPU. No evidence of periodic DB wakeups. Exact ready versus blocked residence is unavailable; elapsed minus charged time includes scheduling and measurement gaps.

| edges initiator → Display 22 | Other calls | COMMIT_FRAME | EVENT_POLL | Reply OK |
|---|---:|---:|---:|---:|
| Vortex 38, static 10.020 s | 50 | 10 | 50 | 110 |
| TTY 4, same | 2 | 0 | 0 | 2 |
| PID 8, same | 10 | 0 | 0 | 10 |
| Tasks 41, 41.020–51.150 s | 0 | 7 | 54 | 61 |

Vortex submits about once a second even without pointer activity. A clock is plausible but the initiating widget is unknown. Display receives with a maintenance timeout, checks housekeeping at 100 ms and retries lifecycle connection at 2 s. Requests do not prove changed pixels. DISPLAY-LATENCY stage hooks were inspected but no matching per-stage dump was collected. Empty snapshots, panel/dock/clock/animation splits, cursor, actual damage, full redraws, composition duration and transfers remain unmeasured.

Ordinary obs3, 12 s windows, machine busy 100% throughout. Ctrl-equal twice selected 4000 ms; Files partly obscured Tasks. Both applications were reaped before the final closed sample. The earlier observer and obs2 attempts left the search palette open; excluded. Separate mini boot verified window disappearance and continuing task runtime.

| State | Tasks % | Display % |
|---|---:|---:|
| Absent | — | 0.19 |
| Visible 1000 ms | 0.45 | 0.74 |
| Visible 4000 ms | 0.11 | 0.57 |
| Files overlap | 0.30 | 1.13 |
| Closed | — | 1.03 |
| mini visible → minimized | 0.25 → 0.37 | 0.53 → 0.31 |

Tasks creates measurable traffic but cannot explain saturation. Order, additional app activity and one trial preclude precise causal deltas. Fully opaque coverage was not established.

Diagnostic ranking (diag2, first to last task reports inside 30–90 s). Full rows, runnable snapshots, armed deadlines, IPC queue totals and expiration rates are in the ledger. Wake counters include timeout-driven IPC transitions; they are not useful-message counts.

| Task | CPU % | Wakes/s | Receive expiries/s |
|---|---:|---:|---:|
| VFS | 45.27 | 0 | 0 |
| MemoryDB | 39.23 | 0 | 0 |
| sunlightd | 0.80 | 136.1 | 19.4 |
| audiod | 0.78 | 96.7 | 95.8 |
| init | 0.75 | 108.5 | 0.2 |
| tty_server | 0.63 | 103.1 | 95.1 |
| timer_server | 0.30 | 95.8 | 0 |
| Vortex 38 / 40 | 0.28 / 0.27 | 23.1 / 18.0 | 4.9 / 2.0 |
| Display | 0.24 | 11.1 | 0 |

Thermald independently reported ten samples and eleven timeouts in ten seconds. The CPU diagnostic report alone averaged 170 ms per roughly 5–6 seconds, excluding VFS output and extra edge counters. It perturbs timing substantially. Never use these builds for latency acceptance.

## Benchmark limits and next decisions

Saturation and host queue delay are confounders. No matched low-pressure control was established. No paired IPC latency, absolute sleep or receive overshoot, analog clock, submission/composition, VFS read latency, MJPEG or underrun distributions were obtained. Neither historical failures nor their variance can be attributed. Repeat those short probes on isolated matched releases before and after each independently approved correction, including audio and memory checks. Keep prior qualification records intact.

1. **02 ready for failed-start parking only.** Eliminate perpetual yield with the existing private blocking pattern, handling endpoint failure without spinning. Preserve failure visibility, restart rules, identity checks, sync and readiness. High potential (38 points charged), moderate lifecycle risk. Verify healthy storage separately. No evidence for changing persistence or database maintenance.
2. **03 ready for VFS wakeup design and tests.** High potential (44 points charged), high lost-wakeup risk. Require atomic drain/recheck/park and prove every continuation, registration and deferred cleanup can wake it. Use absolute receive deadlines only for real timed obligations. Then identify Vortex paths before caching or notifying on changes.
3. **04 hold optimization.** Trace per-client accepted damage through actual presentation first. Keep damage-only replay. Coalesce dirty clock/panel work only if redundant output is established. Small observed static share, visible responsiveness risk.
4. **05 blocked.** Even subtracting both task shares leaves roughly 17–18 points, not a forecast: dispatch overhead may fall or other work expand. Below 10% is plausible but unproved; below 5% needs fresh accounting and wakeup measurements. Require no empty spins, near-zero inactive service work, no unnecessary composition, stable memory and matched interactive tails. Retain existing halt, quantum, priorities and clock policy. No arbitrary delays.
