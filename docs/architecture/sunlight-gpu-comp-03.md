# SUNLIGHT-GPU-COMP-03 — fixed VirGL readback

Display owns the internal cube window and its separate software front.
Only the pending trusted Display caller can bind a ready 320×320 XRGB8888
surface. BIND_CUBE returns a service-created staging token. Both views
are RW; the protocol trusts Display and never exports the token to apps.
Display writes the 16 transform words before RENDER. The service replies
Submitted, snapshots the transform and invokes only the fixed indexed
selector. It serializes subsequent calls behind synchronous GPU cleanup.
ACQUIRE returns FRAME_READY for the matching completed sequence only.
Display copies to its own front before another submission. Metadata POLL
cannot finish a bound frame. Cancellation queued during draw can discard
the result after drain; it cannot interrupt device work. Resize drops
the service view and requires a new bind. Close drops both staging views.

COMP-02 Q35 OVMF: target/comp02b/command.json records KVM, optical boot,
pflash and virtio-vga. All 73 serial bytes are ANSI terminal setup;
no kernel or login marker. qemu.log records SIGTERM from Python PID
363808. The observed failure is timeout before guest qualification;
the evidence does not identify a firmware defect. Preserve that attempt.
Use tools/test_gpu_comp.py ISO NEW_DIR --ovmf for the Q35 gate.

## Qualification (target/comp03.iso, gpu-comp-test)

- PASS: comp03-host.log Display 105, IPC 188, VirtIO 33. Both
  comp03-comp-{bios,ovmf} passed metadata lifecycle and restart before
  rendering. This does not establish recovery with live frame mappings.
- PASS: comp03-cube-bios captured motion, close/reopen, context balance
  and shutdown. 147 and 71 frames; aggregate client draw 130 and 120 ms.
- PARTIAL: comp03-cube-ovmf and comp03-cube-ovmf2 failed pointer location
  before the second close at test_gpu_cube.py:162. Second run open1 and
  open2 each had 20443 cyan pixels vs 20773 red in motion. No final
  teardown or S5 qualification. This is separate from the COMP-02 timeout.
- NOT_RUN: separate app overlap, clipping, movement, live resize, active
  destruction, frame cancellation/disconnect and restart during rendering.
  Only fixed dimensions are supported. No independent stage timings or
  supersession counters. The existing transfer fence combines completion
  and readback; separate GPU execution latency is unavailable.
- BLOCKED: direct GPU presentation lacks the COMP-01 resource path.
