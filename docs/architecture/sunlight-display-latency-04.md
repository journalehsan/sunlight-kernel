# SUNLIGHT-DISPLAY-LATENCY-04 — Conservative software occlusion

December 19, 2026. [Qualification ledger](sunlight-display-latency-04-results.json). Raw attempts and analysis are in `target/display-latency-04/`. The [02B decoration qualification](sunlight-display-latency-02b.md), [03 damage qualification](sunlight-display-latency-03.md) and [03 results](sunlight-display-latency-03-results.json) remain the baselines.

## Rendering contract

Display owns the software stack and destination. The legacy client protocol publishes a whole readable surface. It supplies neither client damage nor an immutable snapshot or reuse fence. Display serializes geometry, mapping replacement and painting on its own thread; clients may write the same backing concurrently. The proof uses Display-owned geometry, validated layout, format, and overwrite semantics. Pixel comparisons require equivalent stable sources.

| Layer | Opacity contract and treatment |
|---|---|
| Solid background and fullscreen wallpaper | Solid fill overwrites; a validated fullscreen XRGB shell can replace it. Reconstruct only the uncovered lower backdrop. |
| Ordinary client | XRGB interior replaces the destination; borderless XRGB copies the packed source word. Edge coverage can blend. For borderless or fullscreen XRGB count only the validated readable extent. For decorated windows prove the preceding chrome fill. No pixel scan. |
| Alpha client and transparent overlay | Straight ARGB varies per pixel. Borderless ARGB contributes no coverage. The decorated compatibility path blends over the already opaque body, so the body alone can prove the middle band. |
| Title bars, borders, text and controls | Current chrome fill is solid, including the reserved glass compatibility material. Text and control edges may blend. Count only the band's initial solid outer fill. A genuinely translucent chrome mode must not use this proof. |
| Rounded corners and antialiasing | Exclude the top and bottom corner bands, even where some pixels are solid. The inner client mask retains its normal blend and rounding. |
| Shadows and focus glow | Premultiplied blends; never occluders. The upper shadow outside its proven window band still sees lower content. A higher opaque band can hide a lower shadow. |
| Menus, dock, top panel, tooltips | Shell draws into its own publication. Panel and authorized popup bounds select checked shell copies above normal windows. No separate coverage inferred from component names, bounds or alpha; the upper copies keep their existing order. |
| Notifications, switcher, snap preview | Late Draw operations can blend. Notifications and the switcher use the 03 replay; the snap outline keeps its normal late pass. |
| Software and hardware cursor | The saved-under sprite can blend; the hardware cursor is independent. Neither contributes coverage. |
| Lock screen | Separate fill and presenter or recovery text; use 03 replay. |

## Algorithm and bounds

```mermaid
flowchart LR
    D["03 damage batch"] --> P["Per clip: walk front to back"]
    P --> I["Record visible parts, then subtract proven overwrite"]
    I --> R["Replay backdrop and visible parts back to front"]
    I -->|"Unsupported or over capacity"| B["03 replay of the same clip"]
    R --> O["Panel, popups, snap and cursor"]
    B --> O
    O --> T["03 presentation and recovery"]
```

The footprint bounds the existing painter's client area or chrome, controls, glyphs and effects. Coverage is a different rectangle. For floating chrome, trim the clamped outer corner radius from the top and bottom; the outer chrome span fills the entire resulting band before blends. A square maximized window has zero trim. Borderless XRGB uses the same origin and validated readable extent as the painter. A completely visible footprint is drawn once with the original clip, a partially visible one with disjoint clips, and a wholly covered one is skipped.

The remaining region starts as the damage clip. A subtraction replaces each intersected half-open rectangle with up to four disjoint strips. There is no bounding union or approximate coverage. Every omitted pixel is overwritten by a higher layer; if that layer is clipped in turn, an even higher overwrite still supplies the pixel. Replay keeps every retained blend in the original order. Preparation never writes pixels, so a failed plan can fall back before any partial replay.

```mermaid
flowchart TD
    F["Upper window footprint"] --> V["Retain footprint intersected with the remaining clip"]
    V --> O{"Proven destination-independent overwrite?"}
    O -->|yes| S["Subtract that rectangle from the remaining clip"]
    O -->|no| L["Visit the next lower window"]
    S --> L
    L --> B["Reconstruct remaining backdrop before replay"]
```

| Approach | Storage and work | Tradeoff |
|---|---|---|
| Bounded rectangle subtraction | O(L × R) intersections per clip; replay is bounded separately. | Fits the rectangular painter. Small disjoint windows draw once; large covers can eliminate whole layers. Interleaved strips can exhaust capacity. |
| Scanline spans | Two spans of two 32-bit endpoints per row: 12,800 / 17,280 / 23,040 / 34,560 bytes. | Better contour fidelity; height-dependent traversal, potentially many fragmented intervals, and more painter changes. |
| 16×16 fixed tiles | Packed coverage map: 500 / 1,020 / 1,800 / 4,050 bytes before replay metadata. | Predictable coverage; partial tiles keep all work. Small covers or narrow exposure lose precision; tiles need replay consolidation. |
| Hybrid conservative bands and rectangles (selected) | Same rectangle complexity; no resolution-dependent storage. | One proof rectangle per window; uncertain rounded edges replay through the existing painters. |

The caps are 32 stack records, 16 disjoint remaining regions, and 96 draw entries per damage clip. A rectangle is 16 bytes and a draw entry is 24 bytes on x86_64. The 2,320-byte plan and two 264-byte region lists use 2,848 bytes of bounded array and control storage at **1280×800, 1920×1080, 2560×1440, and 3840×2160**, excluding compiler temporaries, call frames and existing 03 damage storage. There is no additional persistent normal-release storage per screen or per window, and no recurring allocation. Diagnostics add 56 bytes per plan and 278,528 bytes of bounded sample storage (2,048 rows × 17 counters × 8 bytes). The damage batch has at most 16 disjoint clips. Repeated painter entry cost depends on fragmentation even when the number of pixels falls.

Stack, fragment or draw cap, unsupported backend/global scene, invalid geometry, active mode change and uncertain presentation use 03 replay of the same clip. An unknown or unvalidated borderless surface does not contribute coverage, but can still be drawn through the original painter or be safely covered by a higher proven overwrite. No occlusion fallback expands graphics damage or initiates a redraw.

Diagnostic `DLO` samples join by the existing bounded message index. Fields: preparation ns, applied plans, eligible windows visited, fully skipped and partially clipped footprints, proven union pixels, draw entries, remaining regions, unsupported opacity, rejected layout, peak regions, fallback mask and count, prepared clips, shadow blends, base chrome stores and non-desktop client pixels visited. Fallback mask bits are unsupported scene, geometry, layer cap, fragment cap, draw cap. Pixel operation counts overlap between layers and exclude exact glyph/control operation counts.

## Damage integration

The current whole-surface publication, owner validation, bounded preview and acknowledgement remain in place. Desktop invalidation still comes from the 03 marks: old and new move/resize/halo footprints; full or bounded changes for creation, removal, first present, mapping replacement, visibility, minimize/restore, maximize, focus, decoration, stack, workspace and mode. Existing session checks, late layers, software cursor restore/save, and backend recovery retain their order. Only visible composition is clipped further. Graphics presentation keeps the 03 batch; a fully covered commit can still transfer unchanged pixels. Exposure uses the latest valid mapping without any deferred occlusion state, scheduling change, IPC field or lease change.

## Qualification

The full painter, 03 damage path and 04 path use distinct destinations and equivalent stable sources. The candidate is selectable by compiling Display with `SUNLIGHT_DISPLAY_OCCLUSION=1`; the ordinary default build keeps 03. An embedded image must actually rebuild its Display service when changing the value: changing a child environment variable alone can leave the parent Cargo build cached.

The release oracle passed **3,591 complete three-way pixel comparisons** across 3,300 deterministic mixed operations at 319×243, 463×311 and 527×379. Every comparison includes padded rows, trailing guards, and identical graphics damage for 03 and 04. Additional targeted tests cover two opaque windows covering a lower client, repeated hidden updates, a one-column then one-pixel exposure, invalid stride, borderless ARGB and fragmentation fallback. The bitmap oracle ran 400 randomized geometry batches, with 391 reaching the conservative fragment cap. The first one-pixel attempt exposed a fixture error: it invalidated only the lower rectangle and missed an upper surface's newly occupied column. The same stale pixel appeared in 03. The corrected test submits old and new extents before the single-pixel update. No renderer defect was reproduced in the final oracle.

### Paired software benchmark

The 1280×800 hosted benchmark uses the same release binary, damage and decorations for both arms, alternating arm order across 48 samples per active case. Source data are stable during each pair and the full destinations match after each sample. Composition times below are trace-off. Counted work sums client visits, solid background and panel copy operations, shadow blends and chrome span stores; it is not a count of distinct desktop pixels. Work reduction and preparation cost come from the separate trace-on run. Raw logs and median, P95, P99, maximum and sample count are in the ledger.

| Workload | Median composition, 03 → 04 (µs) | Counted work removed |
|---|---:|---:|
| A. Unobstructed animation | 174 → 145 | 24.1% |
| B. Two separated animations | 182 → 147 | 24.1% |
| C. 25% client overlap | 322 → 213 | 35.7% |
| D. 50% client overlap | 347 → 222 | 43.8% |
| E. 75% client overlap | 708 → 329 | about 50% |
| F. Fully covered animation | 298 → 131 | 57.1% |
| G. Three overlapping windows | 664 → 314 | 59.5% |
| H. Five overlapping windows | 1,687 → 442 | 79.4% |
| I. Ten overlapping windows | 1,780 → 435 | 88.3% |
| J. Maximized cover | 469 → 56 | 68.4% |
| K. Movement | 1,709 → 1,177 | 38.4% |
| L. Resize | 1,612 → 1,029 | 42.8% |
| M. Translucent overlay | 551 → 537 | 18.6% |
| N. Fragmentation fallback | 180 → 182 | 0% (48/48 fallbacks) |
| O. Static | No client update or sample | No new redraw source |

F removed all 76,800 covered lower client visits per sample. It still painted the upper client. The single-window arm saved a lower wallpaper copy; its P99 fell from 203 to 159 µs. This is a net composition result, including planning cost. Instrumented median planning was roughly 2–3 µs on the host. Movement, resizing, translucency and fragmentation save less; fragmentation is deliberately limited and costs about 1% in trace-off median in this fixture. The hosted pair does not benchmark VirtIO transfer, client submission or input latency. The transferred rectangle set is identical by design; transfer time can still vary in a native run.

### Guest boundaries

The PC BIOS KVM2, 1280×800 VirtIO run `primary1` qualified TSC and LAPIC one-shot, delivered pointer input, moved and resized the animated Clock over Terminal, closed the client and reached healthy S5. It captured widths 517, 313 and 477 during resize and recorded 149 input receipts (0.494 ms median, 2.153 ms P95, 2.519 ms P99, 3.842 ms max at the probe's delivery boundary). `record4` captured a shorter drag on the same qualified timer configuration; `record5/drag-resize.mp4` records both drag and resize from QMP scanout captures and ran with the coarse clock. The recording has observer overhead and is not an input-to-scanout measurement.

The ordinary opt-in build exercised Terminal, Files, Edit, dock and menu transitions in `apps`, and ordinary Clock close/relaunch in `bundled`. Calculator, System Preferences and Tasks Monitor attached and presented in `suite4` before the suite timed out. Melody Mina presented with Terminal and reached healthy S5 in `melody`. These launches do not establish an all-apps concurrent lifecycle pass.

The secondary smokes reached healthy S5 on PC BIOS KVM4 and Q35 OVMF KVM2 with VirtIO 2D, Limine, explicit periodic override, and coarse clock fallback. Limine and both secondary firmware profiles admitted TSC/one-shot in these runs; the periodic override retained TSC with periodic LAPIC. Active VMware SVGA and physical scanout were not exercised. The ledger keeps failed, coarse and incomplete attempts separate. The native probe's actual geometry and available paired timing are listed per run: a setup miss, missing case, or coarse clock is not credited as a qualified performance result.

The initial TSC-admitted native pair retained 48 unobstructed submissions per arm (median composition .783 → .496 ms; P99 1.889 → 1.337 ms). The pair later hit pointer staging errors. A later coarse pair reached all A–O probe case receipts, but its shutdown did not settle, and an audit found leftover fixture windows affecting late samples. In particular, its O interval was not a clean static desktop. Those attempts remain in the ledger and are not credited as matched matrix qualification. The hosted O observation and unchanged redraw scheduling do not substitute for a clean native idle measurement.

Host regression total: **1,011 distinct passing checks**, counting Display (124), Native UI with app support (297), IPC (203), GPU compositor library (14), VirtIO (36), media including VideoClock (64), fonts (15), health parser (3), and the debug kernel library with its fixture feature (255). Display's trace-on and trace-off repetition and the benchmark samples are separate. The release-mode kernel host test could not compile a fixture method gated on debug assertions. The correct debug fixture build passed; both freestanding release images built independently.

The final TSC pair (`m03g`/`m04g`) reached every probe case and verified fixture retirement, but both runs timed out during post-probe shutdown without an observed guest fault. With 48 submissions per arm, median composition fell **21.2% at 26.9% overlap (C)**, **54.3% fully covered (F)**, and **30.4–56.8% across three to ten stacked windows (G–I)**. The translucent overlay case M was **21.2% slower**. D snapped to full coverage and E reached 94.6%; neither qualifies the requested 50% or 75% point. Movement and resize have separate native input evidence rather than matched K/L timings. O finished its static probe interval; the pair does not establish healthy shutdown. The ledger records these boundaries alongside measured geometry and timing distributions.

### Media

The player binaries and clips were unchanged. The 320×240 at 24 FPS visible run reached 1,440 ordered submissions and healthy S5. The 640×360 at 30 FPS visible attempts reached 1,800 ordered submissions and freed all three leases. One reached healthy S5 but the wrapper incorrectly indexed a nonexistent health field; the original wrapper failure remains. The short moving run delivered all 120 frames, settled the three leases and reached healthy S5.

Pinned Terminal covered the 640×360 and 320×240 windows through their respective 1,800 and 1,440 frame sequences in `wide-covered3` and `long-covered3`. The covered RGB crops at the beginning and at EOF matched (620×340 and 300×220); uncovering changed every cropped pixel. Both players exited, reaped and freed all leases. Post-playback Terminal focus or shutdown automation failed in these attempts, so they do not count as healthy S5.

The repeated partial-coverage attempts actually captured approximately **75%, 50%, 24%, 0%, and 100% cover** on the wider crop and **78%, 51%, 24%, 0%, and 100%** on the smaller crop, including a repeat from full to half and back to full. These estimates compare each image to the pinned Terminal crop and exclude window edges; they are sampled geometry, not a time-weighted distribution. The 320×240 qualified TSC visible and fully covered runs accounted for 59.998 s and 59.993 s, respectively. Median Display composition in their bounded prefixes was .779 ms (324 visible samples) and .273 ms (165 covered samples). Those are separate stack states and diagnostic runs; they do not isolate the optimization or establish a matched decoder speedup. The covered prefix skipped two lower stack footprints per sampled commit. Frame accounting and decoder timings are separate from Display composition. There is no decoder CPU savings claim, optical presentation claim, or change to player clock and lease semantics.

In `wide-tasks4`, Tasks Monitor visibly covered most of the wider video while playback reached all 1,800 frames on qualified TSC. The post-EOF script timed out before it verified lease settlement or shutdown. This is an overlap and playback witness; the successful lease and exit evidence comes from separate runs.

### Decisions

| Decision | Result |
|---|---|
| Occlusion correctness | **PASS** for the stable-source three-way oracle and explicit geometry and fallback checks. |
| Transparency correctness | **PASS** for tested alpha content, corner edges, shadows, decoration, shell overlays and cursor. |
| Damage integration | **PASS** in the independent pixel oracle, with unchanged presentation batches and native exposure during drag/resize and video uncover. |
| Production compatibility | **PASS for exercised backend and release smokes**. Full simultaneous app/interaction coverage is tracked separately. |
| Performance improvement | **PASS for hosted render work** and lower median guest composition in several overlap cases. **Partial guest qualification**: translucent M regressed and exact overlap, input timing and healthy shutdown gates remain open. |
| Multimedia compatibility | **Partial qualification**: both formats progressed while visibly or fully covered; sampled partial coverage and Tasks Monitor overlap were witnessed. Some post-playback settlement and healthy covered shutdown gates remain open. |
| Production enablement | **Hold**. Keep 03 as the default and 04 opt-in while independent native and multimedia coverage remains incomplete. |
| DISPLAY-LATENCY-05 readiness | **Hold**. Retain 04 evidence and complete the open qualification gates before moving on. |

## Future work

Client partial damage needs toolkit and IPC changes for trustworthy bounds, generations, ordering and backing reuse. Visibility notifications need advisory IPC and toolkit policy. Animation throttling and changes to rendering while minimized would need app or toolkit opt-in and independent timing evidence; the existing Display visibility filter remains in place. Presentation feedback needs an explicit distinction between submit, transfer completion, scanout and buffer reuse. An experimental GPU compositor would require its own opacity, blend, damage, and fence proof.

Changed source: `services/sunlight-display/src/occlusion.rs`, `main.rs`, `latency.rs`, and `tests/occlusion_tests.rs`. Decoration and damage algorithms, kernel, scheduler, timer, IPC, SHM ownership, application policy, theme and GPU compositor are unchanged by 04. No commit or push.
