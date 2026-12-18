# SUNLIGHT-MEDIA-02A — Native application audio qualification

December 17, 2026. **MEDIA-02A: PARTIAL. MEDIA-02: PARTIAL, foundations PASS.**
Keep MEDIA-03A gated while playback starvation and the remaining application
checks are open. See the [results ledger](sunlight-media-02a-results.json),
[MEDIA-02](sunlight-media-02.md) and [MEDIA-01](sunlight-media-audit.md).

The same archived MEDIA-02 ISO ran both baseline and modified application
tests. It boots a debug kernel and release native services/apps, with
Limine via SeaBIOS on QEMU 11.1.4's i440FX PC, ordinary framebuffer,
2 GiB RAM, VirtIO block and entropy, Intel HDA and the `hda-micro` codec.
Two disposable FAT images use QEMU snapshot overlays. The modified Mina
is a release ELF loaded from the fixture disk. The pre-existing GPU work,
production device/service configuration, driver, protocol, timeouts
and MEDIA-02 generation and allocation semantics were left alone.

## Playback

| Gate | Native evidence |
| --- | --- |
| WAV, KVM 2 vCPU | 288,000 submitted and consumed, Ended at 6,000 ms. A contiguous 280,000-frame window matches 48 kHz stereo S16 reference PCM at correlation 0.999999988, gain 0.44191 and residual RMS 0.53 S16 units. |
| Vorbis, KVM 2 vCPU | 96,000 submitted and consumed, Ended at 2,000 ms. A contiguous 93,000-frame window matches FFmpeg's reference decode at correlation 0.999999958, gain 0.44181 and residual RMS 0.60. Earlier MEDIA-02 evidence ended at window visibility; that observation did not establish a decoder defect. |
| MP3, KVM 2 vCPU | Existing Layer III support exercised with a 192 kb/s fixture made from the WAV. A contiguous 280,000-frame window matches the independent decode at correlation 0.999999980, gain 0.44189 and residual RMS 0.66. The reference window is inside the content and excludes codec priming/padding; no gapless claim. |
| WAV, TCG 2 vCPU | Reproduced starvation: 48,128 accepted, 47,104 consumed, 1,024 buffered and 122 underruns at the first progress report. By the last report: 288,000 accepted, 286,742 consumed, 1,258 buffered and 817 underruns. Ended after consuming all 288,000 content frames. |

KVM ran the same file, service and HDA codec with roughly 145–191 ms
buffered at the six WAV progress samples and zero underruns at those samples.
TCG had about 21–68 ms buffered at its progress samples. Its observed
producer gaps reached 250 ms and submission calls took up to 90 ms, compared
with 70 ms and 30 ms in the KVM comparison. TCG took 23.57 s from first
submission to the last submission observation, versus 5.85 s in KVM.
The service repeatedly saw an empty software FIFO while HDA kept advancing.
Seven individually matching TCG PCM windows do not maintain the same capture
offset: for example, source frames 384 and 48,384 occur at capture frames
2,082,176 and 2,264,320. The 182,144-frame separation for 48,000 reference
frames is direct evidence of delayed content in the capture. TCG
starvation is real despite an eventual clean drain. It is associated with
the native production/IPC path missing DMA deadlines under this TCG
configuration. The existing evidence does not isolate scheduler wait,
VFS service time and host contention within that latency or prove a
production driver defect. No playback buffer or deadline was changed.

HDA's raw underrun counter is a descriptor deadline count, not a count
of missing content frames. The driver can keep free descriptors intentionally
silent and writable after the app FIFO becomes empty. Before the first
submission, in steady playback, and after the last tagged frame, the same
hardware cursor can advance through silence. Only underruns before drain
with outstanding content or matching PCM discontinuities establish a
playback gap. Samples from separate playback epochs must not be subtracted.
In the trace build's KVM file-picker run, the drain reply reported
288,000 accepted and consumed, zero buffered and zero underruns, with a
5,629–9,215-frame sampled steady buffer range. The worker timed 287 WAV
read transactions at up to 80 ms each, and 2,220 ms cumulative wall time
for decoder calls over the six seconds of content. Playback stayed fed
in that run; the timings include scheduler wait. The corresponding
TCG trace attempts could not reach the same steady phase, so there is
no paired file-read latency comparison.

Zero tail padding is intentional; system sounds can also appear outside
the matched windows. The default Mina gain is 68 and audiod master gain
is 65, with integer truncation applied twice. The three references are
48 kHz stereo, so this run does not qualify arbitrary sample-rate conversion.
No human listening or physical output was tested.

Before the fix, Escape removed Mina's window but the compositor's normal
close policy raced app destruction: owner and worker exited with code 143
and the kernel reaped one leftover IPC entry for each owner. Mina now
registers the same six-second close grace as Recorder before it starts its
event loop. This lets the existing MediaPlayer shutdown run after window
close. Three fresh launches stopped during playback, each with a worker
and owner exit of zero and zero IPC entries cleared by owner reaping.
There is no new handle owner, audio session, cancellation rule or fallback.

For diagnosis, `SUNLIGHT_MEDIA_AUDIO_TRACE=1` enables bounded worker logs
at command completions and decode progress, WAV read counts and high
latency, output-open error details and one output summary at flush or drain.
Read time includes seek/read wall time; decode wall time includes WAV
reads, so these totals cannot be added. Sampled buffer extrema are from
successful submission replies after startup. Existing producer-gap and
submission timings include scheduling and backpressure; they are not
isolated wake or IPC CPU time. Default builds do not sample these extra
timers or emit these logs.

Keyboard controls verified pause at 924 ms, resume from 924 ms, Stop
back to Ready at 0 ms, and restart at 0 ms on the same generation.
The pause snapshot came from 44,370 consumed out of 52,224 accepted
frames; the remaining 7,854 were flushed. A later pause after restart
settled at 85 ms. Pointer and replacement results are recorded
separately in the ledger. Mina previously began a timeline drag on
MouseDown and committed it on MouseUp. The native window API emits
Click for left release, and Mina's Click path skipped the commit when
a drag was already active. In the failing runs, the pointer reached
the bar but seek epoch stayed at zero. Mina now commits an active
drag on Click, with the existing suppression for a prior MouseUp.
Native USB mouse and PS/2 runs acknowledged forward seek at 4,560 ms
(epoch 1) and backward seek at 1,200 ms (epoch 2), while remaining
Paused on the same source generation.
In a separate native run, the gain slider changed Mina's local gain
from 68 to 21. Replaying from Ended started at position zero. Three
captured 512-frame windows aligned at one offset; their measured
gain was 0.1360–0.1364, consistent with local 21% and master 65%.

Opening a track by path and reopening Mina passed. The same-window
picker opened, but displayed “Unable to read directory” at both
`/mnt/Music` and `/tmp/Music`, even though the tmpfs fixture copy
completed with exit zero. Selection and replacement did not reach the
media worker. This evidence localizes that failure to directory access
in the picker path; the exact authorization or VFS rejection has not
been isolated. No display, dialog or VFS behavior was changed.

## Capture

The historical failure occurred in the real app with HDA reporting an
input path and audiod registering `audiod.capture`; the app only logged
`error=Capture`, which collapses multiple IPC/device errors. That run
used `none`, so no nonzero microphone signal was available. The unchanged
app on KVM with `none` recorded and previewed two sessions with peak zero:
lack of a host signal does not by itself account for the historical
start error. QEMU's WAV sink reported that it could not open the ADC.

On KVM 2 vCPUs, QEMU `pa` used two isolated null sinks on the host's
PulseAudio-compatible server. Its input was the monitor of the first
sink, fed a continuous loop of the fixture. Its output went to the
other sink, captured with `parec`. The physical microphone and speakers
were not used. The actual Recorder discovered capture, started
48 kHz stereo S16 PCM, stopped with 147,456 and 151,552 frames and peaks
of 12,231 and 12,125, previewed both and emitted cleanup-complete before
a normal exit. A separate synthetic run matched four preview windows
to input PCM with correlation above 0.999998 after gain. Recorder's
Save As produced a 147,456-frame WAV; Mina opened the saved path and
consumed 147,456 frames to EOF. Recorder has no arbitrary-file reopening
UI; Mina performed that leg. In another run, two record/preview cycles
preceded a third recording that was closed while capture was running;
Recorder emitted cleanup-complete, exited zero and was reaped.

## Lifecycle and clock

The existing 120-cycle native foundations rerun passed on TCG 2 vCPUs:
3 FDs, 1 live allocation, 80 live heap backing bytes before/after, 4,880
bytes high water, no occupied leases. It exercises source and lease
lifetime, including cancellation, with no worker threads. Independent app
launch/play/close evidence covers worker termination and process resource
reaping. It does not establish a 100-session capture or end-to-end playback
census, the live audiod heap baseline, independent SHM accounting or audio
silence immediately on window detach. In the gain replay test, after
window detach the shutdown flush observed a one-period stream
(1,024 accepted and consumed, zero buffered). The raw descriptor count
rose by 69 in the same interval. The worker and owner both exited zero.
This is a shutdown observation; it does not establish steady starvation
or identify the exact virtual output after detach.

Progress reports in the KVM uninterrupted runs were monotone in one
stream epoch. HDA LPIB is byte-position modulo 49,152 bytes (12,288
frames, 256 ms); audiod attributes period tags and subperiod progress
to real app frames, and the UI converts to integer milliseconds.
Normal ring wraps occurred across the six-second clip. A whole unobserved
ring revolution aliases modulo position, and the current reply has no
timestamp of DMA observation. Capture indices include firmware/boot,
startup and backend delay and do not share the guest monotonic clock.
No 64-bit counter exhaustion or end-to-ear delay was tested. For a
future clock, add an atomic observation timestamp and stream epoch
with discontinuity/validity flags; preserve existing progress semantics.

STOP still flushes shared playback and system sounds, and ownership is
per shared stream/badge. The tests ran applications independently.
No owner-scoped stop, simultaneous playback or mixing work was attempted.

## Reproduction and results

Run from the repository root with QEMU, mtools, dosfstools and the preserved
MEDIA-02 ISO (SHA-256
`41b46aaa3d9a95241bd0e14622af6c3cabf7e1b3be6a642c2d1d89be05621642`).
The harness records the exact QEMU argv, screenshots, action/serial
offsets and any timeout. `COLLECTED` means the harness finished, and is
independent of the app result. Use a new output directory for every run.

```sh
ffmpeg -i assets/sounds/melody-mina-sample-48k-stereo.wav \
  -c:a libmp3lame -b:a 192k target/media02a/SAMPLE.MP3
python3 tools/test_media_apps.py target/media02/audio.iso target/media02a/kvm2-rerun \
  --accel kvm --cpus 2 --tracks WAV,OGG,MP3 --mp3 target/media02a/SAMPLE.MP3
python3 tools/test_media_apps.py target/media02/audio.iso target/media02a/tcg2-rerun \
  --accel tcg --cpus 2 --tracks WAV,OGG
SUNLIGHT_MEDIA_AUDIO_TRACE=1 \
  RUSTFLAGS='-C link-arg=-Tservices/user-space.ld -C relocation-model=static -C target-cpu=x86-64-v2 -C no-redzone' \
  cargo build --offline --target x86_64-unknown-none -p melody-mina --release
python3 tools/test_media_apps.py target/media02/audio.iso target/media02a/controls-rerun \
  --accel kvm --tracks WAV --mina target/x86_64-unknown-none/release/melody-mina --controls
uv run --no-project --with numpy python tools/verify_media_pcm.py \
  target/media02a/kvm2b/output.wav assets/sounds/melody-mina-test-48k-stereo.ogg \
  1024 --frames 93000 --start 1170000 --stop 1280000 --min-correlation 0.9999
```

Controls automation uses Pillow to identify the guest cursor in the
screendump, then sends relative mouse events through QEMU. QEMU WAV
recorded PCM with an unfinalized RIFF header in these runs. The verifier
recognizes the exact zero-length HDA capture header and uses aligned
bytes after it; original captures remain untouched. PCM offsets above
apply to the named captures only.

For Recorder use `--recorder --save --accel kvm --audio
pa,id=snd0,in.name=media02a_mic.monitor,out.name=media02a_out`. Create
the two temporary null sinks with
`pactl load-module module-null-sink sink_name=media02a_mic rate=48000`
and the corresponding `media02a_out` command. Feed the source in real
time with `ffmpeg -stream_loop -1 -re -i FIXTURE -f s16le -ar 48000 -ac 2 -`
piped to `pacat --raw --rate=48000 --channels=2 -d media02a_mic`.
Collect output with `parec --raw --rate=48000 --channels=2 -d media02a_out.monitor`.
Stop both clients and unload the two test modules by their returned IDs.

Host tests use `cargo test --offline --target x86_64-unknown-linux-gnu
-p PACKAGE --lib` and `--test foundations` for sunlight-media. Library
counts: media 37 plus 11 foundations, Mina 27, Recorder 16, audio 36,
IPC 190, audiod 25. The full Mina package host invocation also tried
its native-only binary and failed on native imports and a duplicate
panic handler. The real binary built and ran on `x86_64-unknown-none`.
VFS remains 108 pass, 1 unchanged failure at `file_channel.rs:111`.
No test expectations were relaxed. Raw artifacts are under
`target/media02a`; MEDIA-02's historical evidence remains under
`target/media02`.
