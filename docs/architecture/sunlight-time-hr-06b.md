# SUNLIGHT-TIME-HR-06B — Diagnostic native clock

**PARTIAL, 2026-12-19.** The diagnostic works in healthy guests. Two additional ring-0 faults during launch prevent unconditional acceptance. Opt-in production remains conditional; default UI and multimedia migration remain blocked. See [ledger](sunlight-time-hr-06b-results.json). Paths below are relative to target/time-hr-06b/. The workspace already contained 60a9c5bdc, in-progress cadence, clock and comparator changes, and retained attempts. This review combines those artifacts with bench03, paired01, release04 and trace01–04. Builds differ; do not pool their timings.

## Ownership and protocol

[06A.4](sunlight-time-hr-06a4.md) supersedes the primitive holds in 06A/A2/A3. In kernel/src/arch/x86_64/syscall.rs native 194 reads shadow monotonic ns or information; 195 parks and replays absolute sleep; 196 validates deadline and receive ownership, takes a queued request before expiry, otherwise parks a generation in the shared scheduler queue. Delivery installs a reply target. Replay consumes one outcome. The SDK in ipc/src/lib.rs passes deadline and token, not a relative timeout. No kernel timing, authorization, scheduler or recovery changes here.

sunlight-ui/app.rs connects to Display, creates a decorated surface, maps SHM and owns an idle endpoint. Window::run_with renders before on_ready, dispatches update/window_event and commits dirty views. EVENT_POLL is synchronous: Display returns a snapshot with origin, focus, validity, client ownership, pointer state, queued button/wheel/key information and resize generation. A short call timeout could discard a popped key. Focus can defer a decoded event; resize remaps the surface. Empty polls spend the remaining relative budget on the idle endpoint (normally 200 ms); pending input and up to eight runnable local Ticks can return immediately. IPC on the idle endpoint cannot observe Display input. No general push queue or UI timer service is implied.

The existing deadline-clock feature gates services/sunlight-display/src/deadline_clock.rs and sunlight-ui/deadline.rs. REGISTER checks the window owner and identifies one relay TID. WAIT defers only that relay's reply, freeing Display to serve other clients. The normal Display loop compares routed pointer/capture, geometry, visibility and focus, and checks queued keys/buttons/wheels and close. A readiness reply disarms notification until EVENT_POLL. The relay blocks in WAIT, then makes one READY call to the app endpoint. It never polls. The app validates the badge, replies before snapshot IPC or painting, then calls Window::diagnostic_input. The same endpoint accepts identified synchronous test traffic. This is single-subscriber diagnostic infrastructure, not a general production subscription API.

deadline::wait(ep, None) uses blocking receive; Some(absolute_ns) uses ipc_recv_until. Each turn processes at most one message and rechecks 194 even if messages beat expiry. Tick from an empty snapshot is counted, not scheduled. Replace or clear Option<Cadence>, set dirty for redraw, break for exit. Fixed epoch plus ceil(index × 1e9 × denominator / numerator) avoids early callbacks; integer inversion skips expired intervals in one step. No incrementing hand angle or accumulated relative sleeps. Hide clears cadence; restoration resamples and starts fresh. Closing drops Window (CLOSE_WINDOW, SHM, idle endpoint), destroys the receiver and waits for thread quiescence before unmapping stacks/TLS. No production app registration or default loop change.

## Clock and replay

The standalone [Sunlight Clock](../../services/sunlight-clock/) ships in Start and desktop search. It shares the analog face, uses `sun-font` for the digital time and date, and refreshes once per second through the ordinary window loop. The results below apply to the HR-06B diagnostic; its deadline relay, workload controls and acceptance gates are separate.

Lock presenter and Control Panel date_time use SolarClockWidget. The gated face reuses SolarClockLayout, rays, fixed point unit vectors, thick lines and hub, interpolating neighboring directions. Dark native decorations, orange sweep, centered time/date and zone. The timezone client owns calendar and offset; RTC realtime advances in 10 ms ticks. Attach UTC fractions only to matching civil seconds. Interpolate from a monotonic anchor, refreshing about once per second while drawing and on day wrap or restore. Static deliberately freezes. Manual steps, zone edits, live source change and midnight were not independently injected. Tick phase is set on mode entry; long-term alignment after an intervening step needs verification.

Build release sunlight-kernel with native_document_viewer,deadline-clock; trace adds time_hr_smp_test,time_hr_auto_qualification. Build tools/time_hr06b/Cargo.toml --release --locked with the services/user-space.ld linker script, static relocation, x86-64-v2 and no-redzone. Use wait-trace only with the trace kernel. Retained guest.py pack ELF NEW_DIR and guest.py run NEW_RUN ISO APP --strict-health --workload bench use disposable FAT images and native Terminal. Other workloads: paired, actions, transactions, visual, smoke. Keys 1/3/6, Space, D, Q/Esc; CLI static, far (60 seconds), 1, 24, 30, 60, ntsc; second argument legacy, restore, legacyrestore, load, stop or burst.

## Matched work and pacing

bench03 PC KVM2 one-shot, same executable, renderer and 420×448 window; about 30 host seconds per case plus input delay. Some intervals overlapped host builds or other guests. Rows show deadline turns / legacy update calls, not equal-cost units. Legacy polls may be fewer than updates. Deadline waits include immediate returns. No process CPU inference.

| Mode | Turns / updates | Ticks new / old | Frames new / old | Legacy polls | New timed calls | Heap allocs new / old |
|---|---:|---:|---:|---:|---:|---:|
| Idle | 3 / 150 | 0 / 145 | 1 / 1 | 150 | 0 | 15 / 6 |
| 1 | 33 / 158 | 0 / 153 | 31 / 32 | 158 | 33 | see ledger |
| 30 | 788 / 1090 | 0 / 1085 | 787 / 898 | 1011 | 788 | see ledger |
| 60 | 1186 / 963 | 0 / 958 | 1186 / 963 | 384 | 1186 | see ledger |

Idle had three message wakes (focus and keyboard), no animation. Legacy frames count views, not verified acknowledgements. New frames include the initial frame and successful COMMIT_FRAME replies. Values below are ms, median/P95/P99/max. Due = consumed rational indices through the last callback. Final phase measures lateness relative to the latest represented index, not accumulated overshoot.

| Hz | Due / callbacks / skipped | Overshoot | Callback interval | Final phase |
|---|---|---|---|---:|
| 1 | 30/30/0 | .077/.160/.232/.232 | 1000.002/1000.033/1000.043/1000.043 | .043 |
| 24 | 720/536/184 | .171/75.586/440.674/1316.250 | 41.687/96.592/462.265/1353.777 | .062 |
| 30 | 912/786/126 | .119/45.386/160.433/432.015 | 33.341/60.020/177.539/459.287 | 21.830 |
| 60 | 1802/1185/617 | 9.001/42.602/81.881/91.680 | 18.008/46.543/88.405/106.618 | 1.378 |
| 24000/1001 | 721/721/0 | .136/.353/.627/2.568 | 41.707/41.904/42.211/44.114 | .144 |

At 30/60 median paint was .114/.125 ms, SHM copy .008/.006 ms, submission through reply 12.926/17.656 ms. Worst 24 Hz submission reached 1353.257 ms. The hidden buffer copies to the visible half; no per-frame window allocation. Whole face including background, markers and hands is redrawn together; no separate cost attribution or cache. Display owns damage. Submission dominates typical paint. No physical FPS claim.

## Interaction, transactions and health

- paired01 periodic: static and far each handled 63 pointer and 20 keyboard events in 85 waits with no callbacks. The 1 Hz case handled 58/20 and five callbacks; 60 Hz handled 36/20 and 186 callbacks versus 191 legacy. Minimize/restore: 54 callbacks versus 191 legacy over unequal interaction windows; visibility edges observed, not a precise hidden-time comparison.
- actions03 periodic: click, drag, five resize receipts ending 499×448, mode changes, Escape, minimize/activation by diagnostic helper and title close, relaunch and CPU load (158 callbacks, 177 skipped). No synchronized proof of close inside paint. visual01/{clock,second,static}.png and actions03/{drag,resize,minimized,restored}.png are guest captures. visual01/clock.mp4: 24 live QMP samples, 22 distinct orange masks, 2.08 s encoded.
- release04 PC KVM4 one-shot: static, far, 60, 30 burst and minimized STOP. Match HR06-TX id 18446744073709551615 plus stamp across submit, delivered and reply-complete. Burst: 7,946 ordered messages, 58 pointer events, 209 callbacks, one skip. First 4,096 peer latencies median .149 ms, P99 3.130 ms; input snapshot median .544 ms. Five close acknowledgements, SHM frees, idle and app endpoint releases, joins, zero live heap deltas, exit 0 and reap. No per-process FD inventory or separate compositor allocation census.
- trace04 KVM4 one-shot: 0+1+149+5507+0 registrations, all 5,657 with one terminal claim, revoked endpoints and zero pending absolute receives at each exit sample. Burst: 5,662 messages, 209 callbacks, one skip. First 4,096 sampled sender entry-to-queue median 7.185 µs and receiver ready-to-dispatch 45.799 µs. Dispatch counts include IPC and teardown. These samples do not measure every legacy block or prove absence of every later wake.
- Ten matched clean guests, 53 reaped launches, 22 complete STOP triples including earlier kvm4-stop02, coarse01 (ticks/periodic) and ovmf01 (Q35 one-shot). KBUILD matched retained ELF, all shutdown CPUs reported expected sources and S5 completed. See each hr06b-health.json, results.json and serial.log. ordinary01 earlier ordinary release reached Terminal and S5 without structured build receipts; excluded from clean count.
- actions01/02 missed harness assertions; bench02 external SIGTERM; kvm4-stop01 and trace01 failed TSC admission. trace02 and trace03 both logged #13 at serial line 1626, CPU0 PID42 ring 0 RIP 0xffffffff800000fd error 0xa6d0 before clock entry, auto and periodic respectively. Excluded. Preserve the original seventeen faults, candidate queue panic, STOP 30016, unexpected demotion and SCHED-PERF-01 independently. No causal attribution or exception changes.
- 1,027 passing host checks across retained and refreshed suites (not summed reruns): libs-current.log, ui-final.log, display-current.log, kernel-tests.log, regressions/host.json and cadence-current. Retain stale rlib compilation failure separately. No new physical media qualification.

Next: investigate both structured launch faults under kernel stability, then repeat matched clean input and teardown with FD accounting and civil-time transitions before considering opt-in use. No production rollout.
