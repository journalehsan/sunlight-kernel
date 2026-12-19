# SUNLIGHT-DISPLAY-LATENCY-04A — Adaptive software occlusion

December 19, 2026. The [results ledger](sunlight-display-latency-04a-results.json) links the raw runs under `target/display-latency-04a/`. The [03 design](sunlight-display-latency-03.md), [03 ledger](sunlight-display-latency-03-results.json), [04 design](sunlight-display-latency-04.md) and [04 ledger](sunlight-display-latency-04-results.json) remain intact.

**Production remains on DISPLAY-LATENCY-03.** Adaptive occlusion is an opt-in candidate. The hosted correctness and overlap results meet their scoped gates. Matching native tails, simultaneous application lifecycle, and multimedia settlement are separate gates. DISPLAY-LATENCY-04A and overall 04 remain partially qualified; DISPLAY-LATENCY-05 is on hold.

## Evidence carried forward

04 established 3,591 byte-identical whole-desktop comparisons, 1,011 distinct passing regression checks, bounded region storage with no recurring per-frame allocation, elimination of all 76,800 covered lower client pixel visits in hosted F, 54.3% lower native median composition time in F, and successful sustained covered submissions for both media formats. Historical counts are separate from this run.

| Prior attempt | Classification |
|---|---|
| `m03b` / `m04b`, early recordings, states and early app suites | Coarse clock admission excluded the primary timing claims. This is separate from software rendering compatibility. |
| `matrix03/04`, `m03c/04c`, `m03d/04d`, `m03e/04e` | Partial staging, missing probe receipt or pointer automation failure. No complete comparison credited. |
| `m03f` / `m04f` | Coarse attempt reached case receipts, with retained fixture windows and incomplete shutdown. The O interval was contaminated. |
| `m03g` / `m04g` | Qualified timing and fixture retirement. D and E missed requested geometry; K and L lack motion phase matching. Shutdown command delivery was not established; no healthy S5. |
| `suite3` / `suite4` | Launcher/receipt and timeout boundaries. Calculator, System Preferences and Tasks Monitor presented in suite4; Edit was closed earlier. No eight-way concurrency or capacity rejection established. |
| `wide-visible1` | Healthy guest S5 with a wrapper key error; retain both facts. `wide-visible2/3` failed focus or shutdown automation. |
| `long-covered3` / `wide-covered3` | Complete ordered playback, three free leases, exit and reap. Crops were covered through EOF; uncover showed newer pixels. Shutdown automation failed. |
| `*-coverage2/3`, `wide-tasks*` | Preserve partial cover/uncover, Tasks Monitor overlap and playback progress independently from incomplete post-playback settlement. Missing markers and pointer/key errors are not decoder failures. |

## Translucent attribution

The original M had disjoint client rectangles: 320×240 at (811,565) and 320×240 at (481,112). The second client used the straight-alpha path, but the probe's pixel high byte was 255 during timed updates. M mixed 24 lower opaque commits and 24 upper alpha-path commits; it was not a continuous, partially transparent overlap. The aggregate historical composition median was 285.4 µs damage-only and 345.8 µs forced (+21.2%). The joined rows show distinct work:

| Historical M, 24 commits per arm per client | Damage median | Forced median | Forced preparation | Proven opaque damage |
|---|---:|---:|---:|---:|
| Opaque client | 313.7 µs | 345.8 µs | 18.8 µs | 73,920 px |
| Alpha-path client | 227.4 µs | 344.0 µs | 19.6 µs | 0 px |

The alpha-path clips paid for a front-to-back visibility walk without finding any overwrite. The opaque commits mainly traded a wallpaper copy for additional planning and divided wallpaper draws. Preparation is a real cost, but its median does not explain the full regression. The alpha-path client's measured client loop itself rose from 168.7 to 216.7 µs, and both shadow and decoration intervals rose. No added opacity, blending pass or fragment-cap fallback explains those increases. The original timing interval includes interruptions, and differences between medians do not add. This evidence supports removing ineffectual planning, without attributing the whole 21.2% to one operation.

Three fresh damage/forced guest pairs repeated the historical probe material and update pattern, each with three 48-commit intervals. Corresponding fixture positions within each pair match; placement and other lower layers differ from the historical M. All six admitted TSC and LAPIC one-shot. Forced median improved in eight of nine paired intervals; the other rose 2.6%. These are independent repetitions of the workload shape, not exact reproductions of the historical scene. The ledger separates each interval and each client. These attempts reached fixture retirement and reap, then failed terminal refocus for shutdown.

The expanded diagnostic splits damage preparation, window metadata/footprint traversal, opacity proof, coverage construction, coverage intersections, rectangle partition, fragment insertion, and straight-alpha client copying. The existing shadow, decoration, client-copy, presentation-operation and total composition boundaries are retained. Coverage construction includes its nested partition operations; the alpha interval includes loop and source/destination access. The traversal field is the measured footprint/eligibility portion, rather than every instruction in the loop. These intervals are not mutually exclusive CPU accounting. Timing instrumentation is opt-in and exported with the bounded message trace, never logged during each timed renderer operation.

## Adaptive selection

| Build setting | Software composition |
|---|---|
| Unset, `0`, or `damage` | Qualified 03 damage-aware path, with its original full replay and presentation recovery. |
| `SUNLIGHT_DISPLAY_OCCLUSION=1` or `forced` | 04 conservative planner. Its correctness checks and fallback limits still apply. |
| `SUNLIGHT_DISPLAY_OCCLUSION=adaptive` | 03 plus an early selection inside the visibility iterator. |

The adaptive iterator reads the first intersecting records in front-to-back order. A validated fullscreen backdrop is not a sufficient second layer to motivate optimization. For exactly two relevant non-backdrop layers, planning requires the upper layer's proven opaque rectangle to intersect the lower footprint within damage. Empty intersections and unproven upper opacity use the damage painter. If there is another relevant layer, reuse the existing bounded planner; a lower opaque pair may still benefit. The inspected records and first opacity proof are reused on the same iterator. A damage-only outcome can still require scanning the metadata to establish that a second relevant layer is absent, followed by the original damage paint. This deliberately gives up some wallpaper-only savings. Short-circuit decisions are allowed to miss opportunities; the original planner still proves every omitted write.

The software planner retains the 32-record, 16-region and 96-draw hard limits. Unsupported global state or geometry exits before applying a plan. Clock admission never affects pixel-path selection. No pixel-count or pre-cap fragmentation threshold was selected: the evidence does not justify a stable crossover. A single intersecting proven pixel can activate planning. On exhaustion the original 03 damage clip is replayed; where 03 selected full damage, that fallback covers the full desktop. No damage, late-overlay, cursor, transfer or scheduling policy changed.

The plan and two region lists retain 2,848 bytes of bounded array/control storage on x86_64 before compiler temporaries. Adaptive adds a three-record prefix with cached bounds and optional proof; it does not add per-window or per-screen persistent storage. Planning remains bounded by O(L × R) rectangle work per clip, with replay capped independently and at most 16 damage clips. There is no heap operation on this selection path. The diagnostics retain 2,048 message rows: the 24-column DLO array is 393,216 bytes (114,688 bytes above 04); the optional eight-column stage array adds 131,072 bytes when compiled in. These source-level storage bounds are separate from unmeasured native Display RSS high-water.

Counters distinguish adaptive decisions, attempted plans, applied plans, empty proven cover, fully skipped and partly clipped footprints, avoided footprint area, damage-only exit reasons, and fallback masks for invalid/unsupported state, layer/draw capacity and region fragmentation. Avoided footprint area is not a count of distinct or measured client pixels; matched arms also report measured application pixel visits. Blank or zero counters for a fallback do not imply absence of work before it abandoned the plan.

## Qualification and remaining gates

The four-way hosted oracle compares full reference, 03, forced, and adaptive destinations with independent backing and saved cursor. It repeats the 3,591 scene operations with opacity changes and checks identical presentation batches and complete padded desktops. Targeted cases exercise minimal overlap, opacity changes, hidden updates and exposure, unsupported state and storage limits. An early test miscomputed the one-pixel clip from the outer origin; using the actual content origin fixed the fixture assertion. The mixed oracle did not produce a rendering mismatch.

The hosted 1280×800 A–N benchmark rotates the order of the three arms, keeps independent backing and identical damage, and checks each whole desktop after the sample. The ledger keeps trace-off, trace-on and stage-instrumented runs separate. Trace-off adaptive composition medians saved 56% in fully covered F and roughly 52–76% in G–I. A/B rose about 3.4%/3.3% and overlapping translucent M fell 0.7% in this host run. Tail results and instrumentation cost are listed per case. This establishes a composition CPU result for the fixture, not a native timing or presentation pass.

The M adaptive median was 470 µs in the regular counted trace run and 946 µs with the extra stage timers; the damage arm also rose from 464 to 960 µs between those sessions. The observer sessions include possible host load differences, so this is a warning about the diagnostic interval and not an exact timer tax. Each arm of the native stage matrix used the same extra observer. It did not establish a native trace-off crossover.

All three stage-instrumented PC BIOS KVM2 runs admitted qualified TSC and LAPIC one-shot at 1280×800 on VirtIO 2D. All reached A–O, retired the case windows, and reaped the probe. They did not establish healthy S5: adaptive failed pointer placement, and damage/forced did not deliver the final shutdown action. Geometry reported by the application differed across the three runs in most cases. Treat the following medians as observations; comparisons that require identical geometry and motion are still open. Each A–N cell has 48 commit samples. Median/P95/P99/max for each metric and scene are in the ledger.

| Native case | Damage / forced / adaptive median (µs) | Geometry or interpretation |
|---|---:|---|
| A Single | 967 / 505 / 599 | One probe client, differing location. |
| B Separated | 945 / 510 / 541 | 0% client overlap in all arms. |
| C 25% | 1,199 / 1,014 / 887 | 26.8–26.9%. |
| D 50% | 594 / 1,066 / 1,027 | 48.5–48.8%; corrected the old snap to full. |
| E 75% | 1,209 / 1,026 / 835 | 76.2–76.6%; corrected the old 94.6% case. |
| F Fully covered | 999 / 488 / 600 | 100% client overlap. |
| G Three | 1,186 / 794 / 755 | Three probe clients. |
| H Five | 2,343 / 1,482 / 1,248 | Five probe clients. |
| I Ten | 2,796 / 4,355 / 2,490 | Ten admitted; forced regressed in this run. |
| J Maximized | 875 / 785 / 486 | Maximized fixture above other commits. |
| K Drag | 891 / 950 / 821 | Input dispatched; motion phase not matched. |
| L Resize | 1,165 / 1,028 / 948 | Input dispatched; motion phase not matched. |
| M Alpha-path client | 696 / 601 / 562 | 0% client overlap; see material and geometry limits above. |
| N Fragmented | 1,069 / 849 / 1,581 | Same fixture geometry; adaptive regressed in this run. |
| O Static | No probe commits | 3 / 4 / 4 scene compositions, including shell activity; separate from a clean redraw-rate comparison. |

The native ledger retains effective damage, foreground and scene distributions, transfer-operation times, submitted client work, phase timings, decision counters, and actual coverage where recorded. QMP input acceptance alone does not establish app receipt or an input-to-presentation bound.

The native launcher probe reached two, four, six and eight registered visible applications on adaptive, including the existing Terminal. It used the ordinary process launch, Display activation and title-bar close paths. `apps-eight-exec4` shows focus activation, detach and reap for all eight, followed by a responsive desktop and healthy ACPI S5. Melody Mina exited 0; for six apps, the ordinary close path requested SIGTERM and produced exit status 143. The earlier `exec3` run closed seven and missed the shutdown gesture with Terminal still open. No application admission rejection was observed. Live move/resize, minimize/restore, overlap/uncover and responsive input across the eight-app stack remain incomplete; close and reap do not establish per-window Display SHM accounting.

The media ledger keeps frame submissions, measured compositor prefix, decode/playback accounting, frame leases, window destruction, process exit/reap, guest S5 and visual coverage witnesses separate. Both chained runs used the unmodified player and existing S5 fixture; the helper waited for the player's exit before starting shutdown, independent of terminal refocus.

| Clip | Ordered submissions / playback schedule | Crop through EOF and after uncover | Settlement |
|---|---|---|---|
| 320×240, 24 FPS | 1,440 / 60 s of player schedule, 74.8 s host to EOF | 0 then 66,000 of 66,000 interior pixels changed | Three free leases, balanced allocations/frees, detach, exit 0, reap, healthy S5. Clock admitted ticks; functional only. |
| 640×360, 30 FPS | 1,800 / 60 s of player schedule, 77.3 s host to EOF | 0 then 210,800 of 210,800 interior pixels changed | Three free leases, balanced allocations/frees, detach, exit 0, reap and S5. No CPU shutdown health rows; artifact matched and no fault was logged. |

The wide chain contains 183 sampled commits with proven skipped footprints; the small chain's bounded trace prefix has no joined video composition samples. The 2,048-message prefix cannot be extrapolated to a full playback count. The crops establish visible playback content after uncover, with no byte-for-byte comparison to the last decoded frame. Earlier pointer-driven attempts reached EOF and reaped but did not deliver shutdown. The early-close attempt did not establish a normal close while playback was still active and covered. Relaunch after covered closure and independent SHM accounting remain open. The original sustained and moving-playback results stand for their own configurations. Multimedia code and timing were left unchanged.

The ordinary release built, booted, exercised Clock close/relaunch, and reached healthy S5. Adaptive diagnostic desktop smokes reached healthy S5 on PC BIOS KVM4, Q35 OVMF KVM2, Limine framebuffer, the explicit periodic override, and the coarse clock fallback. These are release compatibility smokes. The periodic override admitted ticks with periodic LAPIC in this run. There were 757 newly passing distinct hosted checks: Display (125), Native UI including app support (297), IPC (203), graphics compositor library (14), VirtIO (36), media including VideoClock (64), font (15), and health parser (3). Trace repetitions and paired benchmarks are separate.

The current primary performance and lifecycle residuals are reported per attempt in the ledger. Production activation requires matched common-workload tails, exact overlap points and phase-matched drag/resize; complete simultaneous app operations through Display resource settlement; and covered closure, uncover of the latest content and relaunch through healthy S5 for both media formats. Physical presentation and untested optional platforms are outside this software qualification. No kernel, scheduler, timer, VFS, IPC, SHM, media, application policy or visual style change was made by 04A. No commit or push.
