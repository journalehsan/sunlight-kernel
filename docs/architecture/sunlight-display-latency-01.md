# SUNLIGHT-DISPLAY-LATENCY-01 — Native presentation

**PARTIAL · December 19, 2026.** Independent release audit at 332d37c54 plus opt-in probes. No production rollout. [Machine ledger](sunlight-display-latency-01-results.json); evidence paths relative to target/display-latency-01/. The earlier [clock](sunlight-time-hr-06b.md) bench03 serial line 841 says **Limine**, 1280×800, not VirtIO. Its 17.656 ms is a caller interval, not measured scanout or even necessarily time spent waiting for a reply to be generated.

## Live path and contract

~~~mermaid
sequenceDiagram
 participant A as Native app / Window
 participant K as Kernel IPC
 participant D as Display main thread
 participant G as Kernel VirtIO 2D
 A->>A: Draw in mapped SHM; finish paint
 A->>K: COMMIT_FRAME(window, overlays)
 K->>D: FIFO dequeue and receive
 D->>D: Match owner and ID; sample eligible preview
 D->>K: Generic REPLY
 par Independent progress
 K-->>A: Ready, eventually return from ipc_call
 A->>A: May already paint next frame
 and Serial Display work
 D->>D: Damage, redraw visible scene into shared GPU backing
 D->>G: GPU_FLUSH(rect)
 G->>G: TRANSFER_TO_HOST_2D then RESOURCE_FLUSH
 G-->>D: Command results
 D->>K: Next receive opportunity
 end
~~~

Source locations in this instrumented checkout. D = services/sunlight-display/src/main.rs, U = sunlight-ui/app.rs, K = kernel/src/ipc/mod.rs. Execution is in the owning user process unless marked kernel.

| Stage | Owner, source and synchronization |
|---|---|
| Create and map | U:390,440,455; D:9385,9419,9548; services/sunlight-display/src/surface.rs:88. Display validates geometry, creates SHM, retains mapping, returns size, pitch and capability. Client maps once, separately sends title. U:760 and D:1052 replace on resize, U:856 and D:10426 close through the owner path. No frame lease. |
| Render and publish | tools/time_hr06b/clock.rs:163,166; U:967,380,806. T0–1 wraps paint; T2 coincides with T1 for this probe. Pixels already live. U:818 only copies if two frames fit. U:825 builds overlay words; T3–4 callback is before message construction. Ordinary U:991 runs update/view on dirty; diagnostic tools/time_hr06b/clock.rs:352 uses absolute rational cadence, skips missed indices. |
| Submit and receive | ipc/src/lib.rs:760,1710; K:539,583,1357,1800ff. Synchronous ipc_call, no per-frame timeout or presentation deadline. Validated endpoint, generation and sender badge; queue push T5, pop before T6. Either direct available work or receive wake/replay. Waiting can include other callers, previous redraw and dispatch. |
| Accept and acknowledge | D:10146,3501,10170. T6 user receipt, T7 handler entry, T8–9 just before reply. Linear ID **and** owner lookup. Eligible preview samples at most 96×64, at most 64 previews (ipc/src/lib.rs:1837); bounded storage, not a full copy. The same REPLY is attempted even on lookup miss. U checks the label only. No frame serial, snapshot guarantee, release, redraw success, device result or vblank in that reply. |
| Resume | K:993,1186, wake_terminal; T10 Ready store in blocked path; T11 first app sample after return. T10 can precede return from ipc_reply. T11 includes dispatch, syscall return, wrapper and timestamp, not pure scheduler delay. No reason to require T11 before T12. Client may run while Display reads the live surface; ack permits normal API progress but provides **no exclusive reuse fence**. |
| Damage and redraw | D:10175,10197,1675,5411. After reply: overlay/focus bookkeeping, title String construction, first-frame flag, full first damage or whole chrome bounds. T12 immediately before marking, T13 redraw entry. No waiting for a refresh tick. D:3917,4681,5325,5140: reuse back buffer, clear unless replaced, composite visible layers in order, panel and transient UI then cursor. T14 immediately before present. |
| Output | D:5157,3956,4020,5814,6278. T15–16 surrounds all dirty-region presentation, including bookkeeping. VirtIO draws into attached storage; syscall 122 kernel/src/arch/x86_64/syscall.rs:16988 takes device guard then issues both commands. sunlight-virtio/src/gpu.rs:640,673,798,961,973 publishes descriptors, notifies, bounded spin-polls used ring, checks responses. Completion evidence available internally, not separately timestamped here. End means call returned, not proof of success; no physical T17. Limine copies rows to mapped framebuffer; VMware copies, fences and requests SVGA update, untested here. |

Display owns input, window state, maintenance, composition and synchronous device calls on one service loop (D:9290–9355). One message per turn, no explicit drain batch or fixed per-turn time budget. A new arrival during redraw waits for the next receive, not necessarily a whole refresh period. The nominal blocking receive alternative exists but D:4495 always supplies a timeout capped at 500 ms for sweeps; 100 ms overlay/notification checks, mode deadlines, 100 ms maintenance and 2 s lifecycle retry can shorten or add work. An arriving IPC wakes the receiver. Software cursor restores and saves small regions (D:5170); chrome hover or drag can redraw. Hardware upload/move helpers D:5205,5253 are inactive on this VirtIO path. The experimental cooperative cube poll (cube.rs:434) may supply a deadline when active. Registration of sunlight-gpu-comp is not use of that renderer. [05H](sunlight-gpu-comp-05h.md) and [05I](sunlight-gpu-comp-05i.md) retain their independent settlement limits.

No unconditional 1, 5, 10, 16, 16.667, 20 or 33.333 ms Display limiter or vblank wait was found. The 100 Hz compatibility tick, 1–200 ms UI idle budget, 16 ms runnable polling constant, eight local ticks and 30/60 Hz application deadlines are different mechanisms. Device command completion is not vblank. See submit_near_ms_500us in the ledger for counts within ±0.5 ms and arrival_during_comp for intersections with prior drawing; proximity does not establish synchronization.

## Memory and damage

One XRGB word per pixel, tightly packed stride 4W for these clients, minimum allocation 4096 bytes, mapping in pages. U:382 uses a hidden half **only if** capacity ≥8WH. CREATE returns max(4096,4WH), not twice that. This corrects the earlier generic hidden-copy interpretation: zero application publication copies at every tested size. The so-called copy sample measures wrapper/clock overhead. The clock repaints the face, not just a hand. A new frame has one clipped SHM-to-scene pass per visible layer (opaque rows can memcpy, rounded or alpha surfaces read/blend/write); no full private snapshot. Background replacement can skip clear. Panel and overlays may be touched again. VirtIO adds zero guest framebuffer copies and one logical host transfer per flushed region; Limine adds one region copy. No single invariant full-desktop memcpy count across backends.

DirtyList (services/sunlight-display/src/dirty.rs:7,29,63) clips via D:1675, merges adjacent or overlapping regions transitively, retains eight, falls back to full on overflow or empty. This limits final transfer, **not** redraw traversal. U:825 overlay rectangles are not damage. A one-pixel write can be made directly in SHM; unchanged commits are not suppressed. Even a seconds-only update requests whole chrome after first present. D:1692,4681 skips invisible/minimized content and rolled-up clients skip content; no general subtraction of covering windows. A matched commit still enters redraw. Decorations include ambient and focused halos traversing expanded bounds (D:4623), title, controls and rim. Compositor retains masks, cursor-under storage and previews, not a cached complete decorated scene. Wallpaper and shell UI arrive as desktop pixels; their original production costs are not separable from Display timestamps.

| Requested W×H | Client storage B | Row B |
|---|---:|---:|
|64×64|16,384|256|
|160×120|76,800|640|
|320×240|307,200|1,280|
|420×448 clock|752,640|1,680|
|420×450|756,000|1,680|
|640×360|921,600|2,560|
|800×600|1,920,000|3,200|
|1280×720|3,686,400|5,120|
|1920×1080|8,294,400|7,680|

1280×800 backing 4,096,000 B. Count SHM once, not per mapping. Preview ceiling 24,576 B/window. Logical content footprints = 4 × content_pixels, before corner rejection; partial transfer = 4 × transfer_pixels; zero field can mean full present or non-VirtIO. These are geometry, not memory-bus counters. No peak RSS, allocation high-water or host DMA measurement. The probe changes 0/4/1,024/16,384/75,600/378,000/756,000 B in the steady 420×450 cases. No decoder admission changes.

## Measurement design

Opt-in display-latency implies deadline-clock. Ordinary release built offline with native_document_viewer; trace adds display-latency. Kernel and app identities, QEMU arguments, firmware where explicit, clock receipts and health in the ledger. PC uses QEMU default BIOS. Build scripts and captured sources under the evidence root; pack via tools/time_hr06a/guest.py pack. Native Terminal launches from fresh FAT images. Probe derived from tools/time_hr06b with bounded atomic records. Display collects 2,048 request slots per close interval, kernel first 4,096 selected calls per boot (PID slots <1024), client first 2,048 per launch. Dump at matching close after reply, app exit and S5 respectively. No per-frame serial output. Close dumping can disrupt subsequent work or shutdown; teardown latency is not benchmarked. Capture runs separate. Host load uncontrolled. Diagnostics add timestamp syscalls, atomic stores, memory footprint and possible preemption. stamp_pair gives adjacent guest clock cost, not a correction. Qualified monotonic shadow ns on admitted TSC only; nominal resolution is not accuracy. No independent cross-core error bound. No subtraction of timestamps from host or other guests.

report.py joins in one boot by sender, label, queue generation, reply/ready containment and live window ID plus client interval. No new wire field. Only unambiguous ordered samples with Ready inside reply; missing direct paths, interleaved logs, truncation or inconsistent stamps are not imputed. Frames.jsonl (lowercase filename) retains generation and timestamps. DLS raw rows: PID,label,word0,receive,handler,pre/post reply,damage,compose,present,end,next receive opportunity,halo,chrome,plain/decorated content,content pixels,panel-end,partial pixels,reserved. DLK: PID,generation,label,depth including self,enqueue,pop,Ready. DLC: window,case,start,painted,callback,return with separate metadata control. Timestamp sums in slots with repeated redraws are unsuitable for absolute attribution. Handler labels and device returns do not establish optical output.

Ledger distributions: n/min/median/mean/nearest-rank P95/P99/max and strict >16/33 ms counts, ns. Queue includes all intervening work; prior_comp and prior_present intersect that queue with earlier service intervals. wake_during_comp intersects Ready→return with current composition. Stage times are wall time, including interruptions. No adding percentiles. No exact Display-ready→dispatch timestamp, independent transfer/flush split or direct first resumed instruction. One synchronous request outstanding per calling thread. Failures and safe fallback excluded, never pooled with successes.

## Results and attribution

Primary auto3: PC KVM2, VirtIO, one-shot, 1280×800, clock over Terminal. 230 matched steady 60 Hz commits from 231 frames. Milliseconds. The ledger contains the full distributions. Rows with the same interval are not independent contributions.

| Boundary | Median | Mean | P95 | P99 |
|---|---:|---:|---:|---:|
| Paint | .144 | .160 | .213 | .778 |
| Paint end → publication callback | .006 | .007 | .011 | .017 |
| Callback → queued | .007 | .009 | .012 | .095 |
| Queue → pop | .096 | 4.394 | 19.962 | 22.713 |
| Pop → Display user | .009 | .010 | .015 | .105 |
| Receive → handler | .015 | .020 | .030 | .106 |
| Handler → reply entry | .017 | .023 | .035 | .113 |
| Reply entry → Ready | .011 | .012 | .021 | .028 |
| Ready → observed return | 11.045 | 6.380 | 13.493 | 20.115 |
| **Callback → observed return** | **11.934** | **10.848** | **20.351** | **39.753** |
| Damage → composition | .007 | .008 | .015 | .016 |
| Scene | 11.564 | 13.553 | 19.553 | 22.675 |
| Final presentation call path | .233 | .251 | .400 | .466 |
| Paint start → present return | 12.230 | 18.471 | 39.439 | 44.363 |

**1. CPU-side scene work dominates service occupancy.** Halo section 5.930 ms and other chrome 4.045 ms median, plain content .899 and decorated content .641 ms, across all visible layers. The halo scans expanded rounded bounds even where computed alpha is zero. These are elapsed sections, not sampled CPU instructions. Text, rim and control costs are within chrome; alpha and coverage within content. Cursor, panel, notification and clear lack isolated totals. 1,727,440 nominal client pixels traversed versus 195,808 pixels sent in each matched partial transfer (783,232 logical bytes). This includes the underlying Terminal and shell. No material evidence for a device-limited median.

**2. The call is often waiting on CPU access after reply or service availability before it.** 115/230 resumed before composition ended. Mean Ready-to-return overlapped this frame's scene for 6.063 ms; mean queue interval overlapped prior composition for 4.119 ms. These are per-frame intersections, not independent costs to add to scene time. With prior composition overlap, median submit 18.495 ms; without, 11.852. Depth including caller 1/2/3 in 167/46/17 calls. Only 4/230 within 0.5 ms of 16.667, 12 near 20, none near 10 or 33.333. Not evidence of a display clock. CPU sharing is plausible; neither affinity nor a scheduler defect was established.

| Independent runs, 60 Hz | Matched n | Submit | Queue | Ready→return | Scene | Present | 30 Hz submit |
|---|---:|---:|---:|---:|---:|---:|---:|
| PC2 VirtIO auto3 |230|11.934|.096|11.045|11.564|.233|11.822|
| PC2 Limine limine2 |247|12.264|.071|12.079|11.967|.190|11.441|
| PC4 VirtIO pc4 |201|13.946|8.057|.134|15.622|.341|.496|
| Q35 OVMF2 VirtIO ovmf |239|.427|.138|.107|11.534|.220|.239|

These short sequential launches vary by scheduling and host conditions; do not rank boards or claim firmware causation. Limine2's median 11.663 ms Ready delay overlap with current composition and pc4's 7.426 ms median queue overlap with earlier composition illustrate two distinct routes to a long call. There is no unique decomposition of the historical 17.656 ms without contemporaneous markers. HR-06B 30/60 skipped 126/617; auto3 30/60 skipped 0/13 in roughly four seconds, overshoot medians .103/.108 ms and P95 .270/17.236. Durations, instrumentation and backend differ; not an improvement claim.

**3. Polling can encounter the same queue.** U:560,723 issues synchronous EVENT_POLL including resize generation. D:10244–10422 validates owner, may replace one surface before consuming input, otherwise routes pointer/focus, queued transitions, wheel, key and close plus optional keyboard bitmap. Up to eight 64-bit words, 64 bytes excluding envelope/caps; no variable per-snapshot pixel allocation. Empty input still returns pointer and flags; decoded local events can defer another poll. A poll plus commit can mean two blocking calls per turn. No short timeout tolerates losing a popped key.

auto3 legacy 60: 214 updates, 209 ticks, 209 views, 40 skipped, 116 polls, five dequeued events. Median poll service .009 ms but queue 12.682 ms (P95 24.429). Deadline 60: 233 turns, 230 callbacks, 3 snapshots, median queue .116 ms, handler .006 ms. Diagnostic REGISTER/WAIT (services/sunlight-display/src/deadline_clock.rs:25,39,63,70), READY relay (tools/time_hr06b/clock.rs:37) and sunlight-ui/deadline.rs use deferred reply then blocking call, rearmed by snapshot. Relay sample .203 ms and input .259 ms median, only three observations; not the entire waiting lifetime. No default migration. Static deadline 3 turns, 0 ticks, 3 polls versus ordinary 26 updates, 21 ticks, 26 polls, five events, both one initial view and no animation. Not all non-event calls are proven empty wire responses. Work counters, not process CPU percentages.

[MEDIA-04A](sunlight-media-04a.md) MAIN 120/120 in 5 s. [04B](sunlight-media-04b.md) serial soloA commit/snapshot P95 15.45/12.34 ms vs prepared soloE 14.21/14.87 and no-commit soloC snapshot .54 ms. WIDE2 stress spent 3.247 s committing and 2.526 s snapshotting vs .730 s decoding. Consistent with subsequent calls arriving during desktop work; no frame join for those earlier guests. HR-06B release04 peer burst n=4096 median .149, P95 .526 ms without graphical work on that endpoint. Different binaries and load; not a transport adjustment to subtract.

## Next steps

| Priority and evidence | Benefit, cost, ownership and regression requirements |
|---|---|
| 1. DISPLAY-LATENCY-02: bound repeated halo/chrome work | Largest measured sections. First test pixel-identical skipping of provably zero-alpha interior or a bounded mask cache in Display. One byte per cached coverage pixel plus keys, capped, fallback on allocation failure. Invalidate on size, focus, scale, style and close. No IPC change. Moderate complexity. Golden pixels for corners, clipping, overlapping shadows, restore, hover, mode changes; paired CPU, queue and return distributions. |
| 2. Preserve damage through software drawing | Repeated 1.7M-pixel traversal despite smaller transfer. Clip bottom-to-top reconstruction including underlying alpha, panel, cursor and effect bounds. Small fixed rectangle list, full fallback on overflow, exposure or cancellation. Medium-high complexity. Verify transparency, covered and minimized windows, multi-rect chains and moves. Then consider static shell layers (~4.096 MB per desktop), explicit invalidation on shell death or theme changes. |
| 3. Readiness and fewer redundant calls | Idle and animation poll counts. Bounded per-owner state and relay stack or native waitable signal. Maintain old snapshots, coalesce readiness only; rearm atomically, cancel on endpoint loss, never drop key edges. Moderate complexity; race, focus, resize, close and idle CPU tests. |
| 4. Separate acceptance from composition | Expensive previous work blocks FIFO. A bounded mailbox per window can coalesce superseded damage, but requires lifetime protection before asynchronous reads. High complexity. Keep legacy path; explicit generation, acquired slot, release and superseded/error notifications, cancellation on resize/death with retirement after last reader. Double/triple adds 752,640/1,505,280 B per clock, 8.29/16.59 MB per 1080p client. Exercise saturation, fairness, stale generation, teardown and memory admission. |
| 5. Feedback and GPU alternatives | Distinguish accepted, consumed, command-complete, dropped and actually presented. Optional bounded receipts, lose/cancel on resource loss, require device support for vblank claims. High complexity. Evaluate GPU rendering only after existing 05-series gates, bounded resources and reset/rollback tests. Device flush alone is not the leading target. |

## Controlled comparisons and qualification

scale3, PC KVM2 VirtIO, synthetic SHM. An unpresented control keeps the process alive across surface changes. First of each 26 excluded, then 25 consecutive ordinary synchronous commits with no pacing. Kind 2 reuses prepainted pixels. The first frame per kind initializes the whole surface. Sequential runs, not randomized.

| Requested | Submit median ms | Queue ms | Scene ms | Final ms | Transferred pixels |
|---|---:|---:|---:|---:|---:|
|64×64|11.125|11.025|10.831|.112|6,402|
|160×120|24.745|22.796|21.769|.253|24,786|
|320×240|30.034|29.237|28.886|.370|87,906|
|420×450|18.868|18.468|17.759|.331|203,826|
|640×360|13.752|13.535|13.257|.236|252,306|
|800×600|17.466|17.184|16.745|.381|507,666|
|1280×720|20.752|20.506|20.059|.513|960,000|
|1920×1080|20.027|19.889|19.384|.467|960,000|

Both largest requests were clipped to the same transfer footprint. No 1080p desktop claim. Even 64×64 costs 11 ms; submission tracks previous scene occupancy far better than requested pixel count. The 160 and 320 rows have unusually expensive decoration sections too. No inference of a bandwidth constant. At 420×450, changing 1 pixel, 16², 64², 10%, 50%, 100% (kinds 3–8) gave 14.896, 13.766, 14.248, 14.336, 14.309, 14.017 ms. **All 150** report 1,735,000 nominal layer pixels and 203,826 transfer pixels. Adjacent timestamps median 6.643 µs, P95 10.828 µs; GET_SCREEN_INFO n=80 median .226 ms, P95 .482. Small measured stages near probe cost should not be finely ranked.

clients, PC2, unpaced moving 16×16 stamps, three-second phases. Separate native thread IDs owning separate windows in one process, not independent process isolation. Main alone 197 joined commits at 14.232 ms median. Concurrent main/peer 64/73 at 42.117/35.055 ms, respective queue medians 32.557/32.985 ms. Both progressed; no starvation guarantee. With a static polling peer main completed 184 at 15.504 ms. Peer 165 timeout-zero polls, 162 Tick returns, median 15.510 ms including UI logic. Peer initialization separate. One moving plus static windows (2/4/8 test windows, plus underlying Terminal and shell), 20 commits each: scene medians 11.878/14.155/18.607 ms. These are stacked surfaces, not certified unobstructed areas. clients4 separate in ledger. Clock plus Terminal was the normal timing configuration; no independent Tasks Monitor or simultaneous AVI mix. No input-latency bound.

periodic3 same release kernel and VirtIO geometry, application build bin3 vs auto3 bin2 (additional dormant loadtest). TSC selected. 60/30 median submission 13.805/.759 ms, scene 14.606/12.048, median callback overshoot 7.762/5.568 ms, 43/0 skipped. At 30 Hz periodic has worse overshoot yet faster return than one-shot. This is not a controlled causal estimate of policy impact. Neither forced TSC nor changed event policy.

On auto3 the narrower HR-06B drawing timer starts after civil sampling/layout (clock.rs:122) and reports .090 ms median over all 231 frames; the joined .144 ms includes setup. Zero skipped intervals is not evidence of optically distinct frames. Current visual2 Limine guest has separate clock/second/static and 24 motion PPMs. visual-reference/ copies original healthy HR-06B visual01 and actions03 PNGs; resize and restore show complete dial over Terminal with exposed background, no obvious stale rect in those samples. Historical minimize, drag and close evidence is separate from this release's ordinary Q exits, SHM and process reap. No continuous artifact or physical display certification.

948 host passes including UI 292, Display 115, kernel 255, IPC 194, media 38, VirtIO 36, GPU-comp 14, cadence 1, health 3. See tests.sh and test-*.log. Kernel tests include IPC/SHM and timing logic, Display covers lifecycle and clipping. Ordinary and opt-in release builds succeeded. See replay.md. Per-attempt health.json from tools/time_hr06a/health.py matches KBUILD to the retained ELF, screens faults and checks shutdown observations for every CPU. PASS also requires expected clock, foreground reap and S5. No evidence here changes [Stability-03](sunlight-kernel-stability-03.md): seventeen historic and two later #13 incidents, queue panic, STOP timeout and demotion remain separate.

Failures retained: pc2 lost sweep owner at last-window close (143), periodic2 joined=false exit 1; actions cursor locator, peer missing pointer in bench harness, scale2 shutdown timeout after sweep. Later sweep keeps the control until end and waits for its final trace before shutdown input. limine, periodic, auto2, visual and periodic4 selected ticks; expected-clock gate stopped those runs. No fallback timing pooled. The ledger retains raw driver status separately from qualification.

Open: no per-process CPU or reliable idle-only redraw/command rate, no settled empty-desktop baseline, no isolated fully-covered/minimized, cursor, drag or resize cost series, no isolated wallpaper/dock/text/alpha timing or complete VFS/Wise Owl accounting. No fresh AVI run, TCG, VMware or physical capture. Prior multimedia and visual receipts remain historical. Neither startup nor serial export should be interpreted as sustained idle. More coverage is needed before production decisions.

Final reconciliation: 21 attempts, 11 passed guest gates (including visual-only), 5 safe fallbacks, 2 application failures, 3 harness failures. 4,104 joined records across passing guests, including control and capture runs, not a pooled timing population. peer2 PC2 VirtIO: HR-06B burst call with no graphics on the peer endpoint, 4,096 sampled round trips median .098 ms, P95 .219, P99 .635. Same guest 210 joined 30 Hz clock submissions median 11.772 ms. This separates ordinary peer traffic from the graphical service without treating peer and Display scheduling as identical.
