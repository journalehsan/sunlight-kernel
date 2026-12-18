# SUNLIGHT-MEDIA-03B — sequential AVI extraction

December 18, 2026 • db9f02fb0 plus the existing MEDIA-02/03A worktree.
**PASS for classic AVI with complete MJPG packets.** See the [machine ledger](sunlight-media-03b-results.json).
Manual visual qualification passed separately. No real-time, physical hardware or scanout claim.

## Scope and ownership

The MEDIA-01 audit proposed independent pictures inside classic RIFF. The private
WavSource/probe_wav_reader in sunlight-media/src/decoder.rs assumes WAVE,
random read_at and PCM fmt/data. sunlight-audio/src/wav.rs and the Empires
loader accept PCM; Mina's private metadata helpers consume slices. None provides
a shared nested cursor. avi.rs uses checked fixed-field slicing and standard
from_le_bytes on the existing MediaSource interface. Audio dispatch remains separate.

AviDemuxer::open takes ownership of a positioned-at-zero seekable source of
known length; buffered takes a BufferedSource. Both bind a Generation.
Opening checks the RIFF length against the snapshot, walks top-level chunks,
skips movi to check the trailer, then returns to its start. No index is loaded.
metadata(), streams(), observed(), input_stats(), peek_size(), next_packet()
and rewind(&session.begin()) expose discovery, incremental reads and restart.
Drop releases the descriptor and buffers. Use immutable files; seek cannot
prove skipped bytes still exist after a concurrent truncate.

* One RIFF AVI , hdrl with avih, up to 16 strl with strh/strf, then one movi.
  Header scan: 4,096 structural chunks and 1 MiB pre-movie region. Fixed
  traversal depth: RIFF / hdrl / strl or RIFF / movi / rec . No recursion.
  INFO is opaque. Skip JUNK and unknown ordinary chunks by checked extent.
  idx1 must have whole 16-byte entries; offsets are never used or certified.
  Reject MUSTUSEINDEX, AVIX, extended indexes, odml lists, trailing forms,
  unsupported lists, palette changes, variable resolution and empty selected
  packets. Hidden signatures in JUNK are not structural markers.
* First vids/MJPG with matching 24-bit MJPG BITMAPINFOHEADER, positive
  dimensions matching avih. Decimal stream numbers and dc/db or auds/wb
  must agree. Audio format is opaque beyond minimum length; no audio output.
  A complete packet is required even for db. EOF follows actual movi bounds;
  repeat reads return None. Packet errors latch until rewind. Odd padding
  belongs to the parent and never enters the JPEG.
* Metadata.declared_frames is avih.dwTotalFrames. Stream.length and
  declared_duration use dwLength. Observed counts never depend on either.
  One picture per tick, PTS = (dwStart + zero-based packet ordinal) in
  dwScale/dwRate seconds. frame_rate returns the inverse pair. Both terms
  must be positive. No floating point accumulation, edits or indexed timing.
* Packet borrows reusable compressed storage (1 MiB maximum) and token.
  VideoFramePool::decode_mjpeg uses MEDIA-03A inspection and rejects JPEG
  dimension changes before pixel decode. PendingFrame::publish checks identity.
  Two owned top-down opaque BGRA8 slots, stride width × 4, 640×360 / 230,400
  pixels maximum, 921,600 bytes each, 128 KiB scratch. No extra decoded copy
  before presentation; one canvas transfer. Cancellation is cooperative at
  read/seek, admission, decode and publication boundaries, not inside VFS or zune.

## Reproduction

Run from the workspace root. Use fresh output directories for QEMU. The ISO
is the prior qualified ordinary software desktop; the new ELF and AVI files
are installed on disposable FAT media and launched from Terminal.

```sh
python tools/generate_media03b.py
cargo run --target x86_64-unknown-linux-gnu -p sunlight-media --example native_avi >target/media03b/host.txt 2>target/media03b/host.log
python tools/verify_media03b.py
RUSTFLAGS='-C link-arg=-Tservices/user-space.ld -C relocation-model=static -C target-cpu=x86-64-v2 -C no-redzone' cargo build --release -p sunlight-media --example native_avi
RUSTFLAGS='-C link-arg=-Tservices/user-space.ld -C relocation-model=static -C target-cpu=x86-64-v2 -C no-redzone' cargo build --release -p melody-mina -p sunlight-voice-recorder
python tools/test_media03b.py target/media02b/reply.iso target/x86_64-unknown-none/release/examples/native_avi target/media03b target/media03b/kvm2-repeat --cpus 2
```

Repeat with --cpus 4 or --accel tcg --cpus 2 and distinct directories.
Host-only Pillow 13.0.0 and FFmpeg n9.1 generate original moving
rectangles, changing backgrounds and binary frame identifiers. PCM uses a
synthesized sine. No photographic redistribution; the separate 03A photo
scratch test still runs. target/media03b/verified.json stores exact encoder
commands, streams, hashes, per-frame [offset, length, PTS, SHA256] and
[MAE, P95, maximum, BGRA SHA256]. Generated media stays under target/.

| Clip | Dimensions | Rate | Frames | Stream | Packet bytes |
|---|---|---|---:|---:|---|
| MAIN | 320×240 | 24/1 | 120 | 0 | 2442–3933 |
| WIDE | 640×360 | 30/1 | 5 | 0 | 2058–2677 |
| FRAC | 320×240 | 24000/1001 | 6 | 0 | 2442–3240 |
| PCM | 320×240 | 25/1 | 16 | 1 | 2442–3586 |
| ONE | 320×240 | 24/1 | 1 | 0 | 2442–2442 |
| ODD | 320×240 | 30000/1001 | 6 | 0 | 2442–3240 |

MAIN lasts five seconds. PCM interleaves audio at index 0; ODD replaces
a JUNK header with an unknown odd-sized chunk retaining alignment and
also has odd JPEG sizes. All 154 packets matched FFprobe offsets, sizes,
PTS, hashes and original bytes. Each clip had distinct frame hashes.
Pillow RGB errors across frames: worst MAE 0.032031, P95 0, maximum 4
(thresholds 3/8/100). Alpha always 255. Native packet and BGRA FNV-1a
hashes, dimensions, stream, base, count and order matched host results.

The Pillow packets and FFmpeg-encoded WIDE all carried 8-bit SOF0, DHT
DC/AC 0 and 1, SOS selectors 00/11/11, no DRI. DQT selectors were
0/1/1 and 0/0/0 respectively. No evidence here for inferring an omitted
encoder table. Keep MissingTables for absent DHT/DQT; never substitute
defaults for custom tables. Other 03A exclusions including progressive
and restart-coded frames remain.

## Native observations

Each final run booted to Vortex, opened the FAT files through NativeFile,
verified 154 buffered frames plus 120 direct and 120 memory controls,
and twice rewound each of eight sources with cancelled publication.
The diagnostic alone preloads MAIN under a 512 KiB cap for the memory
comparison. SHORT, BAD and LARGE exercised truncation, JPEG failure and
oversized packet cleanup. Normal closure returned to three descriptors,
zero leases, 24 user bytes / 80 backing bytes in one live pool allocation.
Peak allocator backing 1,030,304 of 8,388,608 bytes, 11,423 allocations
and frees, zero failures through window close. This excludes external SHM,
kernel buffers and allocator reservation. MAIN had 18 allocations per decode,
one frame payload each. The host performed 100 additional open/ten-decode/drop
cycles. Counting allocator with identical SOLID packets: 1 vs 1,000 frames
both peaked at 4,349 requested bytes excluding input, 9 vs 5,004 allocations,
zero live after drop. Largest separate decoder scratch measurement 100,048.

Space and Right alternated through all 120 frames; Home returned to zero;
Q closed with exit 0. Escape shares the close branch but was not injected.
In target/media03b/{kvm2-final,kvm4-final,tcg2-final}/, step-0.png,
step-59.png, step-119.png and step-120.png matched the unscaled 296×216
interior (12-pixel inset) exactly, including Home. Remaining steps have
commit receipts, not screenshot proof. The initial kvm2 harness compared
different clip order across host and guest; record sets matched. kvm2b
verified the corrected per-clip comparison before extending to all steps.

## Timing

Microseconds; each row is min / median / P95 / max. MAIN only. 120 samples
per source, 121 window submissions. Fenced guest TSC (~0.4 ns nominal tick,
three calibrations against monotonic milliseconds in the ledger; precision
is lower than tick resolution). Read is cumulative NativeFile.read wall
time per packet, including zero on hits. All 106 buffered MAIN source
reads were refills; wrapper overhead isn't isolated. Traversal and packet
include I/O; inspect is a separate repeat, decode includes inspection and
allocation. Total spans lookup through publication including instrumentation,
excluding checksum, release, preload and the separate display experiment.

| Buffered stage | KVM 2 | KVM 4 | TCG 2 diagnostic |
|---|---|---|---|
| read | 0 / 1354.066 / 2232.184 / 11141.786 | 0 / 1421.954 / 3221.898 / 11752.014 | 0 / 29954.107 / 74525.567 / 82771.651 |
| traversal | 0.083 / 0.151 / 0.479 / 1658.94 | 0.086 / 0.177 / 0.556 / 1224.851 | 1.459 / 4.635 / 7.718 / 30803.544 |
| packet | 1.255 / 1341.14 / 2235.642 / 11144.983 | 1.171 / 1423.802 / 3223.924 / 11754.049 | 8.482 / 32103.81 / 74543.854 / 82792.059 |
| inspect | 2.161 / 3.668 / 4.515 / 111.78 | 2.081 / 3.452 / 4.291 / 139.96 | 12.355 / 18.25 / 29.009 / 1704.855 |
| decode | 659.871 / 804.043 / 1428.212 / 3559.382 | 688.243 / 721.529 / 1715.501 / 7819.669 | 4234.799 / 4677.938 / 6485.782 / 67987.235 |
| publish | 0.047 / 0.065 / 0.111 / 0.256 | 0.052 / 0.063 / 0.154 / 0.421 | 0.369 / 0.956 / 1.392 / 66.712 |
| total | 681.005 / 2228.916 / 3193.539 / 12058.203 | 690.226 / 2203.7 / 4375.853 / 12475.534 | 4276.789 / 46018.365 / 79415.4 / 88822.554 |
| shm | 53.186 / 73.367 / 143.908 / 204.34 | 62.109 / 92.672 / 232.283 / 527.342 | 524.705 / 671.419 / 1093.524 / 1874.602 |
| commit | 93.493 / 500.748 / 13970.48 / 16226.354 | 109.657 / 446.203 / 15665.542 / 23320.095 | 296.755 / 3716.25 / 398327.442 / 594904.214 |

Memory / direct / buffered median µs: KVM2 628 / 2454 / 2229;
KVM4 1125 / 5760 / 2204; TCG2 4745 / 133297 / 46018.
MAIN direct: 413,082 bytes / 325 reads (1,271 average); buffered:
432,008 / 106 (4,076 average); both six seeks excluding open-time probe.
Memory has no VFS traffic during extraction. Keep 4 KiB buffering and
evaluate a small bounded packet queue before timed playback. TCG has
large I/O and submission tails. Commit is admission, not presentation
completion. No sustained rate inference.

## Regression and handoff

800 passing host tests, zero failures across the listed targets including
the additional allocation test. Commands (Linux host):
- `cargo test --target x86_64-unknown-linux-gnu -p sun-img -p sunlight-media -p sunlight-audio -p sunlight-ipc`
- `cargo test --target x86_64-unknown-linux-gnu --lib -p melody-mina -p sunlight-voice-recorder -p sunlight-audiod -p sunlight-display -p sunlight-ui`
- `cargo test --target x86_64-unknown-linux-gnu -p sunlight-display --bin sunlight-display`

Native release probe, Mina and Recorder passed. Mina hosted coverage
is library-only; prior binary panic_impl, VFS, secret_store, audio underrun,
GPU and physical-device limitations remain as documented in 02B/03A.
Host cases cover malformed boundaries, missing headers, nonzero start,
short-read cancellation, stale frames, held leases/backpressure, mismatched
counts and dimensions, corrupt data and repeated EOF. Ready for MEDIA-04A
timing experiments only. No scheduler, synchronization or player changes.
