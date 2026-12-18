# SUNLIGHT-MEDIA-02 — Media foundations

December 17, 2026 · implementation based on db9f02fb0. See the unchanged
[MEDIA-01 audit](sunlight-media-audit.md) and the
[results ledger](sunlight-media-02-results.json).

**Status: PARTIAL.** The native foundations probe passed. Application-level
audio verification covered WAV playback samples, with the full playback
control and Recorder preview gates still open.

The new APIs are opt-in within the existing no_std library. Melody Mina and
Voice Recorder still use their existing MediaPlayer and CaptureClient paths.
There are no new dependencies, audio protocols, services, or kernel changes.

| Module | API and ownership |
| --- | --- |
| source | MediaSource defines reads, optional length, a 64-bit logical cursor and optional absolute seek. MemorySource borrows bytes. NativeFile owns one regular read-only SunlightOS descriptor. BufferedSource owns its source and read-ahead allocation, provides checked signed relative seeks, and reports InputStats. |
| timing | TimeBase, Timestamp, Timestamps, MediaDuration, Rounding and TimeError represent seconds per tick, signed PTS/DTS, optional timestamps and unsigned duration. |
| generation | PlaybackGenerations is the unique session controller. Generation is the owned handle carried by workers and results. |
| buffer | BufferPool admits two BufferLease values, including leases still in use by cancelled generations. packed_bytes checks dimensions before an allocation. |

Read into a caller slice and use only the returned prefix. A positive short
read can be followed by more data; zero for a nonempty request means EOF.
Temporary lack of streaming input must be expressed as an error by a future
adapter. A read issues at most one underlying call and returns the available
buffered bytes even if fewer than requested. A large request bypasses the
buffer when it is empty. A seek invalidates prefetched bytes on success;
relative offsets use the consumer position, regardless of read-ahead.
Seeking beyond EOF is allowed when the provider accepts the offset. The file
length is the fstat snapshot taken at open. Users should avoid concurrent
modification of media they are parsing.

The native path is sunlight-libc open/fstat/read/lseek/close through the
native syscalls, copied VFS file transport, and the service's file
description. The copied transport's IO_BYTES is 4,096. The reader allocates
one 4,096-byte buffer by default (configurable from 1 to 4,096 bytes) and
refills it once per small-read miss, with no extra user-space copy on a
direct read. This avoids a multi-operation refill and stays below the
audit's 256 KiB ceiling. InputStats counts underlying attempts, successful
peak prefetched bytes, allocated capacity, refills and maximum request;
the native adapter's open-time stat and seekability check are separate.
The figures exclude caller slices, allocator overhead and VFS/kernel
scratch. There is no per-read logging.

Native offsets are constrained by libc's signed i64 lseek argument and the
VFS/backend. VFS carries a u64 length and maintains a checked usize offset
on this x86-64 build, but the FAT32 backend stores file sizes in u32 and
walks the cluster chain for positional reads. Neither these types nor the
synthetic >4 GiB test establish native >4 GiB support or random-access
latency. The adapter uses the same descriptor for stat, reads and seeks.
Explicit close consumes ownership and returns the native error if any.
Drop closes once on all early exits; close errors cannot be retried by FD
number because the native syscall consumes the descriptor.

Construct a time base from two positive u32 values. Timestamp comparison
uses exact i128 cross products. Rescaling uses u128 magnitude products and
checks the final i64/u64 range; no saturation or floating point is used.
Nearest rounds half away from zero; floor, ceil and toward zero have their
ordinary signed meanings. Missing timestamps are None, independently for
PTS and DTS. Use absolute frame/sample numbers to avoid accumulating
rounding; the millisecond time base matches the current monotonic IPC
clock. Clock origin and playback synchronization belong to a future
session. Nanosecond units are also available through rescale.

Start a generation on accepted open/replacement, seek or restart, and cancel
on stop or close. Dropping the controller also cancels. Identity is allocation
identity: it cannot wrap, and a live stale handle keeps its old identity
alive. The controller serializes generation changes and the synchronous
publication closure; a second asynchronous handoff needs another check.
Keep the source and its buffers owned by the worker while an operation is
in progress. Buffered reads and seeks check cancellation before and after
I/O. A cancelled direct read may have advanced and touched the caller
slice; discard that result. Cancellation promptly invalidates results but
cannot interrupt a native VFS call already in progress. Controller teardown
does not wait, and the worker drops resources when its call returns. There
is no new worker or wait loop. Legacy MediaPlayer generations still refer
to source changes and its seek-epoch/control behavior remains unchanged.

The pool makes no payload allocation at construction. Admission scans two
atomic slots once and either reserves a slot or reports backpressure.
The lease owns exactly the requested payload capacity up to the configured
per-slot limit; combined capacity is twice that limit, excluding fixed
metadata. Moving the lease does not copy payload. Failed allocation or
cancelled admission releases the slot. Drop frees payload before releasing
the slot. Stale leases remain charged until dropped, so reusing the same
pool across transitions preserves the bound. BufferLease::publish uses the
generation attached at admission. There is no queue or implicit EOF: a
future transport supplies its own EOF and endpoint shutdown semantics.

The missing 44.1 kHz stereo WAV was removed in 4c4535464. Its test only used
PCM properties, duration and an 8 MiB limit; the replacement builds the same
8,586,460-frame PCM layout with silence using the existing test WAV builder.
It preserves all five assertions and requires no external converter or
34 MB binary. The original full Ogg-song test is unchanged. The separate VFS
test still fails at file_channel.rs:111 with a baseline None unwrap.

Host verification: use the following target so the kernel linker script
does not apply. Full package results and failure names are in the ledger.

~~~sh
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-media --lib --test foundations -- --nocapture
for package in melody-mina sunlight-voice-recorder sunlight-audio sunlight-ipc \
  sunlight-audiod sunlight-ui sunlight-display sunlight-vfs-server sunlight-gpu-comp; do
  cargo test --offline --target x86_64-unknown-linux-gnu -p "$package" --lib
done
cargo test --offline --target x86_64-unknown-linux-gnu -p sunlight-display -p sun-img
PYTHONPATH=tools python3 -m unittest test_gpu_comp_collector test_gpu_comp_timing
~~~

| Host logical input bytes | Input allocation | Peak prefetched | Source reads / seeks / refills | Live sources after drop |
| ---: | ---: | ---: | ---: | ---: |
| 1,048,576 | 4,096 | 4,096 | 6 / 2 / 6 | 0 |
| 16,777,216 | 4,096 | 4,096 | 6 / 2 / 6 | 0 |
| 268,435,456 | 4,096 | 4,096 | 6 / 2 / 6 | 0 |
| 4,296,015,872 | 4,096 | 4,096 | 6 / 2 / 6 | 0 |

Each synthetic workload verifies 24 KiB across three positions, using one
input allocation and no fixture allocation proportional to logical length.
The 11 foundation tests include all requested rates through eight hours,
an exhaustive hour of absolute frame conversions at the three fractional
rates (each within half a nanosecond), and an exact 12-hour 48 kHz round trip.
They cover cancellation in both direct and prefetched reads using a worker
handshake, late publication, cross-session rejection, allocation failure,
and 120 lifecycle cycles with no live source or lease at each close.

Run the native probe on a fresh ordinary desktop ISO. For HDA test tone use
the existing tools/test.sh audio gate, or a local runner copy with the ISO and
serial log redirected to the qualification directory. The source probe
itself does not require tone injection.

~~~sh
RUSTFLAGS='-C link-arg=-Tservices/user-space.ld -C relocation-model=static -C target-cpu=x86-64-v2 -C no-redzone' \
  cargo build --offline --target x86_64-unknown-none -p sunlight-media --example native_foundations --release
python3 tools/test_media_foundations.py target/media02/audio.iso \
  target/x86_64-unknown-none/release/examples/native_foundations target/media02/guest-new
~~~

The guest test uses authenticated native TTY login, two disposable FAT
fixture disks with QEMU snapshot overlays, and the existing /mnt
automatic attachment, then starts the ordinary desktop. It compares 256 KiB
sequential windows at the start
and end of the 9 MiB and 17 MiB files, then an 8 KiB window after a backward
seek from EOF. It counts descriptor slots by dup/close, verifies heap backing
and live allocations against a same-process baseline, and runs 120
open/seek/cancel/close cycles. The guest runner stores serial and screenshot
evidence and a fixture/checksum receipt in its output directory.

The final QEMU TCG run used two vCPUs, 2 GiB RAM, the ordinary Limine
framebuffer and HDA with a silent host backend. Both files used one 4,096-byte
allocation: 131 reads/refills, two seeks and matching first, last and
backward-window FNV-1a hashes per file. The first pass with full file scans
also matched the host hashes for both files before a probe assertion failed
on the expected directory errno. In the final run, 120 cycles restored the
process baseline after each close: 3 FDs, 1 live heap allocation and 80 bytes
of live heap backing with the pool controller still owned. Heap high water
was 4,880 bytes, final pool occupancy was 0, and the probe created no worker.

The existing audio gate and the final guest run observed audiod registration,
a completed HDA test tone and DMA progress. In a separate TCG run with a QEMU
WAV capture backend, the unchanged Melody Mina app opened the bundled WAV
copied to /mnt/SAMPLE.WAV. Serial recorded 47,104 consumed frames and a
981 ms playback position. Two 512-stereo-frame capture windows matched the
fixture after gain scaling (normalized correlation above 0.99999). This
establishes application audio output to the virtual capture backend.
The same run logged underruns; it does not qualify continuous playback or
audible physical output. Preserve the initial launch timeout and a separate
RAMFS-path file-open error as unclassified application evidence. The Ogg
window appeared but verified Ogg playback and the pause/seek/stop/replay
matrix are still open. Recorder's host tests and native build passed.
Recorder opened through Terminal on a separate HDA guest, but the Record
action showed “Microphone unavailable or capture service failed” and the
timer remained at zero, so there was no recording to preview. The cause
was not established and the audio device and capture paths remain unchanged.

The shared audiod STOP still flushes the global output queue and device.
Owner-scoped stop and observation time remain independent milestones.
Close the application verification gates before marking MEDIA-02 PASS.
MEDIA-03a should qualify one bounded baseline JPEG to an owned pixel lease,
with preflight size checks, malformed inputs, reference pixels and a native
allocation census. Keep AVI, display timing and integration for later gates.
