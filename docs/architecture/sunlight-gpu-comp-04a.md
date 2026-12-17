# SUNLIGHT-GPU-COMP-04A — OVMF lifecycle stabilization

PASS, 2026-12-16. Qualify the fixed cube from login through two animated
windows, keyboard and pointer closes, and S5. Base: 4c3440bfa. Evidence
below is relative to target/comp04a/ unless otherwise indicated.

## Before the fix

[COMP-03](sunlight-gpu-comp-03.md) was PARTIAL: SeaBIOS passed with 218
frames; both Q35 OVMF attempts showed motion but lost pointer detection
before the second close. Both service gates passed. The separate COMP-02
73-byte pre-kernel timeout remains unexplained and preserved.

Unmodified tools/test_gpu_cube.py and target/comp03.iso, one fresh VM each:

| Baseline | Result | Last evidence |
|---|---|---|
| baseline/bios | FAIL | 147 frames, first close, reopen, split sprite before click; no second close/S5 |
| baseline/ovmf | PASS | 121 + 83 frames, both closes and S5 under the original gate |

Both reached login, F2, Display scanout, service restart, the centered cube
and visible motion. The old gate sampled motion only on the first launch.
The fresh reproduction crossed firmware paths. No fresh OVMF failure was
needed to inspect the two original failures directly.

## Root cause: guest Display damage

The diskless KVM runs use 2 vCPUs, 4096 MiB, virtio-vga-gl, EGL headless
on /dev/dri/renderD128 and raw RFB captures. SeaBIOS uses the default PC
machine plus xHCI/USB mouse; Q35 uses optical boot and fresh OVMF pflash
variables, PS/2 without that USB mouse. QMP relative motion and HMP
movement/button commands exercise the guest input path. Both report
1280×800 and deliver unscaled 1280×800 images. The initial pointer moves
from (640,400) to (664,424), consistent with Display's 24 px motion cap.
The closed-loop approach then reaches (787,280) and (788,256).

Display composites the 32×32 pointer.tga at hotspot (3,2) into the desktop
back buffer. Guest.locate_pointer checks every visible opaque sample.
Compare target/comp03-cube-{ovmf,ovmf2}/pointer-failure.png and
baseline/bios/pointer-failure.png against the asset and adjacent gpu.trace:

- The partial arrow at (788,256) matches 202/202 opaque samples at x < 802,
  but 0/13 beyond that boundary. All 8 exterior opaque samples of the
  **previous** arrow at (787,280) remain. The detector correctly rejected it.
- Entering Close switches from move_software_cursor to a scene redraw.
  Only the padded control (777,241,22,22) was marked for presentation.
  redraw_scene draws the whole pointer but present_dirty_regions flushes
  only marked areas. Subsequent cube updates at (480,240,322,345) repair
  pixels through x=801 only. The sprite straddles this edge.
- A later full refresh can repair the split. The passing OVMF baseline
  shows a full flush between hover and the next small cursor update. The
  ordering relative to RFB sampling explains timing sensitivity; the
  specific source of each incidental refresh was not traced.

## Changes and evidence

services/sunlight-display/src/main.rs marks the saved clipped rectangle
and the new hotspot-adjusted rectangle alongside chrome damage for a
software cursor. A unit test checks both tails beyond the window. All ten
corrected traces show (777,241,40,69), covering both. Each pointer.jsonl
tracks movement; hover.png shows the intact pointer at (788,254), within
the existing ±3 px tolerance of (788,252), before the physical button edges.

tools/test_gpu_cube.py now waits for registration, software cursor mode,
wallpaper and a visible desktop. It derives the client and button from
Display geometry, rejecting RFB mismatch. Fixed capture delays became
bounded polling (6.4 s per stage, one transform cycle in cube.rs, subject
to the existing socket timeout). Existing login, open, close, S5 and
five-attempt pointer limits were not increased. The exact matcher is unchanged.
tools/test_gpu_cube_visual.py tests clipping, split and missing pointers,
timeout diagnostics, unrelated colors, geometry and a moving pointer over
static content. This report is the fourth changed file.

Ctrl+Alt+G creates a Display-owned compact window. Its Stream binds the
independent Ring 3 sunlight-gpu-comp service, submits the transform, acquires
fenced VirGL readback and copies into Display's software front. No transport,
kernel, input policy, fallback or service changes. Each 320×320 client crop
at (481,264) must change from >4000 cyan and zero red to >4000 red and
zero cyan with >4000 purple in both captures. Even an entire cursor covers
only 1024 pixels. Both closes require <1000 background pixels of the cube
and <1000 of each face color. Distinct window IDs, positive draw time,
rendered=presented, per-frame 3D resources, submit, readback, fence,
detach/unref, context balance and 2D scanout flush are checked separately.

## Final sequence

All attempts in order, fresh VMs, fixed.iso. Counts are first/reopened
frames and visible red pixels in motion.png/motion2.png. PASS includes
boot, exact cursor, both cyan frames, both transitions, shortcut close,
reopen, pointer close, desktop return, F1 shell and observed QMP shutdown.

| Firmware | Run | Frames | Red pixels | Result |
|---|---|---:|---:|---|
| SeaBIOS | 01 | 133/114 | 5547/4807 | PASS |
| Q35 OVMF | 01 | 140/114 | 7782/4095 | PASS |
| SeaBIOS | 02 | 134/118 | 4807/6281 | PASS |
| Q35 OVMF | 02 | 135/118 | 4807/5547 | PASS |
| SeaBIOS | 03 | 133/114 | 5547/4807 | PASS |
| Q35 OVMF | 03 | 136/117 | 6281/5547 | PASS |
| SeaBIOS | 04 | 135/113 | 6281/5547 | PASS |
| Q35 OVMF | 04 | 137/115 | 4807/4807 | PASS |
| SeaBIOS | 05 | 135/116 | 5547/5547 | PASS |
| Q35 OVMF | 05 | 134/112 | 6281/4807 | PASS |

Total 2,503 frames. See summary.json and qualification/{bios,ovmf}/run-NN/
for run.json (invocation, exit, output), command.json (QEMU), serial.log,
qemu.log, gpu.trace, samples.json (host render engine/CPU), observations.jsonl
(cyan/red/purple/background), pointer.jsonl, closed0/1/2, open1/2, motion,
motion2 and hover PNGs. Baselines retain the original gate's smaller set.

Separate service/{bios,ovmf}: PASS once each, virtio-vga without GL,
two registrations, owner isolation, cancellation, cleanup, supervised
restart and stale epoch rejection before rendering. OVMF initially showed
73 bytes but proceeded within its unchanged login bound. host.log: Display
106 (2+104), IPC 188, VirtIO 33; visual-tests.log: 6. Zero failures or skips.

## Reproduction

Use fresh directories. For the baseline use the original script at
4c3440bfa with target/comp03.iso, once with and once without --ovmf.
Corrected commands from the repository root (KVM, i915, Pillow, OVMF):

```sh
cargo build -p sunlight-kernel --features gpu-comp-test
tools/make_hybrid_iso.sh target/x86_64-unknown-none/debug/sunlight-kernel target/recheck.iso
cargo test --locked --target x86_64-unknown-linux-gnu -p sunlight-display -p sunlight-ipc -p sunlight-virtio --lib --bins --quiet
python3 tools/test_gpu_cube_visual.py -v
for run in 01 02 03 04 05; do
    python3 tools/test_gpu_cube.py target/recheck.iso target/recheck/bios/run-$run
    python3 tools/test_gpu_cube.py target/recheck.iso target/recheck/ovmf/run-$run --ovmf
done
python3 tools/test_gpu_comp.py target/recheck.iso target/recheck/service/bios
python3 tools/test_gpu_comp.py target/recheck.iso target/recheck/service/ovmf --ovmf
```

NOT_RUN: live resize, overlap, active frame cancellation/disconnect,
restart with live mappings and physical hardware. Cleanup evidence ends
at trace balance, serial reports and S5; no independent memory leak audit.
Stage timings remain partial and GPU-only presentation remains blocked.
For COMP-04B, qualify overlap and clipping on this fixed path first,
retaining cursor and per-window animation checks.
