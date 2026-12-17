# SUNLIGHT-MEDIA-01 — Native multimedia audit and Sunlight Scene design

2026-12-17 · working tree based on `4c3440bfa`. Includes pre-existing local GPU, display, kernel, TTY and qualification changes through COMP-05G. Line references describe that snapshot. See [ownership boundaries](ownership-boundaries.md). This is a source review, baseline and proposal. No playback implementation, new dependencies or new device privileges.

## Decision

Keep sunlight-media linked into native clients. Prove a single independent baseline JPEG, then a constrained MJPEG AVI clip on ordinary 2D. Start at 320×240/24, measure before attempting 640×360/30. For broad file interoperability target non-fragmented MP4 with progressive 8-bit AVC and AAC-LC. Qualify the decoder separately from the demuxer. Preserve the existing player for Melody Mina **and Voice Recorder**.

The most useful discovery is that audiod already attributes DMA progress to application frames. The biggest integration risks are shared STOP, lack of a timestamp at observation, the mutable single window buffer, synchronous display calls and peak allocation. A faster codec alone solves none of these. No video throughput has been measured.

| Readiness | Evidence and consequence |
|---|---|
| READY | Existing bounded PCM WAV reads, S16 conversion, audio controls, JPEG still conversion, window canvas and basic IPC are reusable within their contracts. |
| PARTIAL | Large-file transport, worker cancellation, DMA clock, duplex operation, fullscreen transitions and continuous presentation need guest evidence. |
| MISSING | General timed demux, packetized A/V session, video decode pipeline, frame scheduler, independent app mixing, presentation timestamps from display and Scene. |
| BLOCKED | COMP-06 under existing gates. Independent simultaneous audio control on today's shared stream. |
| UNKNOWN | Native third-party video builds, sustainable frame rates, end-to-ear delay, hardware decode, low-memory floor and physical-device performance. |

## Current ownership and call graph

```text
Melody Mina UI/controller     Voice Recorder preview
            \                 /
             sunlight-media (inside each process)
             worker -> open/read/lseek -> native syscalls -> VFS server -> volumes
             WAV | buffered Vorbis/MP3
                -> S16 -> resample -> packetize -> gain
                -> AudioClient --badge + PCM page--> audiod <-- system sounds / shell
                                                      | mix and period tags
Voice Recorder -> CaptureClient <- capture pages ------+
                                                      v
                                     sunlight-audio HDA / ES1371 (ring 3)
                                     PCI, MMIO/port and DMA grants via kernel

Native UI -> SGP + SHM -> sunlight-display (ring 3) -> software composition
                              | -> Limine / VMware SVGA / VirtIO 2D
                              +-> experimental cube -> gpu-comp -> VirGL
                                  <- acquired CPU pixels after readback
```

All paths below are repository relative. Libraries execute with their caller's rights. Service binaries own state across individual calls.

| Owner and evidence | API, dependencies, lifetime and reuse boundary |
|---|---|
| `melody-mina/src/controller.rs:7–33,109–204`, `main.rs:688–715`, `metadata.rs:9–41,92–179` | Native UI owns MediaPlayer, pending controls, seek epoch, labels/art, library and dialogs. DialogClient returns a selection. Retain its frontend policy. |
| `sunlight-voice-recorder/src/worker.rs:18–25,336,425`, `wav.rs:30–60`, `services/sunlight-audiod/src/capture.rs:1–14` | Worker owns recording and preview, CaptureClient opens/reads/stops, WAV writer owns output. Separate audiod.capture endpoint, one badge, eight copied 4 KiB periods, client page. No recording authority needed for Scene. |
| `sunlight-empires/src/audio.rs:185`, `sunlight-silicon-echoes/src/soundtrack.rs:94`, `services/sunlight-dialogd/src/main.rs:903`, `services/sunlight-vortex-shell/src/main.rs:2191,3001–3014,9023` | Direct AudioClient consumers bypass MediaPlayer. Dialog sounds, global volume, mute and preview must survive protocol evolution. Keep app gain local. |
| `ipc/src/lib.rs:3638,5253,6047,6508–6547` | Shared ABI for status, timed receive, monotonic milliseconds and shm_create/map_sized/free. Transfer tokens via IPC, validate mapped lengths, release both parties' mappings. Lifetime of a capability differs from exclusive use of its bytes. |
| `sunlight-audio/src/backend.rs:17–55`, `services/sunlight-audiod/src/main.rs:97–224,356–518,707–824,846–892,988–1048` | audiod probes ES1371/HDA, owns playback engine, capture owner, mixer and queues. Hardware-specific libraries use privileged grants. Applications receive service replies, never DMA pointers. |
| `sun-img/src/lib.rs:17–27`, `compressed.rs:7–35,41–153`, `simg_v2.rs:26–28` | Rust library, zune-core/jpeg/png with defaults off, lz4_flex and native SIMG. Caller owns returned Vec. 8192 dimension and 64 MiB image guardrails exceed a sensible video cap. Lens uses default-features=false. No sequence clock. |
| `sunlight-ui/app.rs:327–398,556,764,927,1234`, `services/sunlight-display/src/main.rs:9348–9385,10109–10185` | App Window owns mapped view, Canvas borrows it. Display owns window manager, focus, decorations, input, composition and output. Commit by IPC. Keep the Window on the UI thread. |
| `services/sunlight-gpu-comp/src/lib.rs:15–72,213–258`, `main.rs:10–55`, `ipc/src/gpu_3d/cube.rs` | Experimental service owns 32 slots, reaps owners, binds generation and sequence, completes draws and releases resources. Cube-specific, no general decoded-plane import. |

## Inside sunlight-media

`sunlight-media/src/lib.rs:1–28` exports a no_std + alloc Rust **library**. Its manifest links the audiod client library, audio primitives, IPC, libc, pinned nanomp3 and a git Lewton fork. No registered media server. No dependency on Mina. Names below are relative to that src directory.

* `decoder.rs:10–61,182–247` has AudioDecoder with stream_info, decode into caller i16 slices returning DecodeChunk and seek. WavSource supplies length and exact offset reads. ProbeDecoder dispatches byte slices. Neither represents track IDs, codec configuration, independent packets, PTS, DTS or reorder. `types.rs:1–25` converts frames to unsigned integer milliseconds by saturating multiplication and division. Preserve that UI precision only at the API boundary.
* `player.rs:475–504,972–1006` probes four bytes through NativeWavSource. RIFF selects WAV. Other files are reopened, length checked and entirely loaded into a boxed slice capped at 8 MiB. Even the initial length probe has a u32::MAX + 8 ceiling. The buffered decoder borrows via an unsafe slice tied by convention to retained storage. Keep decoder destruction ahead of backing release. The fallible reservation after opening the raw FD has an early error return without an explicit close. Use a scoped FD in new code.
* `decoder.rs:63–181,307–354` streams PCM WAV in bounded reads, including validated extensible PCM, 16-bit mono/stereo, checked byte rate and block alignment. Duration is data bytes divided by frame width and rate. Seek clamps a frame index. Drop closes the FD. No arbitrary RIFF, float WAV or RF64 promise.
* `decoder.rs:380–548,875–897` validates a single Ogg Vorbis stream, derives duration from granules, uses Lewton OggStreamReader with pending interleaved samples. Rejects chaining, multiplexing and truncation. `mp3.rs:19–60,102–158,213` checks Layer III headers, rejects free bitrate, scans frames for duration and uses nanomp3. Both compressed decoders incrementally emit PCM from resident input and can rebuild and decode forward on seek. Budget linear work, including open. No gapless guarantee. Metadata beyond stream properties lives in Mina, including its 2 MiB tag limit.
* `player.rs:38–52,100–170,184–385,506–686` spawns a native worker only on target_os=none. UI queues one command, observes atomics, error kind/detail, visualization, generation and seek epoch. Command acceptance precedes worker completion. Worker blocks on idle endpoint, synchronously reads/decodes at most 1024 source frames per iteration into 2048 stack i16s, feeds visualization, linear resampler and period packetizer. Stack scratch expires with the call. Decoder pending Vecs, sink and retained source belong to the worker. Errors can occur on admission or later via snapshot, including worker spawn, source, malformed input, unsupported format and output failures. Decode failure flushes output.
* `state.rs:20–44`, `player.rs:686–834`, `output.rs:261–310` separate loaded, playing, paused and ended. Pause flushes, recovers consumed position, seeks and rebases. Resume continues, replay after Ended rewinds. Stop flushes and rewinds, close releases loaded state. Seek flushes and uses actual decoder position with prior intent. EOS finishes the short packet and drains. Drop (`player.rs:396–423`) attempts immediate service stop, then shutdown with a two-second yield loop, deliberately leaking shared storage if still live. The preceding stop call itself retries overflow without a bound. This is unsuitable as a video cancellation guarantee.

Distinct players have separate workers and state. No shared-track session exists. Device exclusivity and same-badge attribution prevent reliable independent simultaneous playback.

## PCM to device and clock readiness

`player.rs:38–49` admits 8–192 kHz mono/stereo interleaved signed 16 LE after decode, subject to narrower codec rules. `resampler.rs:1–25` performs streaming linear conversion to stereo, including mono duplication. `sunlight-audio/src/pcm.rs:3–8` fixes the engine at 48,000 stereo frames/s × 4 bytes. No multichannel layout negotiation. Player gain 0–100 is applied to a copied page before submit. Global and system sound settings remain service policy.

| Stage | Capacity and meaning |
|---|---|
| `sunlight-media/src/output.rs:5–62,85–184,220–287` | One 4096-byte period = 1024 frames = 21.33 ms. Five startup slots hold 106.67 ms of content before bulk submission, with shorter EOS handling. This is content depth, not elapsed startup time. Overflow yields/retries with 1500 ms progress budget, status retries eight times. |
| `services/sunlight-audiod/src/lib.rs:574–584,646–681,833–889` | SUBMIT_PCM accepts one aligned page or less. Reuse shared page after service copy/unmap and reply, retire on error. Private FIFO 64 KiB = 16,384 frames = 341.33 ms. Overflow is backpressure. |
| `main.rs:425–516` there and `lib.rs:1430` | Pump observes DMA, mixes system PCM into application periods, tags only music frames and consumes FIFO on device write. One music stream, no arbitrary app mixer. Silence and notification-only periods cannot advance its clock. |
| `sunlight-audio/src/hda.rs:13–22,374–402,427–489,536–577`, `es1371.rs:16–19,670,747–778` | Both have twelve 4096-byte periods per ring, 256 ms address span. HDA BDL, active/guard silence, refill and underrun accounting. ES1371 polls circular DAC position and acknowledges device progress. DMA ring wrap and long pump gaps need stress testing. Capture has separate ring and pump, stale owner timeout at audiod main:371. Duplex is structurally possible where input opens. Sustained duplex under video load UNKNOWN. |

FIFO plus ring capacity is about 597 ms, including slots that may carry silence. Actual buffering varies. Neither capacity nor drain gives acoustic latency. Queue service pacing, device FIFO, virtual backend and host output are unmeasured.

**Existing evidence.** `services/sunlight-audiod/src/lib.rs:357–451,1184` tracks one stream ID from sender badge. Another owner cannot begin while outstanding. GET_STREAM_STATUS reports submitted, consumed, buffered and underruns. Consumed sums completed tagged frames plus the clamped partial active period, capped by accepted frames. Buffered = submitted − consumed including DMA-resident content. These are sample **frames**, excluding unsubmitted startup audio. Global frames_played also counts other output. The sink adds timeline base to capped consumption (`output.rs:116–141`). Drain waits for consumption then STOP. STOP samples flush progress and clears device, queue, system sounds and tracker (`main.rs:800–824`). Even a different caller's status filter does not make STOP private.

**Recommendation.** Use the current estimate as a provisional single-owner master. Bracket status calls with monotonic time, reject slow or stale samples and measure observation age. Midpoint alone cannot correct a stale pump sample. Add an optional versioned query returning the existing counters plus stream epoch, time at actual DMA observation and validity/discontinuity flags in one coherent reply. If message words are insufficient use a versioned bounded reply page. Estimate queued delay as buffered/48000 seconds. Report downstream latency as unknown until calibrated, never as zero by implication. Keep old calls intact. Separately require an owner-scoped stop/flush and explicit busy admission before cross-app use. Per-session handles and mixing need their own milestone. Do not expose device control to clients.

## Native runtime and decoder choices

`.cargo/config.toml:1–14` and `tools/test.sh:14–24,668` distinguish kernel soft-float flags from userspace x86_64-unknown-none, static relocation, user-space.ld, no red zone, x86-64-v2. Scalar integer is the safe reference. SSE through SSE4.2 is the intended userspace CPU baseline. Check actual target ABI, generated instructions and guest CPUID before relying on intrinsics or hard-float C calls. `kernel/src/arch/x86_64/cpu.rs:81–86` and `kernel/src/sched/mod.rs:2087,3668` show FXSAVE64/FXRSTOR64 and scheduled restore, covering x87/XMM. No YMM preservation established. Disable AVX including runtime dispatch even on a capable host. Exercise preemption with two independent known-vector workers before enabling optimized code.

`tools/build_native_std.sh:1–11` builds an alternate x86_64-sunlightos std overlay with panic_abort. The existing worker's target_os gate means switching targets can silently omit native playback. Test a separate adapter first. `sunlight-libc/src/{alloc,mem,math,stdio,pthread,condvar,thread}.rs` offer native C symbols, allocation, math, files and synchronization. This does not establish a hosted POSIX toolchain, C++ runtime, TLS, exceptions, unwinding or every foreign symbol. For FFI, pin compiler/headers, audit undefined symbols and data layouts, run mixed ABI probes, forbid cross-boundary unwinding, free via originating allocator and supply read callbacks. No Linux device or filesystem assumptions.

`thread.rs:1–10,26–30,69–79` provides spawn and spawn_with_stack, default 2 MiB stack plus TLS. Its alloc-only handle lacks join. pthread and std bridges have separate quiescence paths. `condvar.rs:43–86,106–139` supplies condition machinery. Prefer one persistent worker and bounded timed receives initially. Measure stack high-water before shrinking.

### Candidate matrix

Upstream claims are documentary, **no candidate port was built**. Links point to the evidence inspected. Pin revisions and recheck maintenance, advisories, attribution, patents and redistribution before adopting. A source license alone does not clear codec rights. Maintenance below denotes visible evidence of releases or source only. Future support and exact native memory peaks are UNKNOWN. Y is one tight 8-bit 4:2:0 picture, R a 32-bit picture. Memory entries are engineering allowances or lower bounds excluding code, stack, compressed input and padding. No profile outside an explicit test corpus should be advertised.

| Project and evidence | Coverage, license and maintenance evidence | Native requirements, memory and decision |
|---|---|---|
| Local sun-img + [zune-jpeg 0.4.21](https://docs.rs/crate/zune-jpeg/0.4.21), local cached Cargo.toml:15,39 and sun-img/Cargo.toml | MIT wrapper, JPEG crate MIT/Apache-2.0/Zlib choice, locked and exercised. Baseline/progressive still path. Restrict MJPEG to independent baseline pictures with tables. | Rust no_std + alloc, zune-core, no worker pool required. Use defaults off, scalar first. RGB24 + R transient plus decoder scratch, zero inter references. Low risk, first choice. No assumption of missing DHT recovery or field pairing. |
| [rust_h264 0.6.1](https://docs.rs/crate/rust_h264/latest) | MIT or Apache-2.0, published 0.x. Reports Baseline/Main/High family, Annex B and AVCC, limitations including slice groups. Start with progressive 8-bit 4:2:0 I/P only. | Pure Rust, std off gives alloc, optional threaded decoder requires std. Optional example/profiling dependencies unnecessary. Audit SSE/AVX dispatch. Budget (references + reorder + current)Y plus motion data. Medium risk, first AVC feasibility probe. Verify corrupt input and allocation behavior independently. |
| Cisco [OpenH264](https://github.com/cisco/openh264/blob/master/README.md), [license](https://github.com/cisco/openh264/blob/master/LICENSE), [releases](https://github.com/cisco/openh264/blob/master/RELEASES) | BSD-2-Clause, release history. Documented constrained baseline through 5.2 is a useful floor. Higher profile qualification UNKNOWN. Do not assume Cisco binary distribution terms cover custom builds. | C++ [decoder](https://github.com/cisco/openh264/blob/master/codec/decoder/plus/src/welsDecoderExt.cpp), C-compatible interface work, CRT, allocation/time/platform threading glue. Single-thread decode documented, optional assembly. DPB × Y plus output and scratch. High port cost for narrow first corpus. |
| [libvpx](https://github.com/webmproject/libvpx/blob/main/README), [configuration](https://chromium.googlesource.com/webm/libvpx/+/refs/heads/main/configure), [changes](https://github.com/webmproject/libvpx/blob/main/CHANGELOG) | VP8/VP9 SDK, [BSD-style terms](https://github.com/webmproject/libvpx/blob/main/LICENSE), review PATENTS. Releases evident. Target VP8 then VP9 profile 0, high-bit-depth build UNKNOWN here. | C, platform config, memory and runtime glue. Try generic single-thread decoder only without asm, multithreading or tools. Model 4Y for VP8, 9Y for VP9 before padding/scratch, verify pool size. High, credible WebM path. |
| VideoLAN [dav1d](https://github.com/videolan/dav1d), [implementation](https://github.com/videolan/dav1d/blob/master/src/lib.c) | AV1, [BSD-2-Clause](https://github.com/videolan/dav1d/blob/master/COPYING), upstream mirror, specific support horizon UNKNOWN. Target Main 8-bit first. | C, Meson/Ninja, pthread constructs even with thread count constrained, optional assembly to audit. Allow 9Y plus tile/filter buffers and frame delay, roughly double plane bytes for 16-bit storage. High risk, defer. |
| [rav1d manifest](https://github.com/memorysafety/rav1d/blob/main/Cargo.toml) and [source](https://github.com/memorysafety/rav1d/blob/main/src/lib.rs) | Rust AV1 port, BSD-2-Clause, source available, current maintenance parity and profile parity UNKNOWN. | Uses std, libc, parking_lot and configurable asm. Audit threading even at one worker. Similar AV1 memory class. High, no drop-in alloc path demonstrated. |
| [pl_mpeg](https://github.com/phoboslab/pl_mpeg/blob/master/pl_mpeg.h) | MIT single-header MPEG-1 video, MP2 audio and MPEG-PS. No MPEG-2 video or TS inference. Maintenance cadence UNKNOWN. | C, allocation, memory, floating point, stdio adaptation or buffer input. Synchronous, no SIMD or thread pool required for basic use. Model 3Y plus buffers. Moderate fallback if a small C port is desired. |
| [FFmpeg support tables](https://ffmpeg.org/general.html), [configure](https://github.com/FFmpeg/FFmpeg/blob/master/configure), [licensing](https://ffmpeg.org/legal.html) | Release project, configurable libavformat/libavcodec/libavutil for MJPEG, MPEG-1/2, AVC, VP8/9, AV1 and audio. Actual enabled profiles/build UNKNOWN. LGPL base, GPL components change obligations, exclude nonfree builds. Static distribution needs compliance and relinking review. | C, generated config, CRT/math/time, aligned allocation. Disable programs, network, unused protocols, devices, asm and pthreads for first probe. Custom AVIO, selected decoders/demuxers only. Budget codec pool plus probe, packet, conversion and library overhead. High initial cost, strong long-term breadth option behind same adapter. |
| [Symphonia](https://github.com/pdeljanov/Symphonia) and [I/O](https://github.com/pdeljanov/Symphonia/blob/master/symphonia-core/src/io/mod.rs) | MPL-2.0, preserve notices and review modified-file distribution. Documented MP4, MKV/WebM, Ogg, MP3, AAC-LC, Vorbis, FLAC, PCM. Active source tree, video packet fidelity UNKNOWN. | Rust std::io and selected format/codec crates, optional SIMD. Pull-based reads. Budget bounded probe, indexes and PCM, prove indexing bounds. Medium/high on alternate std target. Audio and demux candidate only. |

### Containers and sound tracks are separate gates

| Container | Proposed scope and principal issue |
|---|---|
| [AVI RIFF](https://learn.microsoft.com/en-us/windows/win32/directshow/avi-riff-file-reference) | First controlled clip. Parse hdrl, one MJPG stream, movi chunks, even padding, rational scale/rate. Sequential first, later validate idx1 offsets against real chunks. Reject AVIX, nested unsupported lists and codec variations. Optionally add aligned PCM for first A/V. Never feed AVI to the current RIFF→WAV path. |
| MP4 / ISO BMFF | Preferred interoperability target. Require bounded box traversal, sample tables, sync samples, composition offsets, AVC configuration and AAC config. Handle tail moov via seek. Exclude fragmentation, encryption and unimplemented edits. Test libavformat or verified Rust demux independently. |
| Matroska | EBML lengths, lacing, codec private data, cluster times and cues need bounds. Evaluate Symphonia packet fidelity versus libavformat. |
| WebM | Narrow Matroska subset with VP8/Vorbis first, VP9/Opus later. [libwebm](https://github.com/webmproject/libwebm) offers a parser route with C++ cost and [BSD terms](https://github.com/webmproject/libwebm/blob/main/LICENSE.TXT). Maintenance and native heap bounds UNKNOWN. |
| MPEG-TS | Later libavformat candidate. Program selection, continuity, timestamp wrap/discontinuities and packet reassembly require a streaming policy. |
| Ogg | Only current single Vorbis path verified. General serial-number routing, BOS/EOS, granules and multiplexing need a new demux path. |

Current audio dependencies from Cargo.lock and cached manifests are nanomp3 0.1.1 and Lewton 0.10.2 at pxtone-rs 2e088b0, each MIT or Apache-2.0. Keep MP3 and Vorbis whole-input APIs. New packet adapters must retain MP3 reservoir, Vorbis setup and overlap state. PCM needs framing, endian and channel checks only. AAC-LC and FLAC are candidates via Symphonia or selected FFmpeg decoders. Opus needs a separately qualified decoder such as FFmpeg's and pre-skip/end trim. AAC priming and all track start offsets affect sync. None of AAC, Opus or FLAC is established in the current player.

## File transport and bounded streaming

`sunlight-libc/src/lib.rs:148–170,269–310,542` provides open, close, read, lseek(i64) returning u64 up to i64::MAX, fstat/stat. Follow service-owned descriptors through `kernel/src/arch/x86_64/syscall.rs:12529–12550,13135–13156`. Read checks rights, clamps to `ipc/src/vfs_rpc/file_transport.rs:151` IO_BYTES = 4096 and copies the reply to user space. `services/vfs_server/src/runtime.rs:400–461,956–978` authenticates caller/token and supports positional reads. `open.rs:525–546,555,658–676` serializes description cursor, checks range and uses i128 seek arithmetic to usize. The legacy message handler at `main.rs:986` alone would be insufficient evidence for native service FDs.

64-bit addressing is plausible on this target. Filesystem-specific on-disk limits, >4 GiB guest correctness and read latency by device remain UNKNOWN. A 64 KiB refill needs at least 16 full read completions, plus seeks, short reads and backend I/O. At 1 MiB/s budget at least 256 reads/s. Measure cold/warm p50/p95/p99 and blocking tails on disk and USB. `sunlight-libc/src/mman.rs:40–75,83` requires private mappings and feature-gates aligned file mappings. Anonymous mappings and SHM tokens do not provide a general shared file cache.

Propose one owned FD and cursor per source, small sequential read-ahead, seek only on misses, loop on short reads, distinguish expected EOF from truncation, revalidate extents on shrink and close on all exits. Use the existing positional transport only through an authorized adapter. Bound metadata, index windows, queued bytes and maximum packet independently of file length. A single oversized frame must fail, never grow a cache to file size. Cancellation is cooperative between reads, with no demonstrated immediate interruption of an in-flight call. On eject or stale token stop the session and require reopen. Future HTTP range sources advertise seekability only after validation. Browser sources supply bounded byte ranges and discontinuity events under browser origin/network policy. Keep USB in VFS and networking in its existing owner.

## Display and acceleration

**A. Software decode and presentation — use first.** `sunlight-ui/paint.rs:15–34` gives checked-by-caller row access via public pixels, stride, width and height. Connect once. Draw only the selected complete frame into the current canvas, clip around chrome, end borrow, commit. `services/sunlight-display/src/surface.rs:1–12,89–104` defines XRGB8888 legacy or explicit straight ARGB8888 material, dimension ceiling 8192, checked allocation max(4096, 4wh). Creation at main:9351–9385 and replacement at 1047–1072 request **one** image. `sunlight-ui/app.rs:380–388,764–803` can draw in a second half if available and copy it on commit. Do not count this as negotiated double buffering or a swapchain. No triple-buffer/release fence demonstrated.

Display main:10109–10185 copies a bounded preview and acknowledges before marking damage. First visibility can dirty the desktop, subsequent ordinary commits dirty window bounds. Overlay rectangles are not a general video damage API. Commit is synchronous admission without the generic short deadline. No vsync, scanout timestamp or proof the server has finished reading. A new write may race composition. Private front/back decoded pictures reduce partial publication but cannot guarantee tear freedom. Test moving bands and alternating frame IDs. If tearing is unacceptable, qualify a separately versioned immutable-buffer release protocol before making a guarantee.

Display main:1687–1698 excludes hidden, minimized and off-workspace windows. Overlap and clipping are compositor concerns (4674,5139,8010). No reliable per-frame occlusion feedback seen in `sunlight-ui/event.rs:8–78,139–143`. Suppress submissions on known invisibility, keep sound progressing, retain newest useful picture and repaint on exposure. Do not infer minimization from lost focus. Fullscreen is encoded by configure_flags (app:864–889, display:984–1019,9595–9674). Preserve type, decoration and a nonzero normal configuration for restore. On Resized, map the new generation before releasing old, retry failed mapping, recompute aspect fit and never hand a canvas pointer to the worker (app:702–764,1234). Use bounded queues even while the window blocks.

Display main:3951–4015,5139,5788–5802,5982,6252 uses row copies to Limine or SVGA plus ordered SVGA UPDATE where applicable, or a page-aligned VirtIO backing with scanout and gpu_flush. See `kernel/src/arch/x86_64/syscall.rs:16434,16578,16612,16790–16851` and `sunlight-virtio/src/gpu.rs:639,672` for backing, transfer and resource flush. Display retains scanout ownership. A host transfer still costs bandwidth. Ordinary presentation needs no VirGL.

**B. Software decode → GPU upload/scale — MISSING as a native video API.** Would require bounded texture uploads, plane metadata, sampler, shader and completion fences. A readback into the existing canvas adds a round trip.

**C. GPU composition without readback — BLOCKED for this plan.** VirGL discovery at display:5719 and gated cube trigger at 10429 are distinct from ordinary windows. `services/sunlight-display/src/cube.rs:110–165`, `kernel/src/arch/x86_64/syscall.rs:16288–16369` and `sunlight-virtio/src/gpu/probe.rs:169–181,247–258` show timed RPC, indexed frame path and cleanup. RENDER acceptance can precede synchronous GPU work. ACQUIRE must match a completed live binding. Disconnect reaping and stale result rejection are essential.

[04A](sunlight-gpu-comp-04a.md) qualified fixed cube lifecycle. [05](sunlight-gpu-comp-05.md) reports partial dynamic readback. [05F](sunlight-gpu-comp-05f.md) found 26 queued expiries on the same sequence, six before confirmed readback, ten in teardown, ten after copy/release before receive. [05G](sunlight-gpu-comp-05g.md) still finds receive exclusion. Faster dequeue alone cannot supply unfinished pixels. Keep **500 ms**, all firmware, resize, overlap, visual, failure and cleanup gates and COMP-06 block unchanged. The tree changed during review (a local `sunlight-virtio/src/gpu/probe/job.rs:121–149` issue/check path appeared). No qualification inferred for that work. Do not couple audio progress to a render reply.

**D. Hardware video decoding — UNKNOWN device availability, MISSING framework integration.** No codec profile negotiation, bitstream submission or decoded picture surface contract established by these GPU calls.

**E. Zero-copy — MISSING end to end.** SHM avoids putting pixels in IPC. It still requires CPU writes, composition and possibly transfer. Later require authorized immutable plane imports, format/stride negotiation, producer and release fences, revocation on death and a tested software fallback. Neither GPU composition nor hardware decode implies zero-copy.

## Color and copying

Assume 8-bit SDR. RGB24 is three bytes/pixel. RGBA8888 bytes require a red/blue swap to native little-endian B,G,R,A for 0xAARRGGBB. Use alpha 255 even on opaque XRGB. `sun-img/src/compressed.rs:84–111` already expands RGB or luma directly to these words. Skip intermediate RGBA and any second full-window staging bitmap. For equal size copy opaque rows, otherwise sample directly into fitted canvas bounds. Compute centered fit from cropped display dimensions and sample aspect ratio using checked cross products. Clear bars on geometry change, use nearest initially, bilinear if measured affordable.

| Future input | Layout and conversion requirement |
|---|---|
| YUV420P | Y full, U and V separate ceil(w/2) × ceil(h/2). Reuse chroma over 2×2 with declared siting. |
| NV12 | Same sample count, interleaved UV with independent stride. Distinguish VU. |
| YUV422 | Planar half horizontal chroma, full height, about 2 bytes/pixel. Packed YUYV needs separate byte ordering. |
| YUV444 | Three full planes, 3 bytes/pixel. No chroma decimation. |

No such YUV window format found. Validate last visible byte = offset + (rows−1)×stride + row_bytes−1 for each plane, check crop, alignment and odd edges. Reject unsupported negative pitch, HDR and bit depths. Respect explicit range and matrix. For limited use y=(Y−16)/219 and u=(U−128)/224 and v=(V−128)/224. Full uses Y/255 and centered chroma /255. For BT.601 use Kr/Kb=.299/.114, BT.709 .2126/.0722. Compute r=y+2(1−Kr)v, b=y+2(1−Kb)u, g=(y−Kr·r−Kb·b)/(1−Kr−Kb), round and clamp output. See [conversion reference](https://learn.microsoft.com/en-us/windows/win32/medfound/recommended-8-bit-yuv-formats-for-video-rendering) and [matrix variants](https://github.com/lemenkov/libyuv/blob/master/include/libyuv/convert_argb.h). Require known fixture tags or report explicit assumed SD 601/HD 709 limited fallback. JPEG uses its own decoder conversion. Test bars, black/white endpoints, neutral gray, chroma edges and odd stride. Fuse scaling and conversion in a scalar row pass, later compare SSE and shader paths against that reference.

## Memory and bandwidth model — estimates only

P = w×h, Y = 1.5P bytes for even dimensions, R = 4P, RGB24 = 3P. Divide by 2²⁰ for MiB. Assume 256 KiB read-ahead + 768 KiB single bounded packet, 256 KiB audio allowance (20 KiB startup, packet, IPC and scratch pages, 64 KiB FIFO, 48 KiB playback DMA plus margin). Capacities span processes and include shared service costs once. Reject larger packets under this policy. Exclude capture, indexes, codec private scratch, padding, stacks, code and unrelated desktop allocations.

* JPEG model J = 1.25 MiB + 3P transient RGB + 2R owned pictures including decode destination + R window SHM + R attributed compositor area. No reference pictures. Triple queue adds R.
* Inter model I = 1.25 MiB + (2 queued + 4 reference)Y + R SHM + R composition. Four is illustrative, not a decoder limit. For N refs and Q outputs substitute (N+Q)Y and add reorder pictures if distinct. A third Y picture adds Y. Replace compositor area with actual desktop stride×height for total resident budget. Extra scanout and resize overlap may add whole surfaces.
* Traffic per second at f FPS. Payload = Rf, one full copy reads and writes 2Rf. JPEG writes 3P decoded RGB, reads 3P and writes R on expansion, reads/writes R on canvas copy and again on opaque composition. Total **26Pf**. Limine/SVGA full framebuffer copy adds 8Pf → **34Pf**. Conditional hidden-half copy adds another 8Pf. VirtIO host payload may add 4Pf with implementation-dependent host copies. Fused YUV conversion reads Y and writes R, replacing JPEG expansion and canvas copy. Add decode writes, references, background redraw, blending, cache effects and scaling separately. Fullscreen costs follow destination pixels.
* IPC carries commit messages and replies, roughly f pairs/s, zero inline frame bytes. PCM at 192,000 bytes/s needs about 47 full-page submits/s plus status and control. Compressed VFS input at B bytes/s costs at least ceil(B/4096) reads per second at steady full transfers. These control, copy and scheduler costs are outside pixel traffic.

| Size @ FPS | Y | 2Y | R | 2R | 3R | J | I | Payload/s | Copy/s | 26P/s | 34P/s |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 320×240 @ 24 | 0.11 | 0.22 | 0.29 | 0.59 | 0.88 | 2.64 | 2.50 | 7.03 | 14.06 | 45.70 | 59.77 |
| 640×360 @ 30 | 0.33 | 0.66 | 0.88 | 1.76 | 2.64 | 5.42 | 4.99 | 26.37 | 52.73 | 171.39 | 224.12 |
| 854×480 @ 30 | 0.59 | 1.17 | 1.56 | 3.13 | 4.69 | 8.68 | 7.90 | 46.91 | 93.82 | 304.93 | 398.75 |
| 1280×720 @ 30 | 1.32 | 2.64 | 3.52 | 7.03 | 10.55 | 17.95 | 16.19 | 105.47 | 210.94 | 685.55 | 896.48 |
| 1920×1080 @ 30 | 2.97 | 5.93 | 7.91 | 15.82 | 23.73 | 38.82 | 34.87 | 237.30 | 474.61 | 1542.48 | 2017.09 |
| 1920×1080 @ 60 | 2.97 | 5.93 | 7.91 | 15.82 | 23.73 | 38.82 | 34.87 | 474.61 | 949.22 | 3084.96 | 4034.18 |
| 3840×2160 @ 30 | 11.87 | 23.73 | 31.64 | 63.28 | 94.92 | 151.54 | 135.72 | 949.22 | 1898.44 | 6169.92 | 8068.36 |

`sunlight-libc/src/alloc.rs:14–29,91,537` has a 256 KiB static configuration and feature-sized dynamic heaps. Mina selects 16 MiB (Cargo.toml:217). [Desktop regression](../audio/AUDIO_UI_STALL_REGRESSION.md) records a 6,523,976-byte largest block versus an 8,783,944-byte image even with a 16 MiB heap. `kernel/src/memory/shared_quota.rs:8–9` lists 512 MiB process and 1 GiB session accounting ceilings, not reservations or a window guarantee. Boot PMM below is not desktop steady state. Instrument free pages, heap largest block, worker stack, SHM and peak resize overlap. Prefer two pictures, no preloaded movie and reject excess before allocation. Budget 41.67 ms/frame at 24 and 33.33 ms at 30 including input, decoding and composition. Neither target is a measured capability. 720p and above need new memory evidence.

## Proposed session model

```text
Mina / Recorder -> existing MediaPlayer -> existing audio worker
Scene UI / future Rabbit adapter -> new bounded PlaybackSession
   commands |       ^ events, snapshot, owned picture lease
            v       |
   authorized Source -> demux -> packets in decode order
                              +-> audio -> resample -> AudioSink -> audiod
                              |                           | DMA observation
                              +-> video -> reorder -> timed queue <- clock
                                                        |
                                      app VideoSink -> native Window -> display
```

All new scheduling and parsing lives in userspace. Start in process for narrow controlled fixtures, one persistent worker and one UI consumer. Keep application paths, permissions, browser policy, playlist and actual drawing out of the library. Reuse the PCM conversion path. If video compute delays audio, separate bounded video work from the audio producer before enabling combined playback. No shared lock across file, codec, IPC or canvas work. A separate service for simple playback has no demonstrated benefit. For complex foreign decoders or hostile network input, prefer a restricted child after measuring IPC and crash isolation. Give it only bounded compressed buffers, output slots and cancellation endpoint, no pathname, desktop, network, recording or output authority. Validate all returned layouts in the parent. A future controls broker would need explicit user/session routing and revocation, never direct PCM ownership.

Illustrative Rust shape only. Names other than existing audio types are proposals. Implement only what each milestone consumes.

```rust
struct TimeBase { num: u32, den: u32 }
struct Stamp { ticks: i64, base: TimeBase }
struct Packet {
    epoch: u64, track: u16, pts: Option<Stamp>, dts: Option<Stamp>,
    duration: Option<Stamp>, sync: bool, bytes: PacketLease,
}
trait MediaSource {
    fn len(&self) -> Option<u64>;
    fn read(&mut self, dst: &mut [u8]) -> Result<usize, SessionError>;
    fn seek_to(&mut self, offset: u64) -> Result<(), SessionError>;
}
trait Demuxer {
    fn streams(&self) -> &[StreamInfo];
    fn next(&mut self, pool: &mut PacketPool) -> Result<Option<Packet>, SessionError>;
    fn seek_before(&mut self, at: Stamp) -> Result<Stamp, SessionError>;
}
struct Picture {
    epoch: u64, pts: Stamp, duration: Option<Stamp>,
    layout: CheckedPlanes, color: ColorInfo, storage: FrameLease,
}
trait VideoDecoder {
    fn send(&mut self, packet: Option<&Packet>) -> Result<Admission, SessionError>;
    fn receive(&mut self) -> Result<Output<Picture>, SessionError>;
    fn reset(&mut self, epoch: u64);
}
struct ClockSample { epoch: u64, observed_ms: u64, consumed: u64, buffered: u32 }
impl PlaybackSession {
    fn command(&self, action: Command) -> Result<(), SessionError>;
    fn next_deadline_ms(&self) -> Option<u64>;
    fn take_due(&mut self, now_ms: u64) -> Option<Picture>;
    fn try_event(&mut self) -> Option<MediaEvent>;
}
```

StreamInfo holds track kind, codec, bounded initialization bytes, time base and audio or display properties. MediaMetadata is bounded optional labels. No container object in addition to the demuxer. None on send drains once. Full admission leaves the packet with caller, receive distinguishes need-input from drained. Drop returns leases to their pool, with retired generations kept alive until the last reader releases. Start with two owned pictures including displayed and producer slots, one packet, no inter-frame references. Keep the last frame for resize and EOS. Later admit a separate bounded reorder pool. Audio chunks reuse AudioStreamInfo, DecodeChunk and timestamped PCM blocks. Subtitle tracks later carry timed text. Coalesce progress events, reserve terminal error and shutdown delivery.

### Compatibility contract

| Change | Effect on existing callers |
|---|---|
| Add signed rational time, checked source, packet types and independent SessionError | Additive module. Keep MediaTime, MediaErrorKind, PlaybackState, MediaSnapshot fields and exhaustive matches unchanged. Avoid adding required methods to public traits. |
| Add separate session, demux, packet decoder, clock and lease queue | Opt in. Leave MediaPlayer::new/open/play/pause/stop/seek/close/set_volume/snapshot/command_pending, seek epoch, visualization and WAV/probe semantics alone. Preserve Recorder wait_player at worker.rs:566. |
| Reuse output, resampler and sources internally | Keep AudioDecoder, WavSource and AudioSink contracts. Adapt with wrappers. Require fixture equivalence before sharing changed internals. Do not silently lift compressed file limits. |
| Timestamp query and scoped audio operations | Negotiate optional new labels. Old clients retain wire format, missing extensions produce explicit degraded or busy state. Old global STOP remains a coexistence risk until separately migrated. |
| Optional codec providers, presentation feedback or isolated child | Default features and callers unchanged. Keep foreign libraries out of audio-only builds. Preserve SGP defaults and reject unsupported negotiated modes. |
| Tags, additional tracks, system controls, browser source | Optional session events/adapters, no migration of Mina library or metadata policy and no implicit rights. |

### Timing, scheduling and recovery

1. Validate nonzero rational components and finite bounds. Convert signed ticks with checked i128 multiply by numerator and 10⁹ then divide by denominator, defining floor for negatives. Subtract one common track origin after handling edits/priming. Retain rational remainder or convert absolute timestamps each time. Decode by DTS, present by PTS. Preserve negative preroll. Use next PTS or explicit duration for VFR. Derive missing PTS only with a defined cadence, e.g. AVI frame index × scale/rate. Bound reorder by both codec needs and bytes. Reject excessive reorder requirements.
2. Preroll within caps. For video-only anchor media PTS m₀ at monotonic t₀. Now = m₀ + (t−t₀)×rate. For sound anchor the first actual queued sample PTS to its consumed baseline c₀. At normal speed use m₀ + (consumed−c₀)/48000 seconds, subtract only known downstream delay. Do not subtract buffered frames twice. Start advancing when valid consumption begins. Audio-only needs no video wakeup. At rate changes freeze and rebase, map output samples to source time using actual conversion ratio. Require explicit resampling/pitch policy, otherwise reject non-1× A/V.
3. Sample on submit and bounded wakeups, interpolate at most one period and never beyond submitted content. Smooth small residuals by gently changing video deadlines. Initial tuning proposal caps correction at 1 ms/frame. Reset on counter regression, epoch change, gap greater than 100 ms or device loss. On underrun hold the last credible audio time, refill and reanchor. Do not silently free-run over missing sound. If audio ends intentionally before video, hand over continuously to monotonic time.
4. Schedule against predicted commit cost measured locally. Hold early pictures, wake at earliest command, audio refill or presentation deadline. If several are due, present newest eligible, count skipped frames. A picture superseded by the next PTS is late. Drop display work first, decode needed references and skip to a sync point only with decoder reset. Bound catch-up work per wake. Never let a full video queue block audio.
5. Use endpoint notification with `ipc_recv_timeout_result` and monotonic_millis (ipc:5253,6047), rechecking predicates after wake. UI uses poll_event_timeout or App::poll_timeout_ms (app:39–58,170,535–566,945–1017,1323). Timeout is clamped 1–200 ms and is an idle wait after synchronous event RPC. Use actual elapsed time, stop scheduling idle redraws and avoid zero-time Tick loops. The existing limit on local ticks is not a frame timer. A stuck display can still stall UI input. Measure service tails, do not shorten state-changing RPC deadlines to hide stalls. The audio worker must not wait on display. Replace new-session yield retries with interruptible bounded waits.
6. Pause latches consumed position, flushes only owned audio and freezes scheduling. Resume reprimes and establishes a new monotonic anchor. Stop resets to start. Seek increments epoch, cancels old work, releases queued leases, flushes audio and decoder references, seeks to prior sync point, decodes forward, trims PCM to target and restores paused/playing intent. Ignore stale completion even if an old read finishes later. Coalesce scrub requests.
7. At EOF drain decoder reorder and resampler tail, wait for owned sound consumption and final picture interval, emit one Ended event. No scanout claim. On close signal cancellation ahead of queue admission, stop producing, detach UI, await worker quiescence off the UI path and reclaim storage exactly once.

## Sunlight Scene

| Identity | Fixed value |
|---|---|
| Display | Sunlight Scene |
| Launcher | Scene |
| Binary | sunlight-scene |
| App ID | org.sunlight.scene |
| Backend | sunlight-media |

One native process owns the decorated Window, dialog state, controls, selected source and session. Use `Theme::sunlight_dark` (`sunlight-ui/theme.rs:264`), orange active accents, existing UiSymbol and icon assets, normal native decorations and focus. Follow [Mina's picker](../../melody-mina/src/main.rs#L688), [Light Lens fit tests](../../sunlight-light-lens/src/main.rs#L1637), [Edit hamburger](../../sunlight-edit/src/main.rs#L1047) and Files resolver/toolbar (`sunlight-files/src/main.rs:1238,2313,2815`). Reuse layout patterns, no new window chrome.

* Top toolbar has Open, elided filename and top-right hamburger for reopen, fullscreen, information and shortcuts. Center opaque fitted image on black. Bottom transport has play/pause, stop, elapsed, scrubber, remaining, mute, volume and fullscreen. Disable scrubbing for unknown duration or nonseekable sources. Use explicit opening, buffering, error and replay states. Keep last frame on Ended. Report unsupported codec separately from damaged media, unavailable audio, storage loss and budget failures.
* Proposed controls are Ctrl+O, Space, Left/Right ±5 s, Up/Down volume, M mute, F or F11 fullscreen and Esc to restore. Use raw key transitions for non-text input and avoid duplicate character handling. Confirm key mapping and focus with native tests. Remember pre-mute player gain. File dialog cancellation leaves current playback unchanged. A modal show can stall UI presentation, so freeze or pause first.
* Captured pointer drag supports scrubbing. No file-drop event seen in event.rs. Add external drops only after an authorized transfer contract. Also missing are a typed fullscreen restore helper, reliable visibility notifications, frame-release feedback and timed subtitle layout. Later add Files associations through resolver, bounded playlists, metadata and thumbnails, audio selection, speed, picture-in-picture with WM policy and explicit session controls. UTF-8 Persian subtitles need bidi, shaping, fallback fonts, line breaking and timing tests with mixed numbers and RTL text. Keep subtitle rendering in UI and track timing in media.

## Helios exploration — independent of Scene

The Linux personality uses `compat-linux/src/lib.rs:55–138` and kernel Linux syscall paths including futex, socket, socketpair and ioctl (`kernel/src/arch/x86_64/syscall.rs:4162,10074,10815,11602`). A search of compat-linux/src and kernel/src for ALSA, /dev/snd, snd_pcm, PulseAudio and PipeWire found no matching implementation. Generic syscall presence proves neither sound device ABI nor protocol compatibility.

[Production Wayland](../apps/helios-qt-production-wayland.md) documents authenticated service lifetime, isolation and tested client frames. [Interactive qualification](../apps/helios-qt-interactive-qualification.md#helios-qt-48) lines 241–259 records QT-47 Widgets text/focus and buffer releases, connection error on resize/close, and Qalculate's fourth SHM pool exceeding the then 1 MiB budget after eight presentations. Lines 48–67 describe QT-48 TCG after correction reaching the interpreter but no new Qalculate frame within 1200 seconds. Shutdown passed separately. Neither run establishes sustained Qt video or arbitrary application compatibility.

| Target | Distinct work and minimum useful probe |
|---|---|
| [ALSA PCM](https://www.alsa-project.org/alsa-doc/alsa-lib/pcm.html) | Prefer a userspace plugin or narrowly matched libasound ABI for open, format negotiation, write, poll, delay, drain and xrun recovery. Direct hw devices require a much larger ioctl/mmap model. |
| [PulseAudio](https://www.freedesktop.org/software/pulseaudio/doxygen/) | A client shim exports ELF symbols, ABI structs, callbacks and mainloop behavior. A server accepts an existing libpulse over authenticated sockets with protocol negotiation, timing, stream control, memory transfer and events. Test separately with a stock client. |
| [PipeWire](https://docs.pipewire.org/page_native_protocol.html) | Distinct native object protocol, permissions, FD passing, graph scheduling, negotiated buffers and clock. Pulse coverage does not establish it. Defer. |
| [PortAudio](https://www.portaudio.com/docs/v19-doxydocs/api_overview.html) | A source port can implement a host API. Existing binaries still require matching ABI and host backend. Test callback jitter, blocking playback, then explicit capture rights. |
| FFmpeg and [Qt Multimedia](https://doc.qt.io/qt-6/qtmultimedia-index.html) | First decode a file to checksums under Linux ABI. Separately test dynamic libraries, Qt plugin discovery, event loop, sound output and Wayland SHM releases. Native FFmpeg port success would not prove Linux binary support. |
| Audacity | Exact packaged dependencies UNKNOWN. Verify editing, scratch-file seeks, plugins, selected audio host, permissioned duplex and latency before claiming recording. |
| [mpv](https://mpv.io/manual/stable/) and VLC | Package configurations UNKNOWN. Probe demux/decode with null outputs, then software Wayland rendering and one audio bridge, then input, seek, resize and teardown. Check VLC module loading independently. No assumed GL or hardware decoder. |

An authenticated per-session ring-3 bridge could translate client buffers to audiod IPC. Keep stream identities separate even if the bridge has one service badge. Require explicit capture grants and bounded per-client queues. Never pass through physical PCM devices. No Helios changes required by native playback.

## Robustness and release criteria

Treat file bytes, metadata, times and returned plane descriptions as untrusted. Validate before allocation and again before publication. Reject zero/oversized dimensions, bad plane spans, excessive references, unsupported profiles, overlapping or out-of-file chunks, unbounded nesting, invalid padding, zero denominators and non-progressing loops. Check integer conversions, products, end offsets and cumulative time. Cap bytes as well as counts. Proposed fixture limits are 640×360, 768 KiB per packet, 256 KiB read-ahead, two pictures, two selected streams, 64 KiB metadata and depth eight. Reject excess explicitly. General still-image limits are insufficient. Require a preflight SOF check before JPEG allocation and verify actual output dimensions. Account for decoder-internal allocations even when wrapper allocation is fallible.

Return typed errors for unsupported, corrupt, truncated, resources, stale epoch, I/O, output and cancellation. Never publish partial pixels. Skip an independently damaged picture only under an explicit bounded recovery policy. For inter-frame corruption resume only at a safe reset point. Cut off repeated errors and no-progress decodes. Check cancellation between bytes/chunks, packet work and waits. A non-interruptible foreign call can exceed a deadline. Use isolation before promising hard cancellation. No reliance on unwinding under panic_abort.

| Resource | Release and failure test |
|---|---|
| Source FD, packet arena, codec | One worker owns, closes on every return and drops borrowing decoder before input. Inject allocation failure, short read, detach, open replacement and close mid-read. |
| Audio FIFO and DMA | Owner-scoped flush and drain, invalidate epoch, service reaps dead owner. Verify kill during playback leaves no stale replay or effect on another sender. This is a requirement, current global STOP fails isolation. |
| Picture leases and SHM | Immutable after publication, exactly one recycler. Release stale generations after last borrow. On timeout retire potentially in-use pages. On resize/close never write an old mapping. Kill either side and census mappings and handles. |
| Threads and endpoints | Cancel, wake, quiesce then release. Keep worker-owned storage alive if a call is still pending. Test repeated open/close in one process, rejected spawn, delayed reply and process death. Verify stack/TLS recovery separately. |
| Device and compositor | Keep grants with their existing owners. No app cleanup by forced device reset. Preserve GPU failure, deferred reply, teardown and resource accounting gates. |

## Baseline verification

Commands run from repository root. Host target is x86_64-unknown-linux-gnu. Logs were captured locally under ignored `target/media01/`. The following are the exact test invocations with log redirection omitted. Each package ran separately so one failure did not mask the rest.

```bash
for p in sunlight-media melody-mina sunlight-audio sunlight-ipc sunlight-audiod sunlight-ui sunlight-display sunlight-vfs-server sunlight-gpu-comp; do
    cargo test --offline --target x86_64-unknown-linux-gnu -p "$p" --lib
done
for p in sunlight-display sun-img; do
    cargo test --offline --target x86_64-unknown-linux-gnu -p "$p"
done
PYTHONPATH=tools python3 -m unittest test_gpu_comp_collector test_gpu_comp_timing
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-voice-recorder --lib
CARGO_NET_OFFLINE=true bash tools/test.sh audio
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-gpu-comp --lib
```

| Scope | Result | Observation |
|---|---|---|
| Host sunlight-media | FAIL | 36 passed, 1 failed, exit 101. decoder.rs:1005 unwrap on missing `docs/songs/onaldin_music-catch-the-sunlight-333176.wav`. Directory absent. Generated WAV, long reads, Vorbis fixture, MP3 and seek tests passed. No substitute fixture. |
| Host Mina / Voice Recorder | PASS | 27 / 16. No native UI interaction. |
| Host audio / IPC / audiod | PASS | 36 / 190 / 25. Includes status register roundtrip, malformed replies, sender progress and queue logic. |
| Host sunlight-ui / display | PASS | 278 / 2 library tests. Full display run repeated those two plus 113 binary tests. |
| Host sun-img | PASS | 23 library and 8 compressed tests. CLI fixture target ran zero. |
| Host VFS server | FAIL | 108 passed, 1 failed, exit 101. runtime::tests::file_channel::boot_root_seed_precedes_registration_and_writable_service_publication, `services/vfs_server/src/runtime/tests/file_channel.rs:111` unwrapped None from file_request. Cause not assigned. |
| Host gpu-comp and Python collectors | PASS | Initial 6 library tests and 10 collector/timing tests. Host state-machine tests cannot qualify native scheduling. |
| Native guest via QEMU TCG | PASS | Audio gate exit 0. No /dev/kvm. HDA with hda-micro and silent backend, no disk. Existing ISO backed up and restored. |
| End-to-end playback evidence | PARTIAL | Native test tone plus host file decode separately. Native Mina file playback, capture concurrency and instrumented clock accuracy NOT_RUN. |
| Physical hardware and guest video | NOT_RUN | No physical output, ES1371, video, GPU qualification rerun or visual FPS claim. KVM BLOCKED on this host. |

Selected serial markers from `tools/tests/audio.expected` and observed gate output (`tools/test.sh:527–533,570–573,905–906,932–945`).

```text
[PMM] 394/696 MiB free
[HDA] stream started
[HDA] input detected
[AUDIOD] registered as 'audiod'
[AUDIOD] registered as 'audiod.capture'
[AUDIOD] test-tone started
[AUDIOD] dma-progress
[AUDIOD] test-tone done
```

The boot injects audiod's tone. It does not open a file through MediaPlayer. Use a separate authenticated guest run with the bundled WAV/Ogg and captured output for an end-to-end gate. No production changes were made to accommodate failures.

**Concurrent GPU changes.** The final gpu-comp library repeat passed 9 tests. During the audit, `services/sunlight-gpu-comp/src/main.rs:36–79` gained advance, deferred ACQUIRE completion and interleaved receive, `lib.rs:271–289` tracks active work, and `kernel/src/arch/x86_64/syscall/gpu_frame.rs:1–14` stores an active FrameJob. Treat the synchronous failure characterization above as the measured 05F/G baseline. No native evidence in this audit resolves those failures for the changing tree. The audio boot and later host tests are not an atomic build of the same revision.

## Blockers and implementation order

The immediate blockers for timed video are a bounded non-audio source, container dispatch and a frame lifetime contract. A/V adds observation freshness and isolated flush. Reliable long-running playback also requires allocator, scheduler and presentation evidence. The two failing host cases remain independent baseline issues. Neither experimental 3D nor Linux application compatibility blocks the first native frame.

### SUNLIGHT-MEDIA-02 — foundations only

Depends on the existing native file transport and library. Proposed acceptance gates, all required before expanding scope:

1. Add an opt-in bounded local source, signed rational timestamp helpers, epoch cancellation and a two-slot owned buffer primitive. Keep symbols and default behavior of existing callers. Build Mina and Recorder unmodified with the native flags. No new dependency, decoder, display work, new IPC, Scene or service.
2. Host tests exercise negative timestamps, 1001/30000, zero denominator, overflow, one hour of absolute conversion without cumulative frame drift, short/zero reads, seek error, cancellation, stale completion and pool exhaustion. A third simultaneous lease must return backpressure with no allocation. Test synthetic offsets around 2³² separately from actual filesystem capability.
3. On a native guest use a test-only consumer and a known file larger than 8 MiB. Verify sequential and backward-seek byte checksums against host, no request above 4096 at transport, read-ahead ≤256 KiB and no storage proportional to file length. Exercise a second longer file with the same caps. Record peak heap, FD count and final pool occupancy over 100 open/seek/cancel/close cycles. No leaked FD, lease or accumulating worker per cycle.
4. Repeat the host ledger and HDA gate. No new failures or suppressed tests. Track both existing failures explicitly until independently resolved. Verify bundled WAV/Ogg play, pause, seek, stop, replay and Recorder preview in the guest with serial and audio evidence. Report unavailable evidence as BLOCKED, never as PASS.

### Later milestones

For each row repeat the relevant host suites above, the HDA gate and preceding native fixtures. Keep separate results for TCG, KVM and physical hardware. Record image revision, target flags, RAM, display backend, fixture hash, time series and resource deltas. Numerical thresholds below are proposed engineering gates.

| Milestone and prerequisite | Scope and acceptance | Native verification and regressions | Exclusions |
|---|---|---|---|
| 03a after 02 | One bounded baseline JPEG → owned ARGB. Validate dimensions before decode and return lease on every failure. | Guest checksum and color patches compared with host, malformed/truncated and oversized cases, repeated allocation census. Preserve sun-img and Lens. | No container or timing. |
| 03b after 03a | Sequential single-track MJPEG AVI. Verify frame count, rational PTS and first/last hashes. | Guest reader on odd padding, unknown chunks and truncated list fixtures. Repeat WAV RIFF dispatch tests. | No random access, OpenDML or audio. |
| 04 after 03b | Video-only monotonic scheduler and ordinary 2D test window. Two slots, bounded waits, drop superseded frames. | 60 s 320×240/24 moving IDs, report source, decoded, committed, captured and dropped counts separately. Target ≥95% on-time commits within one period on named configuration. Exercise slow decode, overlap, close and resize. Repeat display suite. | No Scene, sound or VirGL. |
| 05a after 02 | Measure existing counters, add negotiated observation time and epoch if freshness insufficient. | Guest compare known PCM frames to consumed and buffered through wrap, underrun and silence. Verify old replies and no bogus advancement. | No mixing or video changes. |
| 05b after 05a | Owner-scoped admission and flush for new sessions. Explicit busy for conflicts. | Two guest callers plus system sound, kill and restart owner. Verify foreign flush cannot affect the new stream and retest legacy controls. | No general concurrent mixer. |
| 05c after 04 and 05b | AVI PCM + MJPEG shared timeline, preroll, drop and drain. | Capture flash/click fixture and timestamps for 5 min. Target p95 absolute offset ≤50 ms, no growing drift. Exercise pause, underrun and unequal track ends. Repeat video-only and sound-only. | No new codecs or UI. |
| 06 after 05c | Native Scene identity, picker, open, transport, gain, time, EOS and errors. | Authenticated launcher/QMP open, cancel, replay and close during read. Check FD, SHM and sound cleanup. Repeat Mina and Recorder. | No associations or advanced controls. |
| 07 after 06 | Separate changes for validated AVI seek then fullscreen and shortcut handling. | Guest seek storm, paused seek, restore normal geometry, odd aspect fit, minimize and close. Check no stale epochs, stuck keys or leaked surfaces. | No new formats. |
| 08 after 07 | Independent probes for AVC elementary stream, MP4 samples then AAC-LC. Admit each only with license review, corpus, memory limits and timing evidence. | Guest compare decoded reference frames, reordered PTS and audio trim. Retain AVI and corrupt-input tests. Repeat per later WebM provider. | No blanket format claims or mandatory FFmpeg. |
| 09 after 04 profiling, GPU work only after its own qualification | First optimize measured CPU bottleneck. Independently prototype upload and scaling only if release semantics exist. | Compare scalar parity, 640×360/30 frame tails, low-memory peaks and owner death. Repeat all unchanged compositor gates before GPU promotion. | No hardware decode or zero-copy claim. |
| 10 after stable sessions | Separate increments for UTF-8 subtitles, track selection, speed, playlists, metadata, thumbnails, PiP, associations and eventual controls. | Guest mixed Persian/Latin layout, seeks, track changes, foreground ownership and teardown per feature. Retain single-track timing and permissions. | No mandatory broker, browser or Helios rewrite. |

Stop at the foundations for the next implementation request. All designs and gates here remain proposals.
