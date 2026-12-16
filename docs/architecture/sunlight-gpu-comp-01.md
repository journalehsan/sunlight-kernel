# SUNLIGHT-GPU-COMP-01 — compositor ownership audit

2026-12-16 · source 44cb86a9c · design only

**The current guest driver cannot compose window textures and present the
result without CPU readback.** It can present a CPU buffer without reading
it back, and separately render fixed offscreen VirGL workloads. No exposed
operation connects those paths. This is a finding about SunlightOS, not
a limit established for the host renderer. Keep software authoritative.

## Current path

```mermaid
flowchart LR
  Apps[Clients including Wayland bridge] <-->|SGP and window SHM| D[Ring 3 Display]
  D -->|scene and cursor| CPU[CPU back buffer]
  CPU -->|copy| FB[Limine or SVGA]
  CPU -->|attached pages| K[Ring 0 GPU proxy]
  T[Native TTY] -->|resource 3| K
  D -->|cursor API if enabled| K
  D -->|fixed 3D selectors| K
  K -->|control queue| V[VirtIO GPU]
  K -->|cursor queue| V
  V -->|3D readback via kernel DMA and copy| W[Display cube window]
  W --> CPU
  V -->|2D resource 1 or 3| S[Scanout 0]
```

- [Display dispatch](../../services/sunlight-display/src/main.rs#L9228)
  validates layout, records the creator badge as owner, allocates SHM and
  returns a surface capability. [Commit](../../services/sunlight-display/src/main.rs#L9987)
  matches window ID and sender badge, updates overlay and presentation
  state and damages the chrome bounds or whole desktop. It does not seal
  pixels or establish a GPU acquire fence. [Resize](../../services/sunlight-display/src/main.rs#L1052)
  replaces backing and advances the surface generation; [close](../../services/sunlight-display/src/main.rs#L3249)
  releases Display's view on removal. A close request can precede destruction.
  [Shared mappings](../../kernel/src/memory/shared.rs#L223) count views,
  not outstanding DMA. [Map](../../kernel/src/arch/x86_64/syscall.rs#L14318)
  currently supplies RW access. Forwarding a live client token would
  neither isolate writes nor freeze a committed frame.
- [Redraw](../../services/sunlight-display/src/main.rs#L5370) rebuilds
  the active scene in stacking order with visibility, clipping, alpha,
  chrome, overlays, notifications, switcher and cursor. Lock presentation
  substitutes the lock scene. [DirtyList](../../services/sunlight-display/src/dirty.rs)
  merges touching regions transitively, with eight slots then full damage.
  [Presentation](../../services/sunlight-display/src/main.rs#L5122) limits
  output transfers, not necessarily scene work, and clears damage after
  dispatch. A flush counter is not a visible-frame acknowledgement.
- [Boot](../../kernel/src/main.rs#L1459) owns PCI/MMIO, DMA and device
  publication. [VirtIO initialization](../../sunlight-virtio/src/gpu.rs#L344)
  negotiates VIRGL when offered. [Calls 119–124](../../kernel/src/arch/x86_64/syscall.rs#L16264)
  use trusted process identity, not transferable GPU object capabilities.
  Display and TTY select fixed resources 1 and 3 respectively. The proxy
  translates aligned pages (4096-page limit), combines contiguous runs,
  creates and attaches 2D backing, selects scanout and issues
  TRANSFER_TO_HOST_2D then RESOURCE_FLUSH. The generic driver argument
  to SET_SCANOUT does not give callers a choice of 3D target.
- [Display activation](../../services/sunlight-display/src/main.rs#L6235)
  uses a software sprite because host grabs can hide the host pointer.
  Saved-under restoration supports movement without scene redraw.
  [Hardware hooks](../../services/sunlight-display/src/main.rs#L5170)
  retain shape, hotspot, upload and move policy, disabling on failure.
  Only Display can update resource 2 or move it. Separate cursor queue
  does not mean independent progress: both queues share device locking.
- [Selectors](../../kernel/src/arch/x86_64/syscall.rs#L16324) beyond
  dimensions require Display. [Probe](../../sunlight-virtio/src/gpu/probe.rs#L106)
  checks capset 1, creates context 1 and 16×16 target 4, attaches scratch
  backing and context, submits clear or triangle and returns a digest and
  samples. [Cube](../../services/sunlight-display/src/cube.rs#L108)
  supplies transform constants. The [proxy](../../kernel/src/arch/x86_64/syscall.rs#L16277)
  builds the fixed packet and allocates contiguous DMA. Each indexed frame
  creates a context and color, depth, vertex and index resources 4–7;
  only color has guest backing. The result is copied to user pixels and
  damaged like a software window. Both paths detach context resources,
  detach backing, unref and destroy the context. No persistent client GPU
  object survives successful teardown.
- [Request](../../sunlight-virtio/src/gpu/probe.rs#L26) fences only
  TRANSFER_FROM_HOST_3D with constant ID 1, checking response type,
  used descriptor/length and echoed flag and ID before CPU consumption.
  SUBMIT_3D has no independent render fence. [Polling](../../sunlight-virtio/src/gpu.rs#L961)
  is synchronous under GPU_DEVICE; identity and page lookup use separate
  scheduler scopes. Pending cleanup blocks probe reuse; probe timeout
  retires the device and uncertain cube pages are withheld. This is
  containment, not reset recovery or a multi-frame synchronization model.

## Proposed Ring 3 backend

```mermaid
flowchart TD
  C[Unchanged SGP clients] <--> D[Display: sole scene and input authority]
  D -->|ordered clipped snapshots| G[Ring 3 GPU compositor]
  G -->|render completion| D
  D -->|one frame present grant| G
  G -->|typed jobs and grants| K[Kernel capability and queue mechanism]
  K -->|completion events| G
  D -->|software output and exclusive cursor control| K
  T[TTY] -->|existing session output| K
  K --> V[VirtIO GPU]
```

Follow the [ownership boundary](ownership-boundaries.md). Start an optional
supervised service with a private authenticated endpoint. Display alone
chooses owners, focus, input routing, workspace, stacking, visibility,
clips, damage and desktop policy. Send only authorized visual layers in
final order, including Display-rasterized decorations and software cursor
last. No input endpoint, window mutation, cursor plane or TTY rights for
the backend. Keep lock screens on software initially. The backend owns
texture caches, render passes and output pools. Ring 0 alone can safely
pin pages, mediate DMA, enforce object rights and serialize scanout changes.
Keep scene construction and shader policy out of the kernel.

### Proposed v1 contract (no ABI assigned)

Use [IpcMsg](../../ipc/src/lib.rs#L756), eight words and two cap slots.
Common words: version, backend epoch, output epoch, request sequence;
four label-specific words below. Authenticate both endpoint incarnations.
Bind kernel objects to process incarnation, generation, device epoch,
rights, quota and recipient. Numeric references are local lookups only.
Prohibit onward delegation, raw commands, caller-selected device IDs,
physical addresses and ambient access by service name or PID.

| Label | Remaining words | Capabilities / effect |
| --- | --- | --- |
| HELLO | formats, limits, features, protocol minimum | Broker binds private channel and quota-limited context creation right; reject incompatible peers |
| REGISTER | slot, generation, byte count, layout version | Sealed snapshot containing checked layout and pixels; consume once into private sample-only texture |
| FRAME | frame ID, layer count, damage count, descriptor bytes | Sealed scene and optional acquire token; accept only registered generations |
| READY | frame ID, target slot, generation, status | Kernel-verifiable render completion bound to this target and scene |
| PRESENT | frame ID, target slot, generation, deadline | Display issues single-use output grant for that completed target only |
| COMPLETE | frame ID, phase, status, sequence | Authenticated device event or verifiable receipt; distinguish accepted, render done, output accepted and retired |
| CANCEL / RELEASE | object kind, slot or frame, generation, reason | Invalidate new use; acknowledge retirement separately, idempotently |

Sealed snapshots are **new**. Until supported use bounded copied chunks
into broker-owned immutable storage; never give the backend original RW
SHM. Copying mutable client bytes can still tear during capture. Strict
atomic content needs producer buffer rotation or write exclusion. Validate
dimensions, stride, offset and checked last byte, format/alpha convention,
source and destination bounds, clip lists, counts and aggregate bytes
before allocation. Snapshot descriptors once. Reject stale, duplicate,
foreign, malformed or over-quota requests before queueing. No app GPU
handles in v1. Future producers need distinct write and attenuated sample
rights, acquire/release synchronization and explicit authorized import.

### Lifetime, ordering and failure

```mermaid
stateDiagram-v2
  [*] --> Registered: snapshot accepted
  Registered --> Uploading: acquire satisfied
  Uploading --> Sampleable: upload complete
  Sampleable --> InFlight: retain source and target
  InFlight --> Ready: render fence
  Ready --> Front: present grant consumed and accepted
  Front --> Retiring: replaced or disabled
  Ready --> Retiring: dropped
  InFlight --> Retiring: cancelled
  Uploading --> Retiring: revoked
  Registered --> Retiring: released
  Sampleable --> Retiring: evicted
  Retiring --> Free: last reference and device release proven
  Retiring --> Quarantined: completion uncertain
  Quarantined --> Free: proven device quiescence
  Free --> [*]
```

Track source and output separately: sources return to sampleable after
their last reader completes unless revoked; only targets become front.
Resize creates a fresh generation. Close, exit or revocation stops new
references immediately. Drop unsubmitted jobs, drain submitted work even
if results are discarded. Detach context bindings, detach backing, unref,
destroy idle context, then unpin and recycle with fresh generations.
Unwind partial allocation by recorded successful steps.

1. Display snapshots under short local ownership, then submits asynchronously.
   Start with one rendering target and one front. Coalesce pending commits
   into the newest scene, carrying forward all unaccepted damage. Redraw
   fully on unknown buffer age, missed history or output change.
2. Reserve independent command/response storage and monotonically unique
   fences per device epoch and queue. Match used slot, length, status,
   fence, context and generation against retained jobs. Release scheduler,
   broker, Display and queue locks before waiting. A completion worker
   drains events and wakes recipients after unlocking; no synchronous
   callback into Display. Keep cursor progress independent of render waits.
3. Order upload → sample/blend → render fence → authorized scanout/flush.
   Recheck active session, grant, epoch and newest eligible frame atomically
   at queue admission. Serialize output transitions behind admitted jobs.
   Do not infer vblank, visibility or old-front release from queue receipt.
   Require a proven replacement/disable barrier before reusing front storage.
4. On lock, TTY switch or mode change, revoke grants and increment output
   epoch. Drain or disable old output before acknowledging the transition;
   use a trusted blank if isolation cannot be established. Ignore late
   events for policy but account for retained DMA. On crash or deadline,
   revoke the service epoch, quarantine uncertain mappings and IDs, bound
   outstanding bytes and stop admission. Only verified reset/quiescence
   permits reclaim. A restarted service must renegotiate and rebuild.

### Missing mechanisms and acceptance order

| Stage | Missing today | Exit gate before proceeding |
| --- | --- | --- |
| 1. Private service, no output | GPU object broker, immutable transfer, lifetime quotas | Reject forged, cross-client, replayed, stale and oversized requests; exit/exec and PID reuse leave no usable grants |
| 2. Offscreen rendering | Persistent contexts, upload to sampleable textures, validated textured draws, blending and scissors | Native two-window readback matches software for overlap, transparency, clipping, resize and decorations; repeated teardown balances allocations |
| 3. Async execution | Per-job fences, independent queue storage, cancellation and reset settlement | Inject delayed, reordered, duplicate and lost completions; prove no early reuse, lock-held waits or cursor/input starvation |
| 4. Isolated presentation | Qualified 3D output format/bind, scanout or GPU blit to presentable resource, front retirement | Trace same rendered target or explicit GPU copy through output, no guest readback or CPU re-upload of result; capture changing visible frames and safe replacement on both firmware paths |
| 5. Opt-in desktop | Epoch-based handoff, damage history and verified fallback | Compare software and GPU scenes, overlays, pointer, lock, TTY, mode change, service death and restart; repeat all baseline gates |
| Deferred sharing | Import/export, producer synchronization, isolation and copy accounting | Require independent native evidence for sharing and every claimed copy boundary; no zero-copy claim from stage 4 |

Keep SGP and existing 2D mappings unchanged. Default to software on absent
VirGL, negotiation failure, unsupported effects, overload or unavailable
service. Recompose from Display state, restore resource 1 and force full
damage on safe handback. Preserve Limine/SVGA selection and software
cursor movement; never draw two cursors. A lost GPU can also break the
software VirtIO output. A compatible independent framebuffer or verified
device recovery is required then; otherwise report output unavailable.
Host format support, tear-free flips, shared-device reset impact on TTY,
snapshot bandwidth, cache pressure and renderer crash isolation remain open.

## Qualification — 2026-12-16

Hosted: `cargo test --locked --target x86_64-unknown-linux-gnu -p sunlight-display -p sunlight-ipc -p sunlight-virtio --lib --bins --quiet`.
Native: diskless QEMU/KVM reruns of existing images, not fresh builds of
HEAD. Each harness ran once without and once with `--ovmf` (Q35).
Fresh logs, traces and captures under `target/comp01/`; prior evidence
untouched. [Original 3D report](../drivers/sunlight-gpu-3d-01-qualification.md)
retains the separate unresolved ordinary PC/OVMF firmware failure.

| Gate | Result | Evidence |
| --- | --- | --- |
| Display and software compositor | PASS | 2 library + 103 binary = 105 |
| IPC | PASS | 188 hosted |
| VirtIO | PASS | 33 hosted |
| VM display policy | PASS | bash tools/tests/test_vm_display_policy.sh |
| SeaBIOS ordinary | PASS | probe-bios/ordinary, desktop transfer and flush, no 3D context |
| SeaBIOS VirGL | PASS | probe-bios/virgl, both readbacks and cleanup |
| Q35 OVMF ordinary | PASS | probe-q35/ordinary, software desktop |
| Q35 OVMF VirGL | PASS | probe-q35/virgl, both readbacks and cleanup |
| SeaBIOS cube | PASS | cube-bios, 149 and 75 frames |
| Q35 OVMF cube | PASS | cube-q35, 149 and 79 frames |
| Hardware cursor | PARTIAL | Historical upload/move traces only; current runs use software, host-grab visibility unverified |
| Default PC ordinary OVMF | NOT_RUN | Historical exception above |
| GPU composition through presentation without readback | BLOCKED | No exposed render-target presentation path |
| Shared textures, import/export and zero-copy | NOT_RUN | No qualifying native interface or evidence |
| Proposed service isolation, fault recovery and handoff | NOT_RUN | Design only |

[Probe harness](../../tools/test_gpu_3d.py) used `target/g3/final.iso`
(SHA-256 `7895d5978c3b535d8b6ae8eb9eaab237d698a8510100f62b1d0b83287c616b39`).
[Cube harness](../../tools/test_gpu_cube.py) used `target/cube/test.iso`
(SHA-256 `d5763114743e4dfcefdb487660ef750d51e76d0e18ef427e295e5facf47a0600`).
Both require TTY return and guest S5 with QMP shutdown. Cube checks
captured colors, motion, software pointer displacement, close/reopen and
context balance. Frame counts are guest counters, not measured refreshes.
