# SUNLIGHT-DISPLAY-LATENCY-03 — Damage-aware software composition

December 19, 2026. [Machine-readable results](sunlight-display-latency-03-results.json). Raw attempts, captures, binaries, build and test logs, and analysis are under `target/display-latency-03/`. Previous [01](sunlight-display-latency-01.md), [02](sunlight-display-latency-02.md), [02A](sunlight-display-latency-02a.md) and [02B](sunlight-display-latency-02b.md) reports and ledgers remain intact.

## Rendering contract before implementation

Display owns the software scene and its destination. The [02B audit and ten-workload baseline](sunlight-display-latency-02b.md) established that the eight-slot dirty list bounded transfer only. Every scene redraw reconstructed the whole desktop. The opaque fullscreen shell could replace the initial solid fill. Windows then painted in existing stack order: ambient halo and focus glow, rounded chrome and controls, then the client blit. The shell panel and authorized popup rectangles were copied again above normal windows. Notifications, snap outline, switcher, lock UI and the saved-under software cursor were painted last as applicable. Dock, wallpaper, desktop selection, clock and shell menus are part of the shell's fullscreen publication.

COMMIT_FRAME validates window ID and owning badge, samples a bounded preview, replies, and draws from the live mapping. Its reply is neither an immutable snapshot nor a reuse fence. Complete publication is the only general client contract. Overlay words describe authorized shell stacking geometry; they do not describe changed source pixels. Logical resize and generation replacement are separate: the old mapping is clipped to its validated readable extent until the event path replaces it and returns the new layout/capability. Display processes IPC serially; applications may still mutate shared bytes while it paints. Differential equality is defined for stable identical sources.

Normal drag/resize already recorded the old and new halo envelopes but discarded them in favor of full invalidation. The first publication, surface/scene reconfiguration, session/lock changes, workspace, notifications, switcher and several window state and stacking operations already request full redraw. Fullscreen shell commits, including menu dismissal, cover the whole desktop.

The persistent Display allocation is the same VirtIO backing attached to the scanout, and the kernel's synchronous graphics call issues both TRANSFER_TO_HOST_2D and RESOURCE_FLUSH for the requested region. A false result leaves presentation uncertain. Limine copies from a persistent Display allocation into the mapped framebuffer using the admitted XRGB8888 pitch; rows and columns outside a copy remain intact. VMware copies to VRAM, orders writes, then issues UPDATE; active SVGA is not part of the proven partial path. Neither software path assumes that a mode change preserves pixels. Hardware cursor movement is separate; the ordinary software cursor retains old covered pixels and can restore them before scene changes.

## Implementation

```mermaid
flowchart LR
    subgraph LB["02B"]
        C1["Legacy surface commit or scene change"] --> P1["Full scene into persistent backing"]
        C1 --> D1["Dirty transfer bounds"]
        P1 --> T1["Rectangular or full presentation"]
        D1 --> T1
    end
    subgraph DA["03"]
        C2["Commit, exposure, chrome, cursor or full invalidation"] --> P2["Pending bounded scene damage"]
        P2 --> D2["Take batch; choose disjoint regions or full screen"]
        D2 --> R2["Restore backdrop; replay layers in order"]
        R2 --> T2["Synchronous transfer of reconstructed damage"]
        T2 -->|uncertain| F2["Full transfer retry; retain full debt on failure"]
        F2 -->|next legitimate event| P2
    end
```

The collection holds 16 half-open rectangles. Each rectangle is 16 bytes; the collection is 272 bytes on x86_64, including count, flags and alignment. A detached composition batch is another 272 bytes on the stack; the cursor-only path uses a scratch list of the same size. Display retains the existing backing and cursor save area. No scene copy, buffer diff, new framebuffer, allocation, or retired-source list is introduced in the per-frame damage path. Existing preview work, notification/switcher drawing, and diagnostic log export keep their own allocation behavior.

Clipping uses widened signed endpoints before converting to desktop coordinates. Empty inputs disappear. Containment and duplicates collapse into one rectangle. Overlap merges transitively into a bounding union; adjacent rectangles merge only if they exactly tile a rectangle. This is conservative coverage: bounding union can enlarge a sparse overlap, but no two effective rectangles overlap, so an alpha operation cannot accumulate when a pixel is reconstructed. Iteration is deterministic for the same registration sequence. Overflow is an explicit full state. The A–J fixture needed a single effective rectangle per active workload; the randomized region stress exceeded 16 in 38 of 100 deliberately dense batches, and exceeded neither 32 nor 64. The 32/64 alternatives cost 528/1,040 bytes per collection. The current event loop handles one message at a time; the smaller list covers the observed ordinary events and pays for deliberately dense cases with full replay.

The composition batch is taken from state before painting. A separate backend uncertainty bit represents full transfer debt, and clears only on backend success. A failed partial list stops at the first rejected rectangle and retries a full transfer once. If that also fails, the next legitimate redraw or software cursor update follows the full recovery path. No periodic presentation retry or idle redraw loop is started. A mode, pitch, attachment, or session change uses the existing full invalidation path. A paused session and absent backing leave pending damage alone. The same Display thread handles scene mutation, composition, and transfer; new IPC requests queue. Client SHM writes can overlap the sampling of a covered region. Entire legacy client content is eligible to change on commit, and readers still check the live layout. Changes outside a client's declared publication or coherent comparisons between concurrent SHM writers require a later cooperative publication contract.

| Event | Registration and fallback |
|---|---|
| Ordinary commit | Entire readable, visible client area after the existing acknowledgement. Shaded, hidden, off-screen or other-workspace content does not trigger new scene work. Independent queued damage still drains. No pixel-change inference. |
| First present, creation, remap | Unpublished window is ineligible to paint. First publication forces full; surface replacement queues full after atomically installing the new mapping/layout on the Display thread. No earlier capability retirement or new generation fence. |
| Ordinary move and resize | Old and new clipped chrome, halo/glow and title/controls footprints. Damage follows the existing drag state, including snap preview changes and restoration of a previously snapped window. Current SHM storage and destination clip are independent. |
| Window removal, stacking, focus, minimize/restore, maximize, title/configuration | Conservative full invalidation on lifecycle and management paths where stack, focus, panel policy or visibility can change together. Individual hover/press and overlay-decor visibility changes use bounded damage. Hover/press invalidates controls under the pointer in every visible layer so a translucent cover cannot retain stale chrome. |
| Shell wallpaper, panel/clock, dock, launcher, menus, tooltips, selection | Full shell publication stays full, even when the actual change is small. Authorized overlay bounds still control which shell pixels are stacked above normal windows. An unrelated client commit intersects the panel and those overlays with its scene clip. |
| Notifications/switcher, workspace, lock, mode/session transitions | Existing global invalidations remain. While Display notifications, the switcher or the lock UI are active, conservatively reconstruct the whole scene. |
| Cursor | Ordinary software movement retains the existing saved-under fast path when no scene damage is pending. Scene replay restores saved-under before intersection, then refreshes the affected cursor once after all clips. Cursor moves/shape changes include old/new footprints. Hardware cursor behavior is unchanged. |

Each rectangle starts from the solid desktop color or the existing validated opaque fullscreen shell optimization. The compositor walks the visible stack in the same order, clips halo loops to the intersection, uses the existing shadow masks and rounded spans, and uses a rebased Canvas for chrome/glyph/control writes. Exact title glyph bounds include titles that extend past the chrome. The client intersection adjusts its source offset before reading padded SHM. The panel/overlay reblit and snap outline retain their established order. Outside the damage, the backing and visible destination remain valid. There is no occlusion culling.

Limine copies the selected rows and columns with its admitted pitch. VirtIO uses one TRANSFER_TO_HOST_2D and one RESOURCE_FLUSH per effective rectangle, with the existing byte offset and dimensions. A successful partial Syscall return establishes backend command completion, not physical presentation. The existing VMware backend uses full scene and full UPDATE fallback. No experimental GPU path was changed. Fallback activates at 60% of the desktop, inside the crossover seen on the host: at 50% the tested clipped stack saved 21.1% median, at 60% 5.8%, at 70% 3.2%, and a full-size clip and the full paint were within 0.1% (48 samples per arm). This policy favors full replay when marginal paint savings can be consumed by extra rectangle traversals and GPU commands; it is not a backend-independent optimum. Nearby non-tiling rectangles are not merged just to save commands. The ledger includes observed command attempts and their timing by transfer count where the diagnostic rows join; no matched guest command-cost crossover was isolated.

## Correctness and regression

The bounded coverage oracle performed 6,400 randomized insertions per capacity (19,200 total). It compared required pixels against an independent boolean mask at every insertion and asserted no duplicate effective coverage; extreme signed origins and unsigned extents are covered. The mixed scene oracle performed 1,200 deterministic steps on three odd resolutions plus 1,200 on tiled photographic input. Both tested the complete independent full composition and the Limine-style destination after every step, with padded rows and guard words before and after the visible destination. Stable test backing, overlapping alpha windows, shadow overlap, right/bottom clipping, small and odd dimensions, moves and resizes, focus via stack changes, minimize/restore, creation/removal, popup open/close, cursor and press changes, overflow, and full fallback all matched exactly. The actual failed partial transfer is modeled with an injected command rejection and verifies partial-to-full retry ordering. This tests the recovery policy without claiming a native device fault.

The signed-clip contract initially returned one nonzero dimension for an empty rectangle. The existing focused test caught it; empty clips are canonical again. The first region stress did not reach overflow and its benchmark assertion failed with `[0,0,0]`; the denser fixture reaches and verifies capacity fallback. The first mixed fixture build also caught incorrect test-only types. Failed logs are retained alongside the final green runs. Ordinary and diagnostic releases built and were packed independently. Relevant checks include native UI, Display window/raster paths, IPC, VirtIO, kernel regressions, font, renderer, guest health and media including VideoClock. The results ledger preserves counts per suite, with trace-on/off and benchmark runs separate from unique test totals.

## Ten paired workloads

Hosted 1280×800 fixture identical to 02B's geometry and source patterns, with the existing decoration optimization in both arms; 64 alternating samples per arm with warm identical sources. Both arms start from the same prior scene and use independent full-scene verification. The full arm uses 02B's original transfer area (chrome for commits, full for geometry); the damage arm uses the new effective rectangles. Figures below are the final trace-off measurements; the ledger contains all median/P95/P99/max and sample counts, trace-on work, observer rounds, and original 02B values. A has no submission and no samples because the idle window requests no redraw.

| Case | Changed source / desktop | Candidate composition pixels | Full → damage median compose ms | Time reduction | Full → damage transferred pixels |
|---|---:|---:|---:|---:|---:|
| B One pixel | 1 / 1 | 188,160 | 1.580 → .444 | 71.9% | 202,982 → 188,160 |
| C Text | 145 / 145 | 188,160 | 1.637 → .462 | 71.8% | 202,982 → 188,160 |
| D Clock hand | 483 / 483 | 188,160 | 1.597 → .474 | 70.3% | 202,982 → 188,160 |
| E Stamp | 1,024 / 1,024 | 188,160 | 1.564 → .439 | 71.9% | 202,982 → 188,160 |
| F 320×240 | 76,800 / 76,760 | 76,800 | 1.197 → .195 | 83.7% | 87,906 → 76,800 |
| G 640×360 | 230,400 / 230,360 | 230,400 | 1.725 → .503 | 70.8% | 252,306 → 230,400 |
| H Move | 0 / 140,682 | 314,145 | 1.641 → 1.330 | 19.0% | 1,024,000 → 314,145 |
| I Resize | n/a / 54,480 | 298,035 | 2.122 → 1.821 | 14.2% | 1,024,000 → 298,035 |
| J Covered edit | 1 / 0 | 188,160 | 1.981 → 1.000 | 49.5% | 202,982 → 188,160 |

The full arm reconstructed 1,024,000 desktop pixels. B–G and J removed 77.5–92.5% of this area; H/I removed 69.3/70.9%. Composition area is not layer work: counted client visits fell 63.3–86.0% in B–G (68.95% in B–E), 58.6/58.2% in H/I, and 65.6% in J. H/I still paint all of the moving window, including its shadow. J must sample the covering layer, even when the final pixel does not change. B–G shadow blends fell to 12 per repaint in the matched test because the rect intersects only the small lower inner fringe of the effect; H/I retain all original shadow blending. Decoration stores include the body reconstruction and are not unique pixels or glyph work. These distinctions explain missed 70% work and 50% time targets. This stage does not give clients a dirty pixel or skip a fully covered publication.

The trace-on/off host pairs put the timer at the same composition boundary. With instrumentation, typical localized reductions were still large, but absolute timing and tails varied. The guest observer attempts admitted different clock sources, so no precise guest observer tax is established by that pair. Per-application submission, interval and command distributions in the ledger are separate from the host paint measurements. Guest raw input events and resize receipts demonstrate delivery and continued progress, without an input-to-scanout latency join. Host timings are a composition CPU proxy; this milestone did not measure Display RSS high-water, guest scheduler CPU accounting or physical presentation intervals.

## Native desktop and multimedia

The primary final trace used PC BIOS, KVM2, VirtIO 2D at 1280×800, qualified TSC and LAPIC one-shot. It moved and continuously resized Clock over Terminal, then closed and settled it with healthy S5. The capture follows three distinct resize widths (517/313/477 pixels), and the exposed wallpaper and chrome were visually inspected against 02B. `visual-pair.png` holds both generations; `final/primary/drag-resize.mp4` is a recording assembled from ordered QMP scanout captures, with raw frames and input receipts retained. It is a review artifact with capture overhead. Ordinary Clock title-bar close/relaunch, Tasks overlap and minimize/restore have separate runs. 1 and 30 Hz cadence runs which admitted a coarse clock are functional cadence tests only; the primary 60 Hz run used the qualified path.

The final 1 and 30 Hz cases also passed on qualified TSC/one-shot (`final/onehz2`, `final/thirtyhz`). The wallpaper patch (720,695)–(835,745) differed at all 5,750 pixels while covered, and at zero pixels after drag and close. The 60 Hz recording run reported 1,004 callbacks, 1,032 rendered frames and 1,084 skipped intervals under capture and input load. Its 149 client input observations had .550 ms median, 5.414 ms P95, 5.857 ms P99 and 6.961 ms max; these are the probe's delivery receipts. This run's submission tails rose during the recorded workload. It is not a matched capture-free latency comparison.

`final/apps5` used the ordinary image. It captured Terminal command text and a 180-pixel blink change restricted to the cursor, dock launch of Files above Terminal, and native Sunlight Edit launch, close and reap. It also captured opening and dismissal of the launcher and Start Menu and completed healthy S5. A prior dock click at the Writer icon launched Writer; it was not counted as Edit. The ordinary bundled Clock closed and relaunched under the existing policy, separately from the diagnostic Clock. `final/states` and `final/tasks` passed healthy S5 with state transitions and concurrent window progress.

| Secondary smoke | Attempt | Actual clock |
|---|---|---|
| PC BIOS KVM4, VirtIO 2D | final/four2 | ticks, periodic fallback |
| Q35 OVMF KVM2, VirtIO 2D | final/efi2 | ticks, periodic fallback |
| PC BIOS KVM2, Limine | final/limine3 and final/limine2 | TSC, one-shot |
| PC BIOS KVM2, VirtIO 2D periodic override | final/periodic2 | ticks, explicit periodic override |
| PC BIOS KVM2, VirtIO 2D coarse | final/coarse3 and final/coarse2 | ticks, periodic fallback |

All five smoke configurations completed healthy S5. The earlier ordinary-image diagnostic registration failures and missing-probe setups remain failed attempts. Coarse secondary runs qualify desktop and backend compatibility, without attributing differences to CPU topology or timer mode.

The unchanged player reached EOF with 120 and 150 frames for the short clips, 1,440 for 320×240 at 24 FPS, and 1,800 for 640×360 at 30 FPS. The qualified candidate image finished wide in 59.999760 s by TSC accounting (02B: 59.999296 s), preserving order and zero missing/duplicate frames. Its median/P95 client submit was .783/3.664 ms, against 02B's 3.601/6.266 ms; the observed Display prefix median was 1.226 ms for composition and .271 ms for transfer. The final instrumented wide image repeated 1,800 ordered submissions with coarse clock admission, excluded from the high-resolution Display comparison. Qualifying and coarse runs retain independent clock, exit/reap and three-free-lease receipts; presentation-command telemetry is a bounded prefix and never represents optical scanout. Missed schedule intervals, frame intervals and cleanup records are in the ledger. The player and timing code were left unchanged.

`final/main5-overlap2` completed playback while the video window moved to straddle Terminal and wallpaper. QMP snapshots capture distinct video frames and positions during the held drag. It submitted all 120 frames, freed all three frame leases, balanced 3,797 allocations/frees, and exited, reaped and completed healthy S5. The first overlap run located the wrong grab point and a later attempt reached EOF and cleanup but failed the harness refocus. They remain separate failures. The sustained clips used stationary window stacks; moving-playback settlement is a five-second result.

The following are separate evidence boundaries: diagnostics that require a registration on the ordinary image can fail before a Clock repaint; coarse admission excludes high-resolution comparisons; an interactive harness that fails to detect a title or deliver a launcher gesture is incomplete. All are retained. The historical external Close limitation of the 02B diagnostic clock and the unrelated [kernel stability incidents](sunlight-kernel-stability-03.md) remain historical, with no new kernel changes. Active SVGA, physical output and TCG performance were not qualified.

## Decisions and scope

| Decision | Result |
|---|---|
| Damage-region correctness | **PASS**, 19,200 checked randomized insertions. |
| Production composition correctness | **PASS** for equivalent stable inputs, 2,400 mixed steps with zero pixel mismatches. |
| Native desktop compatibility | **PASS**, primary rates, interaction/lifecycle, Files/Edit and five secondary smokes. |
| Performance improvement | **PASS with missed targets**, 70–84% median composition reduction for B–G; smaller gains for H/I/J and incomplete guest observer matching. |
| Multimedia compatibility | **PASS**, both durations/sizes and a short moving overlap with full settlement. |
| Production enablement readiness | **READY for the qualified software paths**, using conservative fallback elsewhere. |
| DISPLAY-LATENCY-04 occlusion readiness | **READY for isolated implementation and qualification** against the full-reference and alpha/exposure tests. |
| Future client-side damage protocol | **DESIGN ONLY** until trustworthy rectangles, publication generations and explicit SHM reuse/lifetime semantics are defined. |

992 distinct host checks passed, including the photo checks, health tests and media integration suites. The ledger also retains repeated instrumentation runs and benchmark samples. Diagnostic row storage grows by 163,840 bytes; the release without diagnostics only incurs the fixed damage metadata.

Changed for this milestone: `services/sunlight-display/src/main.rs`, `dirty.rs`, `decoration.rs`, `latency.rs`, and `tests/damage_tests.rs`; `sun-font/src/lib.rs` adds the read-only glyph extent helper used by Display, with no changes to drawing or application call paths. This report and its result ledger record the test outcomes. No kernel, scheduler, timer, wire protocol, acknowledgement, app migration, theme, VirGL or occlusion changes. No commit or push.
