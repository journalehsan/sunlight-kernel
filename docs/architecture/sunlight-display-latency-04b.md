# SUNLIGHT-DISPLAY-LATENCY-04B — Deterministic adaptive occlusion qualification

December 19, 2026. [Machine-readable ledger](sunlight-display-latency-04b-results.json). Evidence is under `target/display-latency-04b/`. The [04 report](sunlight-display-latency-04.md), [04 ledger](sunlight-display-latency-04-results.json), [04A report](sunlight-display-latency-04a.md), and [04A ledger](sunlight-display-latency-04a-results.json) are preserved.

## Deterministic native workload

[Display's replay fixture](../../services/sunlight-display/src/replay.rs) runs once, in a dedicated release image built with `SUNLIGHT_DISPLAY_REPLAY=1`. It requires an active 1280×800 VirtIO GPU 2D scanout and no application windows. The shell can register during login; replay temporarily sets aside registered desktop windows and restores them before the first ordinary redraw. It exercises Display's real damage painter and graphics transfer calls with Display-owned backing. The scene does not include application IPC, independently scheduled clients, pointer events, or the shell. Motion and resize timings here represent phase-matched composition work; live UI and client timings belong to the lifecycle runs.

The workload version uses seed `0x04b12800`, a static XRGB fullscreen backdrop at ID 1, then one ID per app layer in back-to-front order. Sources start from a fixed per-ID linear congruential stream; the high byte is 255 for XRGB and fixed at 72 or 112 for translucent ARGB. The cursor is fixed at (1260,780). Coordinates below are client origins for borderless windows and chrome origins for decorated windows. Each arm starts from a fresh source stack and a full damage-only composition. During the next 108 frames, the first eight warm up the same painter. Every timed arm receives sequence 8–107, preserving frame history.

| Workload | Geometry and updates |
|---|---|
| Single | Decorated 320×240 at (160,140); client commit. |
| Separated | Borderless 320×240 at (160,140) and (700,140); both publish each frame. |
| 25%, 50%, 75%, 100% | Borderless 320×240 at (160,140); identical opaque upper at x=400,320,240,160 respectively; only the lower layer publishes. |
| Translucent | Lower as above and 320×240 straight ARGB at (216,170), alpha 112; lower publishes under the overlap. |
| Mixed | Lower, the 75% opaque cover, and the translucent overlay, in that order. |
| Drag | Lower and decorated 440×350 upper; origin (160+7t,140+t) with triangle phase t=0…32…1 over 64 frames. Submit old and new footprints. |
| Resize | Lower and decorated upper at (224,140), with requested width 184+8t and height 190+5t; same triangle, fixed packed 440×350 source backing. Submit old and new footprints. This measures composition of live geometry changes, without new app mapping allocation. |
| Fragmented | Lower and twenty 4×100 strips at (165+12i,180); lower publishes. |
| Animated | Five decorated 320×240 clients in stack order at (160+45i,140+20i); all five publish each frame. |
| Translucent stack | Lower plus straight ARGB at (190,150) and (216,170), alpha 72 and 112 respectively. Only the lower publishes. |

Publishing toggles a deterministic RGB word in each participating surface, then submits its full readable content rectangle through the existing Display damage policy. There is no client-side damage protocol in replay. A frame receipt contains sequence number, a scene digest over desktop geometry, cursor, ordered window identities, actual content and paint bounds, material and source layout, every source pixel and submitted damage; a separate effective damage digest; and a digest of the complete composed buffer. The validator rejects a missing arm, divergent fingerprints, noncontiguous sequence, missing VirtIO activation or a clock that did not stay on qualified TSC and LAPIC one-shot. Fingerprints are matching evidence; the carried 3,591 comparisons are the byte-by-byte oracle.

Each boot replays the entire matrix twice, rotating arm placement by case and reversing it in the second trial. Logging, hashing and source mutation are outside measurement. The bare image measures composition including all preparation, plus presentation through the graphics call boundary. The observed image also measures preparation, nested coverage construction, processed work and planner decisions. Its timing is kept separate. Counted work includes client visits, desktop upper copies, solid background fills, shadow blends and chrome stores. A pixel can contribute several operations; the counters do not cover every operation. Avoided operations subtract the matched damage arm's count at the same sequence. Plan avoided footprint area is a separate estimate. Tails use nearest ranks, and variability is reported as median absolute deviation. The fixture records source allocation size; the algorithm's additional memory is bounded separately from fixture data and observer storage.

To recheck the timing-qualified receipts from the repository root:

```bash
python3 tools/display_latency_04b.py \
  target/display-latency-04b/{bare-4,bare-5,bare-6,stage-3,stage-4}/serial.log \
  -o target/display-latency-04b/qualified-only.json
```

## Evidence carried forward

04/04A established 3,591 byte-identical whole-desktop comparisons, 757 newly executed hosted regression checks in 04A, 56% hosted adaptive composition improvement in the fully covered fixture, eight simultaneous registered applications with reaping, and sustained covered EOF and lease settlement for both media formats. The original unmatched timing and historical guest-health classifications remain unchanged. The checksums in `target/display-latency-04b/prior.sha256` record the reports and ledgers used here.

## Matched performance

The corrected images were measured on PC BIOS KVM2, VirtIO GPU 2D, 1280×800. Three bare boots (`bare-4` through `bare-6`) and two observed boots (`stage-3` and `stage-4`) qualified TSC and LAPIC one-shot and reached S5 with both CPU receipts. Together they recorded 39,000 measured frames across 1,300 distinct workload/sequence pairs. The scene identities, effective damage and complete composed pixel digests matched across all arms and boots. `bare-3` and `stage-2` added 15,600 matching receipts with coarse timing; the ledger keeps only functional evidence and, where available, work counters for those boots. `bare-1` rejected the fixture before it set aside the preregistered desktop window. The bare trials share a host and overlapped for part of the run; the host was also serving separate qualification jobs. The observed tails include interrupt and scheduling time, and the spread between trials matters more than any one outlying median.

The composition and presentation columns show the median of per-trial medians in microseconds in **damage / forced / adaptive** order for `bare-4` and `bare-5`. The change columns show the observed range across the four paired trials. Lower is better. The ledger retains each run's sample counts, median, P95, P99, maximum and median absolute deviation without pooling observer timings.

| Workload | Composition (µs) | Adaptive median change | Adaptive P95 change | Presentation (µs) |
|---|---:|---:|---:|---:|
| Single | 312.8 / 263.4 / 353.9 | −0.1% to +208.9% | +3.7% to +231.9% | 129.3 / 161.8 / 168.3 |
| Separated | 464.9 / 171.6 / 464.0 | −10.6% to +55.6% | −7.9% to +85.9% | 316.1 / 247.1 / 312.1 |
| 25% cover | 237.9 / 103.5 / 144.3 | −55.5% to −15.2% | −68.3% to −28.7% | 175.7 / 165.4 / 183.2 |
| 50% cover | 261.7 / 114.8 / 137.7 | −61.2% to −32.4% | −70.5% to −51.1% | 187.2 / 170.1 / 168.8 |
| 75% cover | 278.1 / 104.7 / 140.8 | −61.1% to +8.5% | −70.9% to −15.4% | 173.0 / 154.1 / 166.9 |
| 100% cover | 266.6 / 88.2 / 91.4 | −66.6% to −60.9% | −75.2% to −59.9% | 164.2 / 158.3 / 160.4 |
| Translucent | 691.8 / 541.1 / 443.6 | −47.3% to +7.7% | −64.0% to −17.5% | 229.6 / 220.0 / 166.7 |
| Mixed | 658.8 / 357.9 / 349.0 | −62.9% to −33.7% | −64.8% to −31.3% | 177.9 / 164.4 / 166.1 |
| Drag | 1657.9 / 1261.9 / 1390.2 | −48.7% to +27.5% | −21.1% to +84.6% | 259.8 / 274.4 / 250.9 |
| Resize | 1226.7 / 1021.8 / 1005.9 | −30.9% to +45.2% | −48.7% to +199.0% | 239.2 / 234.3 / 230.0 |
| Fragmented | 273.3 / 260.9 / 244.9 | −30.5% to +40.0% | −23.7% to +75.8% | 166.8 / 170.4 / 180.0 |
| Animated | 3643.2 / 1277.8 / 1725.0 | −72.3% to −4.9% | −73.3% to −2.2% | 235.0 / 205.9 / 224.2 |
| Translucent stack | 734.9 / 618.8 / 616.2 | −18.6% to +31.7% | −46.9% to +2.8% | 165.7 / 163.8 / 153.5 |

The 25%, 50%, 75% and 100% scenarios avoided 19,200, 38,400, 57,600 and 76,800 counted operations per frame. Mixed retained translucent blending and avoided 57,600 operations per frame. Both occlusion modes fell back on every fragmented frame. Full cover and the animated stack demonstrated a net improvement after preparation in the tabulated runs; the same presentation work still runs. The two additional `bare-6` trials confirmed full cover savings of 63.0% and 66.5%, alongside single-window median increases of 5.6% and 20.2% and separated-window increases of 11.8% and 134.9%. The data do not establish the absence of a material common-workload regression, including across the drag, resize and fragmentation tails.

### Translucent overlay

The two-layer translucent workload reproduced an adverse median in three of six bare trials, ranging from +2.2% to +46.8% in those trials. The other three improved, so the historical +21.2% is not a stable estimate. In `stage-3`, every adaptive frame for this workload selected damage due to unproven opacity, built no coverage, and touched the same counted work as damage. Median complete adaptive preparation for this exit was 57.9–59.4 µs with observation, compared with 245.1 µs for forced in the first trial. Mixed retained occlusion, and the all-translucent upper stack still reached the bounded planner: it had zero useful coverage but cost 189–207 µs of observed preparation. Its two `bare-6` medians increased by 26.7% and 37.7%. The bare trials did not establish a repeatable crossover for a new heuristic. No selector policy change was justified. Instrumented preparation includes selection and plan construction; nested coverage time is reported separately. For an early exit the complete preparation interval is the selection cost.

## Live interaction

`apps-eight-1` reused the 04A adaptive image and application admission sequence: Terminal, Calculator, Files, Edit, Tasks Monitor, System Preferences, Clock, and Melody Mina. After all eight registered, Melody's collection changed in response to a click. Title and close landmarks tracked the drag from (120,50) to (84,88) and width from 1040 to 945, exposing previously obscured regions of the live stack. Alt+Tab changed Display focus to Clock, and an ordinary title-bar gesture minimized Melody. The probe observed the minimized state via LIST_WINDOWS and restored via the existing ACTIVATE_WINDOW request. All eight detached and reaped through ordinary close paths. Melody exited 0; ordinary managed termination produced 143 for six other apps. The shell accepted shutdown after the app suite; ACPI S5 and both CPU health receipts were present on TSC and LAPIC one-shot. The initial narrow Tasks pixel sample was unchanged and is not evidence of a stall or animated input latency.

## Multimedia lifecycle

The exact unmodified 04A diagnostic ELF was recovered from its disposable FAT image. Its SHA-256 is `305a0c93f0945a16e606fd352bbf0ab163b3cfae9bb05288b1504e548c651ebb`. The clips are the prior 60-second 320×240/24 FPS and 640×360/30 FPS MJPEG AVIs. The first player in each cycle ran behind an opaque pinned Terminal, with enough title bar left exposed to close it while its client area remained covered. The relaunch uses a new process and window. Crop witnesses exclude the software cursor; they show changing content after exposure, without identifying the exact last acknowledged source frame.

| Attempt | Verified outcome |
|---|---|
| `long-cycle-2` | First player submitted 63 frames and settled before EOF. Relaunch displayed changing frames, then settled after 612 submissions. Both windows detached; both players exited 0 and reaped. Both reported three free leases and balanced diagnostic allocation and free counts. ACPI S5 completed; per-CPU health rows were absent in this attempt. |
| `wide-cycle-4` | First covered close settled before EOF after 67 submissions, with cleanup, detach, exit 0 and reap. Relaunch presented changing frames after uncovering. The attempted quit key did not reach the player while the Terminal remained pinned; no second settlement or S5 credited. Coarse clock, functional evidence only. |
| `wide-cycle-5` | Primary clock admitted. First covered close settled before EOF after 69 submissions, with cleanup, detach, exit 0 and reap. Relaunch continued playback; ordinary title-bar close stopped submission at 853 frames. Display's forced termination arrived while the diagnostic was still exporting rows, ahead of the cleanup receipt. There is no complete export, normal exit, lease settlement or healthy S5 claim for the second player. |
| `wide-cycle-6` | Primary clock admitted. First covered close settled before EOF after 49 submissions. Relaunch showed changing content after uncovering, but the attempted quit key produced no stop or detach receipt for the second player. The wrapper timed out before S5. Key delivery was not established. |
| `wide-active-s5-2` | Separate short visible run: 23 ordered submissions, three free leases, allocation and free counts both 672, window detach, exit 0 and reap. ACPI S5 completed with both CPU shutdown receipts. The coarse clock admits lifecycle evidence only. |

Prior cover geometry and pointer staging misses are retained. Wide cycle 3 reached EOF and was forcibly terminated while exporting diagnostics. These observations distinguish process retirement from a reported lease settlement. There is no per-window successful SHM-release receipt: no release failure was logged for the settled players, which detached and had their process resources reaped. Worker lifetime is bounded by the unmodified diagnostic's stop and cleanup receipts where present; this does not establish settlement of a different player or decode worker implementation. The ledger separately records available commit call latency in guest TSC cycles from the diagnostic's pre-call and post-call timestamps. Interactive visibility, scheduling and submission timings are unmatched and are not used as a comparison between the three compositors.

## Production decision

Keep DISPLAY-LATENCY-03 as the ordinary default. `SUNLIGHT_DISPLAY_OCCLUSION=damage` is the explicit compatibility override; `forced` and `adaptive` remain explicit opt-ins. The ordinary release built without replay or app observation, booted the VirtIO 2D desktop, and reached ACPI S5 with both CPU health rows. It used the ordinary coarse timer configuration. No new idle redraw source is introduced by the one-shot diagnostic or the unchanged production selector.

| Gate | Evidence and limit |
|---|---|
| Equivalent pixels, alpha, exposure | Prior byte-parity oracle and targeted exposure/alpha tests pass. Replay checks effective damage and the complete composed buffer for all accepted frame identities. |
| Memory, recurring allocation, fallback | The existing fixed stack, region and draw limits and allocation-free selection path are unchanged: 2,848 bytes for the plan and region lists plus up to three cached adaptive records, before compiler temporaries. Replay source allocations peak at 5,632,000 bytes, separate from fixture and observer receipts. No production RSS high-water comparison is claimed. |
| App lifecycle | Simultaneous registration, input, focus, geometry, minimize/restore, exit and S5 verified on the adaptive diagnostic image. |
| Multimedia lifecycle | Covered EOF evidence retained. Covered early closure and relaunch demonstrated, with the wide relaunch settlement and exact latest-frame/SHM receipts still open. Shutdown health is scoped to the runs where the CPU records were captured. |
| Secondary backends | Prior diagnostic and ordinary compatibility results retained. No new production renderer or backend change required a repeat. Physical scanout and VMware SVGA qualification remain optional. |

The Display hosted regression suite passed 125 tests (six historical manual checks ignored). Both replay releases and the ordinary release built. The raw boot and stage logs and each image's run classification are in the evidence directory and ledger.

DISPLAY-LATENCY-05 can proceed independently on the already qualified damage-only path. It should verify its own client damage semantics and exposure behavior against 03. Adaptive promotion remains a separate decision. DISPLAY-LATENCY-05 was not started. No commit or push.
