# SUNLIGHT-DISPLAY-LATENCY-05 — explicit client damage

The baseline is [03](sunlight-display-latency-03.md) software damage replay. [04](sunlight-display-latency-04.md), [04A](sunlight-display-latency-04a.md) and [04B](sunlight-display-latency-04b.md) keep their own occlusion gates; forced/adaptive remain optional. The [06B](sunlight-time-hr-06b.md) early reply, timer admission, launch faults and teardown evidence are separate. Prior JSON ledgers and long playback captures remain in place.

## Drawing through presentation

1. Invalidation means the app knows some content is obsolete. The existing App loop uses redraw decisions, not retained widget invalidation. Manual Window clients can accumulate rectangles without waking Display, scheduling a repaint or polling. No production app has opted in.
2. Repaint means pixels the application draws. Canvas in sunlight-ui/paint.rs exposes raw pixels as well as clipped primitives. Primitive bounds alone cannot observe arbitrary writes or infer erasure, text overhang, filters or antialiasing. Explicit invalidation avoids per-operation tracking. Repainting everything is legal if pixels outside the declared area are identical.
3. Publication covers every changed pixel since the last accepted publication on this generation. Local rectangles use [x,x+w) × [y,y+h), in pixels. Include both old and new ink, including fringes. Window::canvas uses hidden storage when two complete frames fit, otherwise the mapped front. Legacy commit copies the whole hidden frame. V1 copies only clipped rows, or one contiguous full frame. An empty set sends nothing. On create and successful resize mapping, paint **all** pixels before publishing. First nonempty publication is forced full; Display rejects partial before V1 initialization. Legacy publication also makes the UI require a fresh full V1 baseline. A failed V1 reply retains a full retry. Poll for a new mapping and repaint after a generation change.
4. Display owns composition damage. Validate badge, window, generation, layout and the entire request before preview or reply. First visibility uses the existing full scene. Subsequent updates use window_content_rect, including chrome offsets and fullscreen/maximized placement, and existing screen clipping. Geometry uncertainty escalates to full; lock and desktop paths retain conservative handling. Minimized, rolled-up and inactive workspace content is retained in SHM; exposure uses current pixels. Moving/resizing damages old and new bounds independently. Partial commits do not enlarge damage to include chrome or shadows. The ordinary clipped painter still handles rounded edges, stacking and materials.
5. Graphics damage comes from the existing 16-entry DirtyList and 03 policy. Regions can merge or promote to full for coverage, invalid state or failed transfer. The persistent back buffer outside those regions remains valid after a successful baseline. Existing cursor/overlay repair and backend transfer policy still apply. Pixel visits, requested transfer area, and scanout are different quantities.

## ABI and bounded storage

IpcMsg has eight slots but raw_syscall_ipc carries **four** data registers. CREATE_WINDOW flags bit 63 offers V1; supporting non-desktop Display echoes bit 63 of stride (low 32 bits remain bytes). Old Display ignores this flag and returns ordinary stride; new UI then uses COMMIT_FRAME. No probe round trip. Unoffered requests receive the original reply. Legacy COMMIT_FRAME and overview overlay encoding are unchanged.

COMMIT_DAMAGE_V1 (0xA123) uses window ID and generation followed by zero (explicit full), one or two packed rectangles, unsigned 16-bit x,y,width,height from least significant field. The 8192 surface limit fits. Payload 16/24/32 bytes excluding fixed IPC envelope; legacy UI commit uses four transported words. Reject incorrect counts, capabilities, empty or out-of-range wire geometry, and stale generations. Success echoes generation with REPLY. Decode all before changing state. The first prototype incorrectly used a fifth register; primary/serial.log preserves the native negotiation failure. The replacement fits the register path.

DamageRegion uses two 16-byte Rect values, a count and full flag (36 bytes with alignment), no heap. Widened edge arithmetic clips signed input; touching, overlapping and contained rectangles collapse to bounding boxes. A third disjoint rectangle or unrepresentable union promotes to full. Window adds two booleans beside the region and Display one initialization flag. No extra SHM, per-pixel production comparison, per-frame region allocation or timer. Existing preview allocation and bounded sampling remain.

```rust
window.canvas().fill_rect(surface, background);
window.invalidate_all();
assert!(window.present_pending());
// After drawing the next state:
window.invalidate_rect(old_ink);
window.invalidate_rect(new_ink);
if !window.present_pending() {
    // Retry a complete valid frame after handling any resize.
}
```

Alternatively build a sunlight_ui::damage::DamageRegion with insert and union, then call window.present_damage(&region). Invalidations accumulate until publication; they do not clip drawing. Full is a distinct sentinel with no rectangle entries.

## Synchronization

Display samples the preview before replying. Acknowledgement is acceptance only. Window SHM can change during composition, including during unrelated desktop repair. There is no immutable snapshot, exclusive reuse fence, atomic frame or optical completion guarantee. Each writer must publish every write after finishing it; transient writes outside the final difference also require repair if visible to Display. Do not depend on concurrent unsynchronized writers producing a coherent image. The single dispatch loop registers and processes accepted damage before dequeuing the next request. Pending desktop rectangles union, never replace earlier work. A later complete publication repairs uncertain delivery. Unpublished writes or a client that omits damage cannot be repaired by this contract.

Replacement installs the new mapping, resets initialization, increments generation and releases the server's old mapping; the client retains its map until adoption. No pending rectangle owns a source pointer. Close removes the window and redraws the scene. A queued stale V1 request cannot initialize a replacement. Legacy acknowledgements still do not authenticate publication. Stable-source differential results cannot prove tear freedom.

## Qualification and limits

Raw evidence: target/display-latency-05/. Ordinary and diagnostic release builds finished (ordinary2.log, kernel2.log); all2.log contains 749 passing checks and six ignored, including Display, UI app, IPC, font, GPU compositor, VirtIO and media/VideoClock. No separate SDK suite identified. The three-way oracle runs 4,000 operations, delaying four of each 32 for accumulation, with 3,500 complete visible desktop comparisons and padding checks. Independent back/front destinations share stable sources with the full painter. The initial step 22 failure reproduced in the full-commit arm: the fixture omitted full activation damage. The corrected fixture includes it. Resize models metadata replacement, not actual remapping. Stale generation rejection and full retry are modeled, not transport fault injection.

Primary6: PC BIOS KVM2, 1280×800 VirtIO 2D, qualified TSC/LAPIC one-shot. Each case uses the same drawing sequence on 480×300, legacy then V1, 32 frames per arm except D (two one-second sleeps) and L (static half-second per arm). 644 measured calls plus 24 full baselines. One RPC per update. Client pixel differences are diagnostic-only, outside paint and submission timers. Matched changed counts do not establish source byte identity. The ledger reports median, nearest-rank P95/P99, maximum and n. Repaint bounds are conservative, not store counts. Submission includes copying and waiting; handling ends before reply. No isolated copy timing or input-latency distribution. Measurements are one ordered trial, not causal estimates of protocol overhead.

| Case | V1 median transfer pixels | Legacy compose µs | V1 compose µs |
|---|---:|---:|---:|
| A pixel | 1 | 616.0 | 102.2 |
| B cursor | 128 | 631.5 | 109.7 |
| C label | 6400 | 649.1 | 136.2 |
| D digital | 6400 | 1082.4 | 140.2 |
| E hand | 34225 | 616.8 | 261.2 |
| F progress | 60 | 625.1 | 111.1 |
| G visualizer | 36000 | 636.3 | 228.8 |
| H sprite | 720 | 619.9 | 112.8 |
| I disjoint | 1924 | 622.4 | 214.1 |
| J scroll | 80000 | 619.5 | 484.3 |
| K full fill | 144000 | 741.4 | 839.5 |

Legacy median transfer was 144,000 pixels throughout. A–D, F, H and I reduced area by over 90%. A–D, F and H cut median composition time by over 70%. K missed the 5% goal (+13.2% composition, +38.6% submission); preserve legacy full video. L had no subsequent publications or polling. E clears a conservative square covering both antialiased positions. K is a synthetic complete fill. No application rendering savings inferred.

Visual3 recorded two launches alongside legacy Terminal with close acknowledgements, SHM release, idle endpoint destruction, exit zero, reaping and S5. See visual3/capture0-10.png, visual3/probe.mp4 (24 QMP samples encoded at 5 fps), closed.png and health.json. KVM4, Q35 OVMF, Limine, periodic and coarse passed functional smokes. KVM4 and primary5 admitted coarse timing. Main and wide visual runs used the unchanged native_timed player, movement, 120/150 ordered frame pairs at nominal 320×240/24 and 640×360/30, EOF, three free leases, reap, matched health and S5. Previous 60-second evidence remains historical. Future localized candidates include controls, progress, volume, subtitles and auto-hide on paused video.

Retain all attempts. Initial negotiation exceeded the ABI; primary2 packaged a stale ELF. Primary3 and visual lacked owner close grace. Primary4 missed S5 and visual2 missed a relative exec spelling; the corrected harness waits for export and terminal focus. No production lifecycle changes. Native in-flight close, live resize/remap, concurrent write recovery, exact input timing and old-server execution remain open.

## Decisions

1. client api: PASS manual Window.
2. ipc: PASS legacy on current Display; old server fallback source-reviewed.
3. publication: PASS stable inputs; live concurrent writes and replacement not qualified.
4. display: PASS damage-only.
5. native rendering: PARTIAL functional captures, no native pixel oracle.
6. performance: PARTIAL localized work reduced, full overhead target missed.
7. production api: Available opt-in; restricted qualification.
8. application migration: HOLD.
9. time hr 06b: HOLD input and lifecycle coverage incomplete.
10. media 04c: HOLD pending full-frame overhead review.
