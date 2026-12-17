# SUNLIGHT-GPU-COMP-04B — fixed window overlap

## Preflight

[COMP-04A](sunlight-gpu-comp-04a.md) qualified five standalone lifecycles per
firmware and 333 host tests. Reuse its fixed.iso and exact cursor matcher.
Calculator (340×350, CompactCloseMinimize) is a separate native software app.

The Ring 3 service serializes VirGL draw, fenced readback and matching
ACQUIRE. Display's cube::Demo::poll copies the completed staging image
to its own 320×320 window front, marks decoration bounds and calls
redraw_scene. No direct scanout update. The vector is painted back to
front; raise_window_by_id reinserts below OnTop and focus follows the
eligible top window. composite_window validates SurfaceLayout, clips the
unsigned destination at right/bottom and reads rows using independent
strides. Panel/overlays and software cursor follow windows. Dirty regions
select present_rect or full presentation, not which windows to composite.
Cursor-only movement restores saved pixels; chrome damage includes both
cursor positions. Full coverage by another window is not a poll stop condition.

## Investigation and changes

2026-12-16, KVM, 2 vCPUs, 4096 MiB, diskless virtio-vga-gl, EGL headless
on renderD128, 1280×800 raw RFB. SeaBIOS PC uses xHCI/USB mouse, Q35 OVMF
uses fresh pflash variables and PS/2. Both use QMP relative motion, HMP
button edges, Meta+K search, Calculator and Ctrl+Alt+G. Coordinates here
are half-open. Cube (480,240)-(802,585), client (481,264)-(801,584).
Compact chrome adds one pixel each side and below, 24 above.

Initial probes in target/comp04b/baseline/{bios,ovmf}: Calculator
(526,81)-(868,456), zero changed foreground pixels of 128250 from
cpu1 to cpu5. Exposed strip (481,456)-(801,584) changed by 16241/14852
pixels respectively. Drag to (467,225) covered even the cube frame;
drag vs full2 changed zero Calculator pixels. Closing Calculator exposed
5547/15523 red pixels and >6500 purple each (motion3). Probe totals
1462/1796 delivered; interactive probes ended after cube close, no S5
claim. See baseline.json, command.json, serial.log, gpu.trace and unmodified
PNGs. SeaBIOS closed0 caught a pre-wallpaper frame: the gate takes a
separate desktop reference after moving the exact pointer.

No production defect demonstrated. Added only Display host tests, the
overlap driver and visual negatives. The existing COMP-04A fix remains.
No new protocol, fallback, permission, optimization, timeout increase,
per-frame guest allocation or change to the desktop, service or kernel.

## Evidence rules

tools/test_gpu_cube_overlap.py checks Display geometry against RFB, finds
the compact title highlight and checks side and bottom borders where visible.
The ±6 origin search accounts for two ±3 pointer endpoints; comparisons
use measured origins, not predicted coordinates. Every launch uses the
original cyan-to-red and purple checks. During partial exposure, clear
pixels must exceed 2000 in both images; a visible face must exceed 4000
and one cyan/red/purple count must change by >2500, more than two cursor
footprints. The pointer must remain exactly detectable and stationary.
At least three comparisons and twelve additional trace fences per watch;
independent ordered 320×320 allocation, submit, transfer, fence, teardown,
2D transfer and flush per reported frame. Counts are observation intervals,
not precise submission timestamps. Rendered and presented must agree.

The exposed interior is checked against the cube palette, omitting rounded
edges, the pointer and the higher window. Exact temporal checks protect
Calculator including chrome, minus the higher cube or only intersections
of the animated client with rounded 10×10 corner squares. No channel or
pixel-difference tolerance. Full coverage requires geometric containment
by the opaque Calculator client, stable full window and continued fences.
Client templates check movement and focus return. Desktop comparison
covers y=[50,736), excluding current windows and reference/current cursor
footprints; the live panel clock and dock are not static wallpaper.
Cursor traversal uses the unchanged opaque-sprite matcher, plus restored
title and client checks. See checks.jsonl for measured regions, exclusions,
differences, targets, pointers and counts. A capture is a sample, not a
proof about every intervening scanout.

Clicking exposed GPU content raises it; clicking exposed Calculator chrome
raises it back. Drag from title bars away from snap triggers. Display
clamps x to zero and y to the reserved 50 pixels, but permits positive
overflow right and bottom. Targets (-24,210), (350,24), (1060,210),
(1060,560), (880,560) and center exercise both clamps, right, corner,
bottom and return. No negative client origin exists at runtime. Client
source starts at (0,0); right/bottom reduce dimensions. Host tests cover
signed damage intersections, empty and one-pixel cases, padded source
and destination strides, untouched guards, clipped cursor save/restore
and overlapping front buffers through production helpers. No runtime
negative-origin or resize claim.

## Attempts before the final sequence

All paths relative to target/comp04b. Diagnostic runs were fresh OVMF guests.
Failed probes do not qualify unfinished stages.

- diagnostics/1: first matching title was the underlying Calculator;
  search around the requested position and validate dimensions.
- diagnostics/2: comparing focused and inactive Calculator clients
  changed 11648 pixels. Compare each stable state separately, then check
  return to the original focused template and measured overlap change.
- diagnostics/3: Ctrl+Alt+G cannot create with Calculator focused
  (Display requires an existing demo or no focused app). Minimize via
  native chrome, reopen, restore Calculator from its pinned dock slot.
- diagnostics/4: eight pixels at the second window's rounded bottom left
  showed the changing cube through the cutout. Reposition the second
  Calculator by drag. No opaque foreground overwrite.
- qualification/ovmf/run-01: one pixel at relative (341,370) likewise
  outside the painted rounded border. Account for intersecting rounded
  corners only; the full-coverage comparison still checks all 128250 pixels.
- qualification/bios/run-01: last dock icon activated sunlight-display
  (id 6) instead of Calculator. Use the center pinned icon.

- Both run-02 PASS (2244/2299 frames). OVMF run-03 PASS (2336).
  SeaBIOS run-03 failed left placement: repeated (130,222), overshoot to
  (82,222), return to (106,222) left the clamped window at x=24.
  Suppress duplicate commands on stale pointer samples within the original
  200 ms movement interval. Keep exact matcher and bounds.
- OVMF run-04 PASS (2368). OVMF run-05 FAIL after G during concurrent
  qualification: session poll miss, frame failed, automatic close after
  1071 presented, 1072 traced cube contexts. Last submission, readback,
  fence and context destruction are present. Stream::frame requires both
  matching Submitted and FRAME_READY; the logs cannot identify which
  check failed or establish contention as the cause. This is an unresolved
  delivery failure, not evidence of bleed or the COMP-02 pre-kernel timeout.
  Repeat OVMF alone with the same ISO, driver and deadlines.

## COMP-04B PASS — final consecutive runs

Every row passes A–H, three distinct cube IDs, both close orders, desktop
return and observed S5. Paths qualification/{bios,ovmf}/run-NN/.

| Firmware | Run | Presented | Initial partial fences | Full fences |
|---|---|---:|---:|---:|
| SeaBIOS | 04 | 2372 | 12 | 12 |
| SeaBIOS | 05 | 2334 | 12 | 12 |
| SeaBIOS | 06 | 2248 | 13 | 13 |
| Q35 OVMF | 06 | 2306 | 12 | 13 |
| Q35 OVMF | 07 | 2332 | 13 | 13 |
| Q35 OVMF | 08 | 2269 | 13 | 13 |

13861 frames overall. Zero differences across 521 protected comparisons
(63440654 pixel samples), 132 desktop comparisons (96154239), and 356
chrome comparisons (2596920). Full coverage continued rendering and moving
Calculator below restored visible animation. Existing whole-scene CPU work
continues even for small damage; tracing confirms 2D presentation, not
exclusive partial flushes or a performance gain. Geometry can already
request full presentation. No unconditional full repaint added.

Separate lifecycle/{bios,ovmf}: PASS 136+112 and 136+119 frames, both S5.
Separate service/{bios,ovmf}: PASS isolation, cancellation, cleanup,
restart and stale epoch rejection before rendering. regression/: Display
109 (2+107 including three new), IPC 188, VirtIO 33, visual 6, overlap 6:
342 passed, none skipped. summary.json indexes attempts; result.json,
checks.jsonl, observations.jsonl, pointer.jsonl, command.json, serial.log,
qemu.log, gpu.trace and original PNGs are per-run where reached.

Proceed to COMP-04C design with this fixed-size gate. Track the run-05
failure separately; concurrent stress reliability, live resize, active
restart, physical hardware and GPU-only presentation remain unqualified.

## Reproduction

From repository root, fresh output directories, COMP-04A fixed.iso or
rebuild per COMP-04A with gpu-comp-test. Run the overlap pair three times
with distinct destinations. The exploratory probe was interactive; use
the complete driver for repeatable coverage.

```sh
cargo test --locked --target x86_64-unknown-linux-gnu -p sunlight-display -p sunlight-ipc -p sunlight-virtio --lib --bins --quiet
python3 tools/test_gpu_cube_visual.py -v
python3 tools/test_gpu_cube_overlap_visual.py -v
for mode in bios ovmf; do
    flags=()
    if [[ $mode == ovmf ]]; then flags+=(--ovmf); fi
    for run in 01 02 03; do
        python3 -u tools/test_gpu_cube_overlap.py target/comp04a/fixed.iso target/recheck/$mode/run-$run "${flags[@]}"
    done
    python3 tools/test_gpu_cube.py target/comp04a/fixed.iso target/recheck/lifecycle/$mode "${flags[@]}"
    python3 tools/test_gpu_comp.py target/comp04a/fixed.iso target/recheck/service/$mode "${flags[@]}"
done
```
