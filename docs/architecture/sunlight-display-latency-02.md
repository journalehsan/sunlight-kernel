# SUNLIGHT-DISPLAY-LATENCY-02 — software window chrome

**PARTIAL, December 19, 2026.** [Measurement ledger](sunlight-display-latency-02-results.json). Evidence paths below are relative to target/display-latency-02/. The [01 audit](sunlight-display-latency-01.md) and its working-tree probes are retained. Historical PC KVM2 medians in ms: paint .144, publication .006, enqueue .007, handler .017, submission 11.934, scene 11.564, presentation .233, halo 5.930, other chrome 4.045, decorated content .641. These are separate distributions.

## Source audit and decision

In services/sunlight-display/src/main.rs the synchronous COMMIT_FRAME reply still precedes damage and redraw. composite_window visits visible windows in stack order. Only floating, full-border normal application windows get the Solar effects. Fullscreen/borderless skips chrome; maximized squares corners. No change to surface reads, preview, AA client mask, cursor, overlays, GPU composition, presentation, kernel, scheduling or toolkit. The CPU renderer still rebuilds the scene.

* SolarDecorationTheme, solar_decoration_metrics and sunlight-ui/material.rs: fixed black ambient peak 38, radius 28, y offset +6; eligible focused windows then get accent peak 40 radius 10 with no offset. Positive DIP values round up; current scale 1. clipped_effect_bounds uses signed widened coordinates and screen intersection. The original reference_halo scans even the interior of each expanded box. distance_outside_rounded_rect clamps to centers inset by r=10, using inclusive right/bottom minus one. A loop increments the integer root until the next square exceeds dx²+dy². d=max(floor(sqrt)-r,0). For 1≤d≤R and t=R+1-d, coverage is floor(peak × (2t²+tR)/(3R²)); otherwise zero. No floating point, blur buffer or halo allocation.
* decoration.rs uses two compile-time byte tables indexed by absolute clamp distances. Each axis ranges from zero (straight span) through r+R. Reflection follows the original inclusive centers, without interpolation. For dy≤r, the interval between horizontal centers has d=0 and is skipped. Clipped sides stay disjoint. At zero alpha skip the write including the high byte. Other pixels still premultiply with rounded division by 255 and use blend.rs against the current destination, ambient before glow. Smaller radii or unmatched scale/peak take the scalar perimeter. For an even dimension ≤2r the old inverted clamp could panic: use the largest valid center inset; no equivalence claim for formerly panicking inputs. Normal minimum is 200×100.
* The old chrome block ran three area fills plus an area stroke (sunlight-ui/draw/rounded.rs). The top-rounded title fill actually covers **all** inner rows, even behind translucent clients. Its mask contains the body mask, so visible titles replace the body pass. Preserve square lower title corners and the separate outer stroke. TRIM uses the original strict dx²+dy² < r² with center r−1, distinct from both the halo and mask.rs AA. Each clipped row paints the outer span, inner span, then the outer minus inset-one spans and top highlight. Raw u32 stores retain even zero high bytes.
* Divider, hit_test_window, control_strip_left, control_rect_for_kind, Horizon layout/palette, normal pin/minimize/maximize-or-restore/close strip and compact controls remain live. Focus, pin, hover and left-down determine palette/glyph states. draw_title scans 64 bytes, validates UTF-8 and invokes UiMedium draw_text_vcenter; no separate title icon, gradient bitmap or explicit title measurement here. Text layout and drawing still run; this does not imply a glyph raster miss. No changes to the existing font caches.

## Ownership and invalidation

Read-only AMBIENT 39², FOCUS 21² and TRIM 11² = **2,083 bytes** logical payload, live and maximum excluding image padding. No lazy construction, heap backing, allocations, evictions, invalidations or per-window bytes. One, four, eight and sixteen windows or repeated mixed resizes have the same payload. No allocation failure path. Radius/peak select the alpha table; RGB, offset, focus, scale, dimensions and clipping are resolved at draw time. Compile-time geometry/theme changes regenerate the tables. No blended pixels, ID, location, text or icon survives a draw. Creation, close, reuse, move, resize, maximize, snap, restore, minimize, shade, fullscreen, overlay reveal/hide, font/accent and control changes require no retirement. Every standard eligible effect reuses one table; the draw count is not the number of pixels looked up.

This combines A/B/D/H and exact zero rejection (I). C is implicit in the axis clamp; no separate slice assets or overlapping stretched edges. E would carry at least 420×32×4 = 53,760 bytes per title strip plus clipping and state management; F/G would add palette, title, scale, font and interaction keys for small measured work. No full-window raster or SHM copy.

## Differential and regression evidence

services/sunlight-display/src/tests/decoration_tests.rs selects the old area renderer per test thread. Every pair starts from identical packed words and compares the entire slice including row padding. 100 recreated window pairs, nine scenes each, same IDs, moving overlap, changed source, titles, focus, pin, mouse/button inputs, resize, minimize, maximize, fullscreen, overlay and shade; 513×369 and 1280×800. Extra signed geometry cases cover 1–61, multiple radii and clipped edges. Dark, light, ramp, checker and deterministic high-byte noise. Zero differing words. These are renderer state transitions, not 100 IPC sessions or proof of scanout. See diff2.log and tests.log. The release host benchmark is opt-in via measure_decoration_stages --ignored --nocapture; bench.log keeps the first and 100 warm observations separately, alternating old/new order. Cold means first invocation within that series, not flushed CPU caches.

The optional photographic_overlap test passed on docs/images/LAPTOP-THINKPAD-Clipboard.jpg decoded to 320×240 BGRA8 (photo.bgra, photo.log, DISPLAY_TEST_PHOTO). Host totals: 950 suite passes including the two new automatic comparisons, plus the photo check and one profiling invocation. UI 292, Display 117, kernel 255, IPC 194, media 38, VirtIO 36, GPU compositor 14, cadence 1, health 3. Both offline locked release builds succeeded (build.sh, build.log); ordinarydesk booted the ordinary desktop, launched Terminal and shut down via S5.

## Matched performance

PC KVM2 BIOS, 2 GiB, TSC and LAPIC one-shot, VirtIO GPU 2D 1280×800, default wallpaper, Terminal behind 420×448 HR06B. Same release diagnostic bin3, same four-second cases, first passing pair base → optpair2. These are all correlated samples, not sums. In ms:

| Hz | joined per build | halo | other chrome | composition | submit | queue | device |
|---|---:|---:|---:|---:|---:|---:|---:|
|60|247|5.271 → 1.850|3.595 → .553|10.354 → 4.696|9.152 → 4.404|.062 → .101|.189 → .238|
|30|123|5.951 → 1.522|4.125 → .462|11.465 → 3.959|10.750 → 4.531|.068 → .076|.228 → .225|

60/30 Hz callback counts 247/123 on both, zero skipped; overshoot medians .088/.098 → .140/.111. Halo including blending fell 64.9%/74.4%, missing 70% at 60. Other chrome fell 84.6%/88.8%. Scene fell 54.6%/65.5%; submit fell 51.9%/57.9%. Queue and presentation did not uniformly improve. Three input records per case cannot bound responsiveness. The client can run before composition completes. No optical frame-rate inference.

Host release stable ambient-only draw 8.377 → 1.005 ms, static geometry 2.828 → .093 (96.7% reduction); control strip 2.43 → 1.38 µs, title 17.17 → 16.08 µs. Controls and title are unchanged. All 303 optimized host ambient calls match the immutable mask, zero fallbacks. No native hit counter. Lookup and destination blending remain inside halo measurements; no isolated cost for either. Construction occurs at compile time. The ledger includes first, warm, changing widths and alternating focus/hover distributions. Host times are not guest stages.

## Multiple clients and playback

01 loadtest basemulti → optload2: Terminal and shell underneath, two independently owned native threads in one address space, unpaced stamp updates. Concurrent main and peer joined 69/67 → 202/209; submit medians 34.538/38.669 → 12.885/13.009 ms, queues 34.158/34.576 → 12.545/12.712. Main alone 13.285 → 4.212 ms. Polling peer phase main 17.001 → 5.434. The faster run exceeded 2,048 Display rows (2,516 requested); these are prefix joins, not throughput counts. optload timed out expecting a truncated close record. load.py accepts saturated export after actual process exit and reap; S5 and health still required. Baseline 2/4/8 static-stack phase scenes 13.447/15.510/20.044 ms. Static geometry reuses tables but every visible layer still draws. No clean joined optimized tail, Tasks Monitor, isolated minimized or 16-window timing. No deadline skips defined for unpaced clients.

Unchanged MEDIA-04A native_timed and fixtures; media.py adds VirtIO and normal shutdown. TSC per-guest calibration, frame fields 11→13 and anchor→EOF. MAIN 320×240/24: 120 ordered, median submit 14.950 → .672 ms, elapsed 5.179 → 4.997 s. WIDE 640×360/30: 150 ordered, 12.020 → 4.169 ms, 6.168 → 5.207 s; optimized maximum 100.435 ms. Cleanup receipts and S5 retained. No Display stage dump on VIDEO close; no media-specific scene attribution. Host jobs and some guests overlapped during this matrix, including playback; treat magnitudes as observations, not isolated causal estimates or a MEDIA-04B pacing fix.

## Sustained clock and limits

base30s → opt30s, 30 seconds per mode. Both use the 01 diagnostic with only the post-close worker settlement observation extended from 2 to 20 seconds in target/display-latency-02/app/clock.rs (settle.sh, long.sh). No timed loop or production change. Several original probes on both builds returned joined=false; these stay failed. Longer observation does not qualify the original teardown deadline.

| Requested period | callbacks | skipped | loops | median clock draw ms | median overshoot ms | median submit ms |
|---|---|---|---|---|---|---|
|16.667 ms|1755 → 1807|51 → 0|1758 → 1810|.096 → .106|.107 → .122|11.634 → 4.365|
|33.333 ms|902 → 904|1 → 0|905 → 907|.104 → .120|.112 → .126|13.622 → 4.390|
|1 s|30 → 30|0 → 0|33 → 33|see ledger|see ledger|.567 → 4.698|
|static|0 → 0|0 → 0|3 → 3|one draw|none|13.879 → .390|

Zero idle Tick returns. The one-second submission regression is real in these samples; no attribution to a scheduler change. Trace capacity limits 60 Hz prefix joins to 725 → 724 (scene 10.853 → 3.959, halo 5.575 → 1.495, chrome 3.777 → .446 ms). Later modes have application summaries only. Ledger requests count recorded IPC operations, not all operations beyond saturation. DLS count is attempted rows. No reconstruction of missing tails. Use report.py and combine.py in the evidence directory for the joins, raw HR06B statistics, nearest-rank tails and guest health.

Limine only: basevisual and optvisual passed; see optvisual/clock.ppm and motion-000.ppm. VirtIO QMP default captures show the VGA console and are not visual evidence. optinteract passed native drag, five resize events through 499×448, minimize/restore visibility and close/relaunch. See optinteract/drag.ppm, resize.ppm, minimized.ppm and restored.ppm. First phase 154 pointer events; 60 load phase 56, 178 callbacks and 155 skips. No matched continuous-input non-regression claim.

**34 attempts: 17 PASS, 8 FAIL, 9 BLOCKED.** Use gate alongside raw status. tools/time_hr06a/health.py checks build, faults and per-CPU shutdown; only healthy S5 runs with expected timers enter comparisons. Retain Stability-03 classifications independently. Clock selection fallbacks, disabled diagnostic registration on ordinary builds, join failures and truncated exports remain in the ledger. KVM4 and periodic did not yield matched clean comparisons; Q35 and forced coarse NOT_RUN. No physical qualification.

**DISPLAY-LATENCY-03: HOLD for qualification.** Full-scene client reads, background blending, repeated text/control work and synchronous service availability remain. Damage preservation needs independent exposure, overlapping halo, live SHM and input validation. No damage redesign or protocol change here.
