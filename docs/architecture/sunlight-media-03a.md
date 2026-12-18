# SUNLIGHT-MEDIA-03A — First native JPEG-to-pixel video frame

December 17, 2026 · base `db9f02fb0`. **MEDIA-03A: PASS** for the bounded
baseline-JPEG-to-BGRA frame foundation, with the limitations below. Machine
readable evidence: [results ledger](sunlight-media-03a-results.json). Earlier
reports ([MEDIA-02](sunlight-media-02.md), [02A](sunlight-media-02a.md),
[02B](sunlight-media-02b.md)) are unchanged.

This milestone decodes one complete, independently decodable JPEG payload into
one owned, bounded frame. It does not demux AVI, play continuously or claim any
playback frame rate.

## Existing decoder audit

`sun-img::decode_jpeg` wraps zune-jpeg 0.4.21. It is unchanged for existing
consumers. It allocates its own output `Vec`, returns RGB-family pixels and
does not enforce a dimension or scratch policy before decoder allocation, so it
cannot back a bounded video path directly. MEDIA-03A adds a separate adapter,
`sun_img::jpeg_frame`, that validates headers before constructing the decoder
and decodes into caller-owned storage. It reuses zune-jpeg; no codec was
duplicated and no dependency was added.

| Capability | Result |
|---|---|
| Baseline sequential (SOF0), 8-bit | Supported |
| Progressive, extended/lossless, arithmetic, 12-bit | Rejected (`Unsupported`) |
| Components | 1 (grayscale) or 3 (YCbCr) |
| Subsampling | 4:4:4, 4:2:2, 4:2:0, grayscale |
| Restart intervals (DRI) | Rejected |
| CMYK/YCCK, 4 components | Rejected |
| Embedded DHT and DQT | Required |
| JPEG without DHT (typical MJPEG AVI) | Rejected as `MissingTables`, even with an AVI1 APP0 |
| Colour conversion | YCbCr to RGB inside zune, strict mode |
| Output | BGRA8, alpha 255, top-down, stride `width * 4` |

Frames that omit Huffman tables, which some MJPEG encoders produce, are not
supported. General MJPEG compatibility is therefore **not** claimed; only
MJPEG packets that carry full tables, such as the extracted AVI fixture, are
covered. The Annex K default-table fallback is a candidate for MEDIA-03B and
was deliberately not added here.

## Frame API

`sun-img/src/jpeg_frame.rs`: `JpegFrame::inspect`, `layout`, `decode_into`,
`BgraLayout`, `JpegFrameError`, and the limits below.

`sunlight-media/src/video.rs`: `PixelFormat::Bgra8`, `VideoError`
(`Jpeg`, `Buffer`, `Cancelled`, `StaleGeneration`), `PendingFrame`
(`publish`), `DecodedFrame` and `VideoFramePool::decode_jpeg`. The pool
is built on the MEDIA-02 `BufferPool`, `Generation` and `Timestamp`; no new
timing or cancellation primitive exists.

`DecodedFrame` carries width, height, stride, pixel format, valid payload
length, the leased pixel storage, an optional presentation timestamp and the
playback generation. Only `Bgra8` exists; no unused formats were added.

Pixel layout: byte order B, G, R, A in memory (little-endian `0xAARRGGBB`).
Alpha is always 255 and is opaque, not premultiplied. Row 0 is the top of the
image. Rows are packed, with no padding beyond `width * 4`.

## Limits and memory policy

| Limit | Value |
|---|---|
| Compressed input | 1 MiB |
| Dimensions | at most 640 x 360 |
| Pixels | at most 230,400 |
| Stride | at most 2,560 |
| Decoded payload | at most 921,600 bytes |
| Outstanding frames | 2 slots, 1,843,200 bytes |
| Decoder heap scratch | 128 KiB (`MAX_HEAP_SCRATCH_BYTES`) |

All sizes use checked arithmetic and are validated before any allocation.
`inspect` rejects a stream whose dimensions or computed scratch exceed policy
before zune-jpeg is constructed. `scratch_bound()` mirrors the zune-jpeg
0.4.21 transient allocations (coefficient row, upsampling rows and scratch,
component vector, plus a fixed 4,096-byte overhead). EXIF and ICC segment
lengths count toward the bound because zune copies those payloads. Other
APPn segments are not copied by zune and are not counted; APP13/IPTC and
other unlisted markers are rejected as `Unsupported`.

Measured with a counting allocator (`sunlight-media/tests/scratch_bound.rs`),
peak decoder scratch is 100,048 bytes for the largest case (640x360 4:2:0
photo), below the 128 KiB policy. Other fixtures peaked at 1,008 to 50,768
bytes. Live bytes return to zero after every decode, and the 4:2:0 worst case
performs 17 allocations. The native probe observed 18 allocations per decode
through the frame pool. The bound is mirrored from reading the dependency
source; it is a preflight estimate checked by measurement on the fixtures, not
a proof for arbitrary streams. Error-path string allocation is outside the
bound and happens only after rejection.

## Ownership and full-frame copies

- The pool reserves a slot before decoding. The decoder writes directly into
  the leased slot, so the full-frame copy count is **0**. Grayscale expands in
  place. The only intermediate copies are decoder-internal row buffers.
- A `DecodedFrame` has one owner. Dropping it releases the slot. Holding one
  frame never invalidates another.
- A full pool returns an explicit `Buffer` capacity error (backpressure). A
  decode failure, cancellation or stale generation drops the reservation, so
  no capacity leaks.
- No global lock is held during decode. Compressed input is borrowed and is
  not retained.

## Cancellation semantics

Cancellation and generation are checked before accepting input, after
`inspect`, before and after slot acquisition, after decode and again at
`publish`. A stale or cancelled frame is never published. zune-jpeg cannot be
interrupted mid-decode, so a cancellation raised during codec execution is
observed only when decode returns. Worst-case latency is one frame decode
(measured below). Immediate interruption is **not** claimed.

## Fixtures

Generated by `tools/generate_media03a_jpeg.py` into
`sunlight-media/tests/fixtures/jpeg/` with `manifest.json` recording
checksums, sizes, subsampling and provenance. Tools: Pillow 13.0.0 (libjpeg
8.0) and ffmpeg n9.1.

| Fixture | Size | Mode | Bytes | Content |
|---|---|---|---|---|
| SOLID | 16x16 | 4:4:4 | 637 | solid colour |
| CHECK | 64x64 | 4:2:2 | 828 | checkerboard |
| GRAY | 31x17 | grayscale | 427 | odd-size gradient |
| ODD | 37x19 | 4:2:0 | 872 | odd dimensions |
| BARS | 320x240 | 4:2:0 | 4,191 | colour bars |
| PHOTO | 640x360 | 4:2:0 | 61,385 | `docs/images/Levobo-Thinkpad-SunligtOS-Devices.jpeg` |
| AVI | 320x240 | 4:2:0 | 2,776 | frame extracted from a MJPG AVI |

A 1x1-style tiny frame was not added; 16x16 is the smallest. Decoding is
always performed natively by sunlight-media and sun-img; Pillow is only the
independent reference.

## Pixel correctness

Comparison against Pillow (libjpeg). Thresholds: mean at most 3, P95 at most 8,
maximum at most 100. Alpha is 255 for every pixel. Metadata (width, height,
stride, payload length, FNV checksum) matches exactly between host and native.

| Fixture | MAE | P95 | Max |
|---|---|---|---|
| SOLID | 0 | 0 | 0 |
| CHECK | 0 | 0 | 0 |
| GRAY | 0 | 0 | 0 |
| ODD | 0.2523 | 2 | 2 |
| BARS | 0.00417 | 0 | 2 |
| PHOTO | 0.1685 | 1 | 55 |
| AVI | 0.0170 | 0 | 2 |

The BARS samples confirm red stays red (no R/B swap) and the top/bottom rows
differ as expected (no vertical flip). The PHOTO maximum of 55 is a single
high-contrast edge pixel from differing IDCT/upsampling rounding.

## Native results

Final runs used ISO `target/media02b/reply.iso` (sha256 prefix `7421dc21`),
release probe `native_video_frame` (sha256 prefix `8f08ad2f`), QEMU 2 GiB,
release profile, Intel HDA attached, desktop booted to login and shell. KVM
used `-cpu host,migratable=off,+invtsc`; TCG used `-cpu max`. The host was a
16-thread machine with a `powersave` governor and a load average near 1.7
from unrelated desktop work, so absolute numbers are noisy.

All three configurations passed: desktop, decode, pixel checks and visual,
with identical cleanup line
`fds=3 leases=0 live=1 user=24 backing=80 high=2006000 capacity=8388608
allocs=5111 frees=5111 failed=0` (matching baseline file descriptors, zero
leases and equal allocation and free counts). Each probe run executes 120
alternating BARS/PHOTO decode/release cycles, each also followed by a
truncated-input failure and a heap-baseline assertion.

### Decode latency (microseconds, n = 60 per fixture, TSC clock)

TSC calibrated near 2,497 MHz (resolution about 0.4 ns; reported values are
well above it). Times are in-guest and exclude presentation.

| Config | Fixture | Min | Median | P95 | Max |
|---|---|---|---|---|---|
| KVM 2 vCPU | 320x240 | 685.7 | 1,134.5 | 1,845.1 | 2,076.0 |
| KVM 2 vCPU | 640x360 | 2,537.2 | 4,318.3 | 7,365.3 | 8,448.4 |
| KVM 4 vCPU | 320x240 | 793.4 | 956.0 | 3,523.8 | 9,527.4 |
| KVM 4 vCPU | 640x360 | 3,030.3 | 3,809.3 | 8,801.2 | 10,982.5 |
| TCG 2 vCPU (diagnostic) | 320x240 | 5,177.0 | 6,036.1 | 8,650.1 | 9,173.8 |
| TCG 2 vCPU (diagnostic) | 640x360 | 17,915.1 | 24,540.1 | 104,583.7 | 108,679.8 |

Median phase breakdown on KVM 2 vCPU (320x240 / 640x360): file read 4,972 /
20,615 us, header preflight 3.6 / 49.7 us, output allocation 77.5 / 239.7 us,
codec (entropy decode, IDCT and colour conversion are not separable inside
zune) 1,019 / 3,772 us, frame release 0.2 / 0.2 us.

An earlier set of runs (`*-final2`, before the scratch preflight was added and
with a quieter host) measured KVM 2 vCPU medians of 643.9 us and 2,460.0 us.
The spread between runs shows that single-digit-millisecond host noise affects
these numbers; treat them as ranges. File read time is dominated by the FAT
virtio path and exceeds decode time. The 4 vCPU runs are not faster, because
decoding is single-threaded.

### Frame budgets

24 FPS = 41.667 ms, 30 FPS = 33.333 ms, 60 FPS = 16.667 ms. On KVM, the
decode maximum observed (10.98 ms at 640x360) is below all three budgets, and
the medians use a fraction of them. This is decode time only. **No playback
FPS is claimed.** File I/O (several ms to tens of ms per frame on the FAT
path, measured above), presentation, scheduling and A/V sync are unmeasured.
TCG results are diagnostic; the 640x360 P95 of 104.6 ms exceeds every budget.
An earlier TCG run reported an unstable clock; the final run calibrated
cleanly, but TCG remains a diagnostic environment only.

## Visual probe

`sunlight-media/examples/native_video_frame.rs` is a diagnostic-only example
(not registered, no launcher). It reads `BARS` via the MediaSource path,
decodes through sunlight-media, acquires the lease and draws it in an ordinary
320x240 SHM window at original aspect ratio, then closes on `q`, releasing
frame and window. Screenshot:
`target/media03a/kvm2-final5/jpeg-window.png` (sha256 `800f314f...`; also
captured for KVM 4 and TCG 2). The interior 296x216 region (63,936 pixels,
12 px inset to avoid window chrome) matches the decoded frame exactly at
screen offset (537, 168). This result is separate from the decode
qualification. It uses the software display path only, not VirGL or the GPU
compositor.

## Lifecycle and error coverage

Host tests (`sunlight-media/tests/video_frames.rs`, `foundations.rs`,
`scratch_bound.rs`) cover: 1,000 alternating-resolution decode/release cycles
with a bad input and cancellation each cycle, holding one frame while decoding
another, exhaustion and recovery of both slots, generation replacement,
cancellation cleanup, empty and non-JPEG input, truncation, missing segments,
progressive/unsupported variants, invalid and excessive dimensions, oversized
input, overflow, undersized output, decoder failure, and EXIF/ICC scratch
accounting. Every case returns a controlled error with zero outstanding leases.

## Regression results

Host (`x86_64-unknown-linux-gnu`), after the final change:

| Target | Passed | Failed |
|---|---|---|
| sun-img | 23 lib + 8 | 0 |
| sunlight-media lib | 38 | 0 |
| sunlight-media integration (foundations, scratch_bound, video_frames) | 11 + 1 + 4 | 0 |
| sunlight-audio | 36 | 0 |
| sunlight-audiod | 25 | 0 |
| sunlight-voice-recorder | 16 | 0 |
| sunlight-ipc | 190 + 9 | 0 |
| sunlight-display | 2 | 0 |
| sunlight-ui lib | 278 | 0 |

The native release build of `melody-mina`, `sunlight-voice-recorder` and the
probe succeeds with the user-space linker script. `cargo test -p melody-mina`
as a hosted test fails with E0152 (duplicate `panic_impl`) because it is a
`no_std` binary built as a hosted test; this predates MEDIA-03A and was left
alone. Melody Mina's 27 library tests from MEDIA-02B were not re-run in this
milestone; its native build passed. The MEDIA-02B VFS test failure and
incomplete libc `secret_store` suite are unchanged and unrelated.

## Process note

Three `*-final4` runs failed to load `/mnt/VIDEO.ELF` (`SegmentOutOfRange`).
The cause was a harness mistake: the probe was built without the user-space
linker script and linked at the kernel address. It was not a decoder defect.
Those directories are retained; `*-final5` used the corrected build.

## Remaining limitations

- No default-Huffman-table support, so tableless MJPEG frames are rejected.
- No restart markers, progressive, 12-bit or CMYK JPEG.
- Maximum 640x360; 854x480 and 1280x720 are outside policy and unmeasured.
- Decoding is not interruptible; cancellation is observed at boundaries.
- The scratch bound mirrors zune-jpeg 0.4.21 and must be re-audited if the
  dependency changes.
- Decode-time numbers come from a loaded desktop host with `powersave`.
- Physical hardware, AVI demuxing, presentation cost and A/V sync are not
  measured.

## Readiness for MEDIA-03B

Ready to build on: one owned frame type, two-slot backpressure, generation
safety, 0 full-frame copies, a verified native decode path and a presentation
probe. MEDIA-03B should add RIFF/AVI demuxing through `MediaSource`, decide
on Annex K default tables for tableless MJPEG, and measure end-to-end per-frame
file and presentation cost before any playback claim.
