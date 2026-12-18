# SUNLIGHT-MEDIA-04A — timed native MJPEG

December 18, 2026. See [run ledger](sunlight-media-04a-results.json).
The working tree includes the existing 02–03B changes. Uses the ordinary
software desktop from 02B (reply.iso, SHA256 in the ledger) and newly built
release application on disposable FAT. No kernel, compositor, audio, VFS,
decoder, scheduler, application startup or dependency changes. The diagnostic
does not require a new desktop image. Prior 01, 02, 02B, 03A and 03B scope
and limitations still apply, including the historical VFS, secret_store,
host Mina binary, audio underrun, GPU and physical-device exclusions.

## Implementation

- sunlight-media/src/lib.rs exports video_clock.rs. VideoClock::start binds
  a Generation and initial Timestamp at a caller-supplied monotonic nanosecond.
  deadline takes the difference in the original rational base, adds completed
  loop ticks, rescales once with checked MediaDuration and ceiling, then adds
  the anchor. No float, accumulated sleep or TSC dependency. A missing PTS,
  mismatched base, negative relative position or overflow is an error.
- The synchronous owner opens NativeFile → metered 4 KiB BufferedSource →
  AviDemuxer, creates a normal native-size Window, then enters Playing.
  Opening and ready are local construction phases. pause captures the wall
  position; decide returns Hold while Paused. resume moves the anchor by
  paused duration. step resets the frozen media position to that frame's
  absolute tick. finish requires actual EOF and the first instant after the
  observed pictures, including the entire last tick; one frame ends at
  ceil(1e9/24), 120 at 5e9. Repeated demux EOF is checked. Ended retains
  SHM. next_loop requires a new generation and keeps the original timeline;
  manual restart replaces the generation and clock. stop inhibits submission.
  The diagnostic fails closed via the M4 FAIL panic receipt and exit 101 on
  invalid input or failed operations; normal exits explicitly drop resources.
- sunlight-media/examples/native_timed.rs implements Space pause/resume,
  paused Right, Home/R restart, L toggle loop, Q/Escape close. The existing
  native_avi remains step-only. No overlay, scaling or AVI audio playback.
  Each PendingFrame is held once until due. PlaybackGenerations checks the
  token at publication; owner input and commit serialize. A close during
  synchronous VFS, decode or Display waits for return, never destroys a
  buffer under an in-flight operation. Cancellation drops pending work.
  One held lease suffices in normal KVM runs; no worker or growing queue.
  Existing caps: two 921600-byte slots, 1 MiB packet, 128 KiB scratch.
- decide distinguishes Wait, Due, Late, Expired, Cancelled, Obsolete and
  Hold. Strict submits expired frames too. MEDIA_REALTIME=1 at build time
  drops only when the next absolute PTS has arrived and peek_size proves
  a successor exists. The final picture always survives. This decision is
  before canvas transfer. Pre-decode skipping is possible for independent
  JPEGs but the packet borrows the mutable demuxer: confirming a successor
  before decode would require retaining the packet separately or changing
  demux lookahead. Avoid trusting dwLength. No inter-frame policy implied.

## Timing and evidence

ipc::monotonic_millis → syscall 86 → kernel/src/timekeeping.rs uses one
BSP-maintained atomic counter, 100 Hz (10 ms), including across migration.
Kernel monotonic_ns has the same granularity. The feature-only measurement
stamp is unsuitable. Native poll_event_timeout uses pending events or
a blocking Display snapshot then ipc_recv_timeout on a private endpoint
for remaining budget. Positive ceiling milliseconds, capped at 50 ms here;
under sustained overload poll after 40 ms with a 1 ms request. No spin or
periodic decode/redraw while held. Tick counts are returned events, not
exact kernel timer counts. A poll can return queued input without IPC.
No app-specific CPU cycle accounting; event wall time includes dispatch,
Display contention and blocking. No inference from total VM CPU.

sunlight-ui/app.rs adds commit_reply, retaining commit's existing behavior.
The server in services/sunlight-display/src/main.rs looks up owner and
samples a bounded preview before replying; composition follows. REPLY also
occurs for an unknown window. Report protocol acknowledgements; positive
per-frame ownership acceptance and physical scanout are unobservable.
The canvas measurement includes pixel conversion and a clock read. Commit
includes the toolkit hidden-to-visible SHM copy and synchronous IPC. Its
long tail recurs independently of JPEG decode. Neither client stamps nor
the prior 03B experiment isolate queueing, preview work, scheduling and
server composition. No production policy change justified.

Raw evidence: target/media04a/<run>/{results.json,serial.log,qemu.log}.
M4 f arrays after close: generation, ordinal, PTS ticks, target ns, packet
begin/end, decode begin/end, nested source cycles including lookahead,
ready after peek, published, commit start, guest submit ns, commit end,
reply, manual step. Stage stamps otherwise fenced TSC, converted with that
boot's kernel calibration; TSC is diagnostic, not guaranteed synchronized
on arbitrary hardware. 1800 fixed rows, then count omissions. No per-frame
logging during playback. A zero reply row denotes expired drop (an actual
failed reply aborts). Cancelled pending work is counted separately. EOF:
generation, observed, guest ns, TSC, descriptors, leases, live allocations,
requested bytes, peak backing. Stop: guest ns, TSC, iterations, submissions,
cancellations, omitted, polls/Ticks/event cycles each playing/paused/ended,
reads and seeks. Cleanup: descriptors, leases, live allocations, requested
bytes, peak backing, allocations, frees, failures. Excludes external SHM
and kernel resources. One Window per process, dropped after telemetry dump in the final build.

Ledger distributions in ms: count, minimum, median, nearest-rank P95/P99,
maximum. Small sample tails are descriptive. Intervals use commit-start
TSC. Late means positive guest submit minus absolute deadline; expired
means at least a whole frame behind. Startup excludes boot. Prepare includes
I/O and decode; parse residual subtracts nested I/O from extraction plus
lookahead. Ready-to-publication includes waits, dispatch and publication.
Distributions overlap and must not be summed. Per-run harness PASS means
guest exit and receipts; qualification additionally requires trace checks.

## PASS — primary native timed video

Five independent MAIN boots plus a final shutdown retest each gave 120
ordered submissions and replies, 5,000 ms elapsed, 24 submitted fps, zero
early, expired, duplicate, stale or dropped pictures. First five TSC elapsed
4,997.94–5,003.33 ms. No physical FPS claim. Some guest boots overlapped
other matrix guests or builds; this is not an isolated host benchmark.
Visual capture used a separate guest. The first run had 266 iterations,
123 playing polls (120 Tick), 3,480 ms inside playback event calls;
23 ended polls in about a second. Paused close: 26 paused polls, 24 Tick,
1,193 ms inside event calls, one held cancellation. No idle decoder loop.

| Attempt | Submissions | Elapsed ms | Late / expired submissions | Interval P95 ms | Commit P95 ms |
|---|---:|---:|---:|---:|---:|
| active | 19 | interactive | 15 / 2 | 94.59 | 32.16 |
| close-near | 115 | interactive | 95 / 0 | 50.30 | 21.11 |
| controls | 303 | interactive | 251 / 0 | 50.26 | 18.65 |
| first | 120 | 5000 | 101 / 0 | 50.13 | 13.85 |
| frac | 6 | 260 | 6 / 0 | 47.91 | 13.95 |
| kvm1 | 120 | 5000 | 115 / 71 | 82.66 | 37.94 |
| kvm4 | 120 | 5000 | 107 / 19 | 76.13 | 36.13 |
| long | 1440 | 60000 | 1229 / 87 | 50.39 | 24.98 |
| loop-final | 1440 | 60000 | 1224 / 49 | 50.70 | 23.72 |
| near | 120 | interactive | 100 / 0 | 50.27 | 19.49 |
| odd | 6 | 210 | 6 / 1 | 68.34 | 28.44 |
| one | 1 | 50 | 0 / 0 | — | 0.75 |
| paused | 18 | interactive | 17 / 2 | 85.73 | 42.04 |
| pcm | 16 | 640 | 5 / 0 | 49.80 | 20.91 |
| primary-final | 120 | 5000 | 100 / 0 | 50.24 | 24.17 |
| primary2 | 120 | 5000 | 101 / 0 | 50.20 | 18.18 |
| primary3 | 120 | 5000 | 101 / 0 | 50.07 | 18.73 |
| primary4 | 120 | 5000 | 101 / 0 | 50.23 | 19.10 |
| primary5 | 120 | 5000 | 102 / 0 | 50.13 | 18.64 |
| rt-tcg | 2 | 13160 | 2 / 1 | 12146.12 | 548.29 |
| tcg | 120 | 63510 | 120 / 119 | 1487.24 | 722.19 |
| visual | 120 | 5000 | 102 / 0 | 53.99 | 20.02 |
| wide | 150 | 5150 | 135 / 88 | 62.89 | 31.43 |

Controls: pause after 19 submissions, Right ordinal 19, resume, Home and
two R restarts, EOF, Home and second EOF. Three cancelled leases. Near EOF
pause/resume at 114, close-near after 115. Active Q and paused Escape exited
cleanly. PCM stream skipped. FRAC and ODD are short 03B fractional controls.
ONE ended at 50 ms (41.667 ms target). Full trace checks in analyzer.
MAIN peak 598176 backing bytes, 2787 allocations and frees, no failures,
three descriptors, zero live bytes and leases after exit preparation.

The original loop run reached 12 EOFs and 1440 submissions but closing
the window before serial export triggered ExitOnLastWindowClosed and
SIGKILL after 906 rows. Retained as failed. Moved Window drop after the
bounded export. Final loop passed with 1440 ordered replies and exit 0,
constant four descriptors, six live allocations, 238861 requested bytes,
zero leases at each EOF. Loop three finished 180 ms late and recovered
by loop four. Boundary interval median 47.10 ms, max 61.43 ms. No cumulative
drift; both loop and independent LONG finished at 60000 ms. Local stalls
remain. WIDE 150 unique packets at 30 fps: PARTIAL, 5150 ms, prepare P95
35.04 ms and commit P95 31.43 ms. Strict TCG failed timing and received
last-window SIGTERM (143) after all rows, before cleanup receipt; OS reaped
the process. Real-time TCG kept only two, dropping 118 expired pictures,
and also missed duration. See expired_drops for generation and ordinal.
No TCG readiness. For 04B investigate blocking Display and VFS tails,
last-window exit races and safe MJPEG lookahead before adding audio.

## Reproduce

Use the 03B generation and host export commands first. From repository root:

```sh
python tools/generate_media04a.py
RUSTFLAGS='-C link-arg=-Tservices/user-space.ld -C relocation-model=static -C target-cpu=x86-64-v2 -C no-redzone' cargo build --release -p sunlight-media --example native_timed
python tools/test_media04a.py target/media02b/reply.iso target/x86_64-unknown-none/release/examples/native_timed target/media03b target/media04a/fresh
python tools/test_media04a.py target/media02b/reply.iso target/x86_64-unknown-none/release/examples/native_timed target/media03b target/media04a/fresh-loop --case loop
python tools/test_media04a.py target/media02b/reply.iso target/x86_64-unknown-none/release/examples/native_timed target/media04a target/media04a/fresh-wide --clip WIDE.AVI
cargo test --target x86_64-unknown-linux-gnu -p sun-img -p sunlight-media -p sunlight-audio -p sunlight-ipc
cargo test --target x86_64-unknown-linux-gnu --lib -p melody-mina -p sunlight-voice-recorder -p sunlight-audiod -p sunlight-display -p sunlight-ui
cargo test --target x86_64-unknown-linux-gnu -p sunlight-display --bin sunlight-display
```

Use unique output names, --cpus 1/4, --accel tcg, --clip LONG.AVI
or PCM.AVI/ONE.AVI/FRAC.AVI/ODD.AVI in their respective fixture directories.
Other --case values: controls, active, paused, near, close-near, visual.
Capture with output name visual. python tools/verify_media04a.py matches
296×216 exact guest interiors against independent host BGRA exports.
46 of 48 QMP PPMs matched distinct ascending identities 0 through 113;
two unmatched, no inference about intervening frames. PNGs desktop-00,
desktop-20 and desktop-47 and desktop.mp4 under target/media04a/visual.
Encode via ffmpeg -framerate 10 -i desktop-%02d.ppm -c:v libx264
-pix_fmt yuv420p desktop.mp4 there. Capture times in visual/results.json;
constant playback rate approximates host sampling, not guest scanout.
python tools/analyze_media04a.py reads all attempt directories plus
test0-final.log, test1.log, test2.log and matches.json into metrics.json.
805 host tests passed (330 + 362 + 113); initial new step test expected
a rounded interval instead of subtracting absolute ceilings, fixed and
rerun. Release diagnostic, Mina and Recorder built. No commit or push.
