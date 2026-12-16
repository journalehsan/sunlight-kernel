# SUNLIGHT-GPU-COMP-02 — Ring 3 surface service

Sunlightd launches /sbin/sunlight-gpu-comp independently with logging only.
No desktop unit waits on it. Registration of gpu.comp.v1 requires the
embedded service identity and endpoint ownership. HELLO confirms readiness.
Unexpected disappearance uses Restart=always (missing exit status otherwise
counts as zero); supervisor stop suppresses restart. Process teardown drops
the fixed table and endpoint, with no device resources to drain. Reconnect
by looking up the new endpoint and issuing HELLO again.

Display remains the sole desktop policy owner. Only trusted Display and
the active manager may look up the production endpoint. Ring 0 extends
ProcessIsAlive for this embedded service: the CALLER selector returns the
publication incarnation only for the exact pending call and reply target;
qualified liveness checks let Ring 3 sweep terminated owners before dispatch
and after 250 ms idle waits. Only Ring 3 manages surface rights and states.

## Protocol

See ipc/src/gpu_comp.rs. Register IPC transports four words, not all eight
logical words. No attached capabilities. The endpoint SEND capability admits
calls; surface authority is a nontransferable entry keyed by kernel badge,
publication incarnation, backend VM generation and monotonic handle.
Handles never wrap. There are 32 slots and at most eight per owner.

Requests and replies carry version 1, epoch, handle, argument. HELLO takes
three zeros and returns the epoch. ERROR reports Fault in the final word.
CREATE (handle zero) and RESIZE take width:height (32 bits each, 1..8192).
Each CREATE is a fresh allocation. QUERY 0 acknowledges Created as Ready
and returns state; QUERY 1 reads dimensions. RESIZE returns Ready unless
busy. SUBMIT takes a strictly increasing nonzero sequence after readiness.
POLL with that sequence advances Submitted to InFlight then returns COMPLETE
with the sequence, repeatable until resize or resubmit. This acknowledges
metadata only. CANCEL retires pending work synchronously and is repeatable
for that cancelled sequence. DESTROY 0 revokes even busy handles; DISCONNECT
with zero handle and argument drops all caller entries. Cancellation retains
the reusable surface, never a separate work allocation.

## Qualification

Build with cargo build -p sunlight-kernel --features gpu-comp-test, package
with tools/make_hybrid_iso.sh and run python3 tools/test_gpu_comp.py ISO NEW_DIR.
The test feature adds a peer and a supervisor probe only to the test image.

- PASS: target/comp02d/serial.log, SeaBIOS, comp02c.iso. Two live owners,
  cross-owner denial, exit in flight, stale handle after slot reuse, resize,
  duplicate submit, cancel, completion, disconnect, SIGKILL and registration
  from PID 31 to 38 with stale epoch rejected on reused handle 1.
- PASS: target/comp02-host.log (Display 105, IPC 188, VirtIO 33), VM policy.
- PASS: target/comp02probe, ordinary fresh comp02prod.iso, SeaBIOS software
  desktop and VirGL readback/cleanup/S5. Cube rerun target/comp02cube used
  the earlier target/cube/test.iso (155 and 72 frames).
- PARTIAL: firmware coverage. Initial comp02b OVMF attempt timed out before
  kernel markers. SeaBIOS comp02bios exposed the original restart policy
  failure; comp02c timed out with empty serial before the separate login
  wait was added. These attempts remain alongside the successful run.
- BLOCKED: GPU-only presentation still lacks the COMP-01 resource path.
- NOT_RUN: physical cursor, shared textures, zero-copy, hardware presentation.
  Software composition, CPU readback and cursor ownership are unchanged.
