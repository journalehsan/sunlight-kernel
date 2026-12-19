# SUNLIGHT-DISPLAY-LATENCY-02A · qualification review

**PARTIAL · 19 December 2026 · DISPLAY-LATENCY-03 HOLD.** [Machine ledger](sunlight-display-latency-02a-results.json). Raw evidence: target/display-latency-02a/ (named directories, serial.log, results.json, health.json, frames.jsonl, build.sh, tests.sh, series.sh, control.sh, guest.py, video.sh, report.py, identity.py and publish.py). Retained [01](sunlight-display-latency-01.md), [02](sunlight-display-latency-02.md) and [HR06B](sunlight-time-hr-06b.md) evidence stays separate. No production correction or new damage algorithm.

## Reconciliation

The original 17 PASS, 8 FAIL and 9 BLOCKED gates are unchanged. Here the primary assessment prioritizes failed teardown over simultaneous overflow. Capacity labels qualify measurement completeness independently of successful shutdown. No blanket reinterpretation of old timings. Each ledger entry includes the old status, gate, classification and error, serial SHA-256, receipts and counts.

| Attempt | Old gate | Assessment | Basis |
|---|---|---|---|
|base|PASS|Successful qualification|Passed requested guest gate and S5: ['60', '30']|
|base30s|PASS|Trace capacity exhaustion|Display prefix only. Guest completed with S5. Retain app totals independently.|
|baseMAIN|PASS|Successful qualification|Passed requested guest gate and S5: MAIN.AVI|
|baseWIDE|PASS|Successful qualification|Passed requested guest gate and S5: WIDE.AVI|
|baseclock|FAIL|Application teardown failure|Workload closed; worker settlement false and exit 1. No successful S5 gate.|
|basefour|FAIL|Application teardown failure|Workload closed; worker settlement false and exit 1. No successful S5 gate.|
|baselong|FAIL|Application teardown failure|Workload closed; worker settlement false and exit 1. No successful S5 gate.|
|basemulti|PASS|Successful qualification|Passed requested guest gate and S5: ['loadtest']|
|basepair|FAIL|Application teardown failure|Workload closed; worker settlement false and exit 1. No successful S5 gate.|
|baseperiod|BLOCKED|Clock-source admission rejection|ticks / periodic; compatibility-override|
|basescale|PASS|Successful qualification|Passed requested guest gate and S5: ['sweep']|
|basesettle|PASS|Successful qualification|Passed requested guest gate and S5: ['60', '30']|
|basevisual|PASS|Successful qualification|Passed requested guest gate and S5: ['30']|
|oldclock|BLOCKED|Harness failure|Ordinary image lacks diagnostic REGISTER. Process launched, enrollment rejected, exited 1.|
|opt|FAIL|Application teardown failure|Workload closed; worker settlement false and exit 1. No successful S5 gate.|
|opt30s|PASS|Trace capacity exhaustion|Display prefix only. Guest completed with S5. Retain app totals independently.|
|optMAIN|PASS|Successful qualification|Passed requested guest gate and S5: MAIN.AVI|
|optWIDE|PASS|Successful qualification|Passed requested guest gate and S5: WIDE.AVI|
|optactions|BLOCKED|Clock-source admission rejection|ticks / periodic; monotonic-source-not-qualified|
|optclock|BLOCKED|Clock-source admission rejection|ticks / periodic; monotonic-source-not-qualified|
|optfour|FAIL|Application teardown failure|Workload closed; worker settlement false and exit 1. No successful S5 gate.|
|optinteract|PASS|Trace capacity exhaustion|Display prefix only. Guest completed with S5. Retain app totals independently.|
|optload|FAIL|Trace capacity exhaustion|Display prefix only. Exit 0 and reap; harness awaited missing close row; no S5.|
|optload2|PASS|Trace capacity exhaustion|Display prefix only. Guest completed with S5. Retain app totals independently.|
|optmulti|BLOCKED|Clock-source admission rejection|ticks / periodic; monotonic-source-not-qualified|
|optpair|FAIL|Application teardown failure|Workload closed; worker settlement false and exit 1. No successful S5 gate.|
|optpair2|PASS|Successful qualification|Passed requested guest gate and S5: ['60', '30']|
|optperiod|BLOCKED|Clock-source admission rejection|ticks / periodic; compatibility-override|
|optscale|BLOCKED|Clock-source admission rejection|ticks / periodic; monotonic-source-not-qualified|
|optsettle|PASS|Successful qualification|Passed requested guest gate and S5: ['60', '30']|
|optvisual|PASS|Successful qualification|Passed requested guest gate and S5: ['30']|
|ordinary|BLOCKED|Clock-source admission rejection|ticks / periodic; monotonic-source-not-qualified|
|ordinaryclock|BLOCKED|Harness failure|Ordinary image lacks diagnostic REGISTER. Process launched, enrollment rejected, exited 1.|
|ordinarydesk|PASS|Successful qualification|Passed requested guest gate and S5: desktop only|

## Lifecycle and evidence quality

**56 complete cycles** across healthy S5 guests. This count requires process-specific launch, attachment, visibility, true registration, timed closing, stop/window and worker identifiers, detach, close acknowledgement, client SHM and idle endpoint release, terminal WAIT receipt, private endpoint destruction, worker join, exit 0 and reap. Window creation and mapping are prerequisites for initial paint. Display logs failed frees; absence of a failure is weaker than a physical-page audit. Keyboard q / application close drives stopping; close_ack acknowledges window close, not a separate STOP RPC. The following launch or Terminal invocation of S5 tests continued desktop service. Missing WAIT receipts are excluded even on exit 0. See cycles and settlement per guest. Repro used the prior unmodified client and is not counted.

The preexisting diagnostic CLOSE handler replied, synchronously formatted up to 2,048 serial rows, then serviced deferred WAIT at the next loop. Window::drop could return and the two-second thread quiescence poll expire while the relay still waited. In opt1 the fifth launch reached drop, then joined=false without terminal WAIT; base2 also failed. In work1 the first export alone took 3.155 s and the worker joined before export ended. The diagnostic handler now services the subscription after close reply and before export; the new probe exits directly on terminal WAIT. No kernel, protocol or production timeout change. This demonstrates a sufficient measurement hazard, not the cause of every historical failure. Old-image A/B controls retain the historical 20 s observation only after the timed loop; these cannot certify two-second settlement. Stability-03, HR06B faults and scheduler investigations remain independent.

## Matched release observations

PC BIOS KVM2, 2 GiB, VirtIO 2D, 1280×800, Terminal and 420×448 Clock, TSC and LAPIC one-shot. Order optA/baseA then baseB/optB. Same control binary. Requested 10 s at 1 Hz and 1.25 s elsewhere, plus launch and stop. Host jobs and other guests overlapped. Compare within rows only; host contention and differing deadline skips make these observations unsuitable for claiming a controlled speedup. All distributions in the ledger use nearest-rank tails. Static has one initial submission per launch, no warm cadence. First joined is not necessarily first paint. Small-sample P99 often equals max.

| Pair / Hz | joined old/new | shadow ms | reduction | chrome ms | scene ms | submit ms | queue ms | Ready→return ms | device ms |
|---|---|---|---|---|---|---|---|---|---|
|A / 1|10/10|9.884/3.176|67.9%|6.128/1.181|19.641/9.242|9.943/7.548|0.100/0.163|9.795/7.337|0.284/0.287|
|A / 5|6/6|12.646/2.330|81.6%|8.875/0.817|24.673/6.729|14.415/3.102|0.192/0.122|14.074/2.823|0.381/0.243|
|A / 10|13/12|13.182/1.804|86.3%|9.130/0.576|26.535/4.715|13.827/5.245|0.190/0.147|13.551/5.010|0.383/0.262|
|A / 24|32/31|13.724/2.791|79.7%|8.938/1.034|26.174/8.065|24.537/4.154|0.696/0.130|0.489/0.186|0.420/0.269|
|A / 30|23/40|26.401/1.693|93.6%|12.462/0.522|44.201/4.367|48.157/4.929|46.634/0.103|0.303/4.751|0.310/0.246|
|A / 60|37/80|20.941/1.685|92.0%|10.055/0.511|35.471/4.253|35.537/4.718|35.109/0.088|0.268/4.499|0.263/0.233|
|B / 1|10/11|24.330/1.672|93.1%|11.811/0.504|40.802/4.732|15.202/4.577|0.175/0.088|6.933/4.413|0.276/0.236|
|B / 5|6/6|49.396/2.841|94.2%|24.725/0.708|84.355/6.485|22.312/7.385|0.298/0.133|18.610/7.082|0.506/0.438|
|B / 10|12/13|8.371/2.335|72.1%|5.756/0.725|16.905/6.446|16.182/6.840|0.091/0.118|15.925/6.649|0.339/0.350|
|B / 24|32/33|8.630/1.157|86.6%|5.633/0.345|16.497/3.001|16.986/3.384|0.096/0.060|16.828/3.245|0.262/0.203|
|B / 30|38/40|23.347/1.322|94.3%|11.106/0.417|39.085/3.397|29.577/3.629|17.086/0.082|0.282/3.482|0.310/0.226|
|B / 60|77/82|8.414/1.736|79.4%|5.672/0.516|16.342/4.433|13.469/4.939|11.809/0.087|0.196/4.720|0.266/0.256|

The historical 0.567→4.698 ms at 1 Hz did not repeat in either pair: A 9.943→7.548 ms, B 15.202→4.577 ms. Queue medians were 0.100/0.163 ms and Ready→client return 9.795/7.337 ms. Instrumented work1/work2 instead saw 0.271/10.043 ms submission with the same optimized renderer, and Ready→return 0.133/9.689 ms. This variability exceeds the old gap. At 60 Hz in baseA, queue median 35.109 ms coincided with prior composition for a median 34.579 ms. Correlation does not establish scheduler or renderer causation. No isolated scheduler dispatch timestamp: resume includes syscall return. See prior_own, prior_other, prior_comp, wake_during_comp, cold first_joined and warm_submit. Scenes include all windows. Static initial-only submissions and skipped deadlines are in client_observations. Ledger metrics: render, queue, accept, reply_ready, reply_call, resume, submit, shadow, chrome, plain_content, decorated_content, compose, present, render_to_flush_return. Missing joins stay missing. Device return is not physical scanout.

## Native utilization and concurrent clients

DLW counters are ten fixed 64-bit cells per Display (80 bytes, diagnostic only), reset at export. Mask/fallback counts are effect calls, rounded/unsupported count chrome calls, candidates are visited halo samples, stores count filled span words including overwrites, blends count nonzero halo alpha inside clipped valid storage. Clipped counts excluded bounding-box pixels per effect and outer chrome, not unique screen pixels. Windows/scenes measures visible layer visits per redraw. No new production memory. Unsupported radii are not an added fallback path. The first interval includes boot. No isolated overhead estimate: counters and close ordering differ together. Compare work1/work2 against optA/B as a sensitivity check only. The 70% target remains per configuration; lookup still incurs bounds, perimeter traversal and destination blending, while scene cost includes other layers and client reads.

| Run | Scenes | Windows | Mask / fallback | Rounded / unsupported | Candidates | Stores | Blends | Clipped |
|---|---|---|---|---|---|---|---|---|
|cycles2|424|918|901/0|495/0|59561988|484181270|47384720|4956710|
|damage|449|1255|1238/0|807/0|74608080|704128982|59675261|105483192|
|tcg|61|110|94/0|50/0|6352152|51044020|5061720|378660|
|videoactive|68|139|123/0|72/0|7517556|60135204|6054195|136476|
|videocontrols|372|1051|1035/0|680/0|55317300|450065060|44931235|949980|
|videolong|1581|4676|4659/0|3096/0|245258388|1999523172|199416315|4182588|
|videomain|179|470|453/0|292/0|24813516|201228244|20121545|430836|
|videowide|211|565|548/0|355/0|36023232|295414910|29472987|516468|
|videowide60|1968|5834|5816/0|3867/0|379279088|3125707614|311214407|5215524|
|work1|444|1092|1075/0|649/0|66152796|558837018|52334848|10837354|
|work2|446|1095|1077/0|650/0|66293316|559943660|52447135|10840030|

Bounded loadtest limits each active stream to 28 stamps or three seconds, and independently records window, owner and client kind. These are separate native threads in a shared address space. The second phase has two animators, the third a polling peer, the fourth three animators; no simultaneous-start barrier. Stack phases add static windows. DLS 1,157/1,178 and DLK 1,110/1,155 were below capacity. Joined samples are not throughput. Full and partial coverage were not separately controlled.

| Client kind | Original n / median submit ms | Optimized n / median submit ms |
|---|---|---|
|80|27 / 17.107|27 / 9.277|
|81|23 / 122.382|27 / 14.320|
|91|22 / 127.470|28 / 12.343|
|82|27 / 52.821|27 / 12.239|
|83|26 / 103.549|28 / 42.557|
|93|22 / 124.209|28 / 42.949|
|94|25 / 108.011|28 / 42.859|
|102|20 / 33.811|20 / 15.973|
|104|20 / 53.443|20 / 22.096|
|108|20 / 69.394|20 / 10.572|

## Interaction, backends and pixels

Limine interaction/drag.ppm and resize.ppm show the same overlapping clock and Terminal before and after edge resize. Inspected captures show coherent borders, buttons and shadow; five resize notifications through 499×448, 145 pointer events, 413 callbacks, zero reported skips. Relay median/P95 .326/1.828 ms and diagnostic input .667/9.537 ms (193 each), not host input to visible update. The cursor locator failed before relaunch; this is not a clean guest. Two synchronized reruns missed TSC admission. Historical optinteract includes minimize/restore. Continuous drag, reversal, maximization, dock/menu, boundary movement, exposure and trails lack complete matched verification. Tasks Monitor reached app_main_started and dock_state_running, but Terminal visibility timed out before the clock could launch. Concurrent Tasks animation remains NOT_RUN.

The expanded mixed test compares 100×12 fresh scenes including minimize, off-edge restore and removal with padded strides. Clipped geometry, multiple shadows, active/inactive states, odd/even and minimum dimensions, solid, ramp, checker, noise and photographic tests passed byte comparison. Fresh reconstruction cannot prove stale-region retirement on a live device. Styling and GPU path unchanged.

| New guest | Source / event | Outcome | Complete cycles | DLS / DLK overflow |
|---|---|---|---|---|
|base1|tsc/lapic-oneshot|healthy S5|6|0/0|
|base2|tsc/lapic-oneshot|teardown failure|0|0/0|
|baseA|tsc/lapic-oneshot|healthy S5|4|0/0|
|baseB|tsc/lapic-oneshot|healthy S5|5|0/0|
|basecoarse|ticks/lapic-periodic|healthy S5|2|0/0|
|baseefi|ticks/lapic-periodic|admission rejection|0|0/0|
|basefour|ticks/lapic-periodic|admission rejection|0|0/0|
|basemulti|tsc/lapic-oneshot|healthy S5|0|0/0|
|baseperiod|ticks/lapic-periodic|admission rejection|0|0/0|
|cycles1|ticks/lapic-periodic|admission rejection|0|0/0|
|cycles2|tsc/lapic-oneshot|healthy S5|10|0/0|
|cycles3|ticks/lapic-periodic|admission rejection|0|0/0|
|damage|tsc/lapic-oneshot|healthy S5|0|0/0|
|interaction|tsc/lapic-oneshot|incomplete; see error|0|569/0|
|interaction2|ticks/lapic-periodic|admission rejection|0|0/0|
|interaction3|ticks/lapic-periodic|admission rejection|0|0/0|
|opt1|tsc/lapic-oneshot|teardown failure|0|0/0|
|opt2|tsc/lapic-oneshot|teardown failure|0|0/0|
|optA|tsc/lapic-oneshot|healthy S5|7|0/0|
|optB|tsc/lapic-oneshot|healthy S5|7|0/0|
|optcoarse|ticks/lapic-periodic|teardown failure|0|0/0|
|optefi|tsc/lapic-oneshot|teardown failure|0|0/0|
|optfour|ticks/lapic-periodic|admission rejection|0|0/0|
|optmulti|tsc/lapic-oneshot|healthy S5|0|0/0|
|optperiod|tsc/lapic-periodic|healthy S5|2|0/0|
|repro|tsc/lapic-oneshot|healthy S5|0|0/0|
|svga|ticks/lapic-periodic|admission rejection|0|0/0|
|tasks|tsc/lapic-oneshot|incomplete; see error|0|0/0|
|tcg|ticks/lapic-periodic|healthy S5|0|0/0|
|videoactive|tsc/lapic-oneshot|healthy S5|0|0/0|
|videocontrols|tsc/lapic-oneshot|healthy S5|0|230/0|
|videolong|tsc/lapic-oneshot|healthy S5|0|5892/3024|
|videomain|tsc/lapic-oneshot|healthy S5|0|0/0|
|videowide|tsc/lapic-oneshot|healthy S5|0|0/0|
|videowide60|ticks/lapic-periodic|healthy S5|0|6744/3882|
|work1|tsc/lapic-oneshot|healthy S5|7|0/0|
|work2|tsc/lapic-oneshot|healthy S5|6|0/0|

four = PC KVM4; efi = Q35 OVMF; period = explicit periodic; coarse = invtsc disabled. No clean pair across all secondary configurations. TCG static is coarse compatibility only. VMware device selected Limine 1024×768 after geometry mismatch; active SVGA NOT_RUN. Physical hardware NOT_RUN. Kernel and embedded Display SHA-256 and byte offsets in identities (ELF section table end, unique SHM release diagnostic); use those, not loose build-directory copies. Probes: repro bin3, A/B and multi ctrlbin, video native_timed, others bin. Ordinary and diagnostic offline release builds succeeded. Host tests including photo, health and cadence: {'test-sunlight-ui': 292, 'test-sunlight-display': 117, 'test-sunlight-kernel': 255, 'test-sunlight-ipc': 194, 'test-sunlight-media': 38, 'test-sunlight-virtio': 36, 'test-sunlight-gpu-comp': 14, 'test-health': 3, 'test-cadence-build': 0, 'test-cadence': 1, 'test-photo': 1}. No production cache growth. No clean CPU or memory high-water comparison.

## Native timed MJPEG

| Case | Clock | Submitted / expected | Elapsed ms | Submit median / P95 ms | Scene prefix n / median ms | Expired drops | Cleanup |
|---|---|---|---|---|---|---|---|
|videoactive|TSC|18/interactive|interactive|0.60389 / 6.32293|18 / 5.678|0|[3, 0, 0, 0, 907200, 541, 541, 0]|
|videocontrols|TSC|304/interactive|interactive|0.73405 / 7.68143|294 / 3.916|0|[3, 0, 0, 0, 907544, 8588, 8588, 0]|
|videolong|TSC|1440/1440|60000.0|1.0215 / 13.94268|325 / 7.755|0|[3, 0, 0, 0, 907832, 38663, 38663, 0]|
|videomain|TSC|120/120|5000.0|0.73921 / 14.49988|120 / 7.331|0|[3, 0, 0, 0, 907544, 3369, 3369, 0]|
|videowide|TSC|150/150|5000.0|1.63947 / 18.50214|150 / 7.769|0|[3, 0, 0, 0, 1570544, 4162, 4162, 0]|
|videowide60|unqualified|1800/1800|60000.0|0.69479 / 16.81352|370 / 10.000|0|[3, 0, 0, 0, 1570712, 47988, 47988, 0]|

MEDIA-04A LONG reported 60,000 ms; 04B LONG 60,823.68 ms. 02 optimized MAIN/WIDE were 4,997/5,207 ms with .672/4.169 ms median submit. Host load differs. The 1,800-frame WIDE reached EOF on ticks, excluded from TSC comparisons. Frame leases use the 04A cleanup check (three free, no outstanding, balanced allocations), code 0 and reap required by media.py. Controls exercise pause, step, resume and restart; active uses q during playback. See video.events and video.ms for actual receipts and tails. Expired drops are not a measurement of every missed presentation interval. DLS prefix includes VIDEO owner commits, not frame-index correlation. No A/V or timing API change.

## Damage audit only

The 420×450 sweep in damage changed 0, 1, 256, 4096, 18,900, 94,500 or 189,000 source pixels per update. See cases 420x450:2–8. One-pixel changes still visited 1,735,000 client pixels and transferred 203,826 pixels in all 26 joins. The 16² and 64² stamps approximate small animation only; no isolated hand, text, full VIDEO-frame changed-pixel, move or resize amplification measurements. The 420×448 clock repaints live content. Interaction receipts establish geometry changes, not exact changed area.

sunlight-ui/app.rs commit_observed publishes live mapped SHM and overlay words, without a client dirty rectangle. Display COMMIT_FRAME validates owner/ID and samples eligible previews before reply, then expands to window bounds or full first damage. Movement and resize must cover old and new effect footprints. redraw_scene rebuilds visible layers, chrome, panel, overlays and cursor before present_dirty_regions can restrict backend transfer. SurfaceLayout bounds readable rows by pitch and allocation. Resize replaces the mapping generation; old mappings depend on outstanding references. Reply is neither an immutable snapshot nor an exclusive reuse fence. Do not assume unchanged bytes across concurrent writes, remap or owner loss.

Proposed sequence only: define content validity and generation/lifetime rules first; instrument exact input regions and fallback reasons; validate and clip bounded regions with full fallback; propagate old/new exposure including halo and overlays; replay intersecting layers in stack order against valid background; differential-test every incremental result against full reconstruction; only then measure backend transfer and responsiveness independently.

## Acceptance

- reconciliation: **PASS**
- release_builds: **PASS**
- pixels: **PASS tested inputs**
- lifecycle_count: **PASS**
- lifecycle_reliability: **PARTIAL**
- shadow_70: **MIXED**
- geometry: **PASS observed**
- instrumentation_overhead: **INCONCLUSIVE**
- one_hz: **VARIABLE**
- interaction: **PARTIAL**
- multi: **PARTIAL**
- secondary: **PARTIAL**
- media: **PARTIAL**
- scanout: **NOT_RUN**
- damage: **AUDIT ONLY**
- readiness_03: **HOLD**

Changed files: services/sunlight-display/src/decoration.rs, services/sunlight-display/src/latency.rs, services/sunlight-display/src/main.rs, services/sunlight-display/src/tests/decoration_tests.rs, docs/architecture/sunlight-display-latency-02a.md, docs/architecture/sunlight-display-latency-02a-results.json. Diagnostic fixtures and raw data remain under target/.
