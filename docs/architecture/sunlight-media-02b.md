# SUNLIGHT-MEDIA-02B — Native audio and file picker qualification

December 17, 2026 · base `db9f02fb0`. **MEDIA-02: PASS against the original
acceptance gates on KVM 2 vCPU. MEDIA-02B: PARTIAL. MEDIA-03A: READY for
isolated bounded JPEG decoding.** The remaining MEDIA-02B measurements are
listed separately below. See the [results ledger](sunlight-media-02b-results.json),
[MEDIA-02](sunlight-media-02.md) and [MEDIA-02A](sunlight-media-02a.md).
The older reports retain their original dispositions.

## File picker

Mina's Open action sends an absolute `$HOME/Music` hint, MIME types and
extensions through `DialogClient::show`. Dialogd decodes the request, checks the
initial directory with native StatPath, and used to call ReadDir on the thread
that received the dialog IPC. StatPath uses the separate VFS stat channel and
can succeed while that thread holds the caller's reply slot. ReadDir goes
through `sys_readdir` to the retained VFS copied file channel, whose
`file_reply_conflict` admission check refuses a thread with a live IPC reply
target. The failure therefore occurs before the service can enumerate
entries. The baseline reproduced it on `/tmp/Music` after a successful copy;
the MEDIA-02A FAT failures are retained.

Dialogd now starts one directory reader thread before registering its dialog
endpoint. Enumeration uses the worker's normally inherited VFS namespace and
credentials. It pages within the existing 96-row picker limit and returns
ordinary directory entries to the modal UI. A thread spawned inside the IPC
request also failed to enumerate in the first attempted fix. No VFS
admission exception, new capability, scope change or cross-process file handle
was introduced. The VFS still checks path traversal and directory read access
under the retained root; an absolute path starts at that root regardless of
cwd. The automatic VirtIO FAT attachment publishes `/mnt`, and the same
reader enumerated `/mnt/Music` and tmpfs `/tmp/Music`.

The picker sorts entries, requires both MIME and extension when specified,
and returns a joined absolute path. Mina opens that path with its own authority.
The shared extension mapper also lacked `mp3 → audio/mpeg`, which excluded
MP3 even once enumeration worked. The existing MIME test now covers it.
Sunlight Files lists from its own UI thread through the paged libc helper;
Light Lens enumerates a selected image's parent directly for sibling
navigation. Edit, Writer and Document Viewer use the shared OpenFile host
and benefit from the same fix. The native comparison exercised Mina's
Open File and Recorder's Save As; Files and Lens also passed host tests.

## Replacement and settlement

The native key-driven matrix exercises the real window and dialog. The FAT
fixtures contain 503 Hz WAV (9 s), 863 Hz Vorbis (5 s) and 1,279 Hz MP3
(3 s of source). Open acknowledgements show the expected three durations
(9,000, 5,000 and 3,048 ms, including MP3 padding), zero initial position and
increasing generations. The run covers active WAV → Ogg, paused Ogg → MP3,
ended MP3 → WAV, cancellation, reopening the WAV, rejecting a TXT row and
handling a corrupt WAV with a supported extension. After the bad WAV the
stress loop alternates 20 valid tracks, for 24 successful replacements in one
window. The capture preserves the expected 503/863/1,279 Hz tone order; an
identical WAV reopen cannot be distinguished by tone. The last track's
title and 5-second duration are visible in the final screenshot. The trace
proves the generation boundary before each new submission; it does not
time individual sub-period backend output during every switch.
Mina keeps one playback worker for the
window: the prior decoder and output are dropped on that worker during Open.
The old stream is flushed before Ready for the new generation. No additional
playback worker is needed for a replacement.

The pre-fix close trace captured an independent defect. At guest 17,100 ms
audiod handled STOP from the UI thread and cleared the owner; at 17,110 ms the
UI published cancellation, and the worker later flushed a re-established
stream with 1,024 accepted and consumed frames. The worker could still send
PCM across the UI thread's STOP, and its pacing loop could wait on counters
erased by STOP for the 1,500 ms deadline. This output cannot be attributed
solely to already buffered samples.

The player now signals close before waiting and checks it in the playback
worker and PCM/status loops. The worker issues STOP after its last in-flight
call and exits after audiod replies. This serializes STOP with submission
without changing the existing output deadline, two second worker wait, six
second window grace, audiod protocol, buffer capacities or device behavior.
In three active close/relaunch runs cancellation to settled STOP was 10,
20 and 20 ms; cancellation to worker exit was 10, 20 and 30 ms. Last submit
replies were 20 ms before, 30 ms before and 20 ms after cancellation.
The last case can contain an already in-flight call; the worker serialized
its STOP after the reply. Each STOP cleared the owner and software queue
and reset the HDA position to zero. All owners and workers exited normally.

The 48 kHz stereo S16 HDA ring has 12 × 1,024 frames (256 ms); a descriptor
spans 21⅓ ms. That is ring capacity, not a grace period during which the
guest continues playing: STOP clears the queued stream and reinitializes
the ring with silence. It cannot retract PCM already delivered to QEMU's
codec/backend. Host observations compare when the serial marker and the
last sample above 60 S16 units first appeared in files. In the corrected
run those observations were 20, 20 and 0 ms apart from settled STOP.
File growth is sampled at 10 ms and may reflect write buffering. It provides
an observed tail for this configuration, not the backend's guaranteed
latency or an end-to-speaker bound. No indefinite or stale relaunch playback
was observed. A strict host backend settlement bound remains unqualified.

## Resource accounting

Three active close/relaunch cycles each reaped one Mina process and one
worker, with zero IPC entries cleared at reap; Mina owners consistently
returned 5,437 user frames and 19 page tables. The replacement run uses
one additional application worker in total and reaps it once. Dialogd
keeps one reader for its service lifetime. Recorder reaped its owner and
both workers with exit zero and zero IPC entries cleared. Recorder ran
five record/stop/preview cycles and closed during its sixth recording.
Audiod observed an empty capture queue and no capture owner on every close.
Mina's live allocator count reached stable per-codec values in late cycles:
28 on WAV, 134 on Vorbis and 29 on MP3. The heap high water was 1,730,016
bytes with zero failed allocations. The larger initial high water remains
allocated capacity rather than proof of increasing per-track usage.

The picker also retained one reply SHM mapping in Dialogd per legacy
request. Freeing the client's mapping did not release the service's view.
Current clients request a reply in the existing request page; Dialogd
releases its temporary view before replying, and the client frees its
view after decoding. The request and result payloads and capabilities
are unchanged. A KVM 2 vCPU comparison used the same ISO for both client
versions. With the legacy client, seven dialogs left seven service views.
With the current client, all 24 picker invocations covered by the bounded
trace returned Dialogd to zero views and the guest to 10–11 live SHM
regions. The UI completed all 24 valid replacements and the negative
cases in that run. Legacy clients remain compatible and still retain a
service reply view per call; rebuild them to use the new exchange.

The foundations probe repeated its 120-cycle native census: FDs 3 → 3,
live allocations 1 → 1, backing 80 → 80 B, 4,880 B heap high water and
zero leased buffers at completion. In the app runs, audiod's software PCM
and capture queues, and the HDA rings, are service-owned fixed storage
(64 KiB PCM queue, eight 4 KiB capture periods and 25 DMA pages on HDA
with input). STOP resets the playback queue and owner; capture close
resets the capture owner and queue and stops its DMA stream. The client
owns one reusable PCM SHM page per sink, which it frees on drop; audiod
unmaps the peer after copying. These ownership paths and the observed
queue states are distinct from a measurement of all mappings.
Global simultaneous FD/description/reference and live IPC counts, and
retained heap or cache bytes across services, remain unmeasured. The SHM
comparison covers dialogs; it does not account for every service and
operation. Zero IPC reaper counts and matching process frame counts do
not establish those totals.

## Virtual recording and real-time playback

QEMU's Pulse-compatible backend used isolated host null sinks. Input was the
monitor of a sink fed by known WAV PCM; preview output was captured from
another null sink. Five recordings had 154,624–160,768 frames and peaks
12,014–12,272. Four recorded-preview windows match independent input PCM
with minimum correlation 0.9999973. Save As produced a 157,696-frame WAV
which Mina consumed to EOF. The sixth capture closed while running. The
MEDIA-02A zero-valued synthetic recording evidence and the original capture
start error are preserved. Neither test uses a physical microphone.

KVM 2 vCPU MEDIA-02A independently matched WAV/Ogg/MP3 content and verified
pause, seek, stop and replay. The corrected binary repeated the controls:
pause/resume at 1,006 ms, Stop/replay at zero, and paused forward/backward
seek to 4,560/1,200 ms. A separate three-codec drain on the corrected
diagnostic ISO finished with 9/0/0 underruns across WAV/Ogg/MP3.
The new KVM 4 vCPU run found contiguous reference
windows of 280,000 WAV, 93,000 Vorbis and 280,000 MP3 frames, all above
0.9999999 normalized correlation. KVM 1 vCPU drained all three codecs, but
WAV logged 341 underruns with low buffer and prolonged playback. Thus KVM
real-time performance is qualified on the tested 2/4 vCPU configurations
for verified intervals; the 1-vCPU WAV run failed that gate.

TCG 2 vCPU retains the historical 817-underrun WAV run, producer gaps up to
250 ms and an empty software queue while DMA continued, against 288,000
frames and zero underruns on matched KVM. The new TCG comparison used the
same PCM WAV, ISO, vCPU count, app controls and device. Preload selects the
same WAV decoder over a bounded in-memory source after reading the fixture
at Open. Timings are guest wall time, rounded to the guest clock tick.

| TCG 2 vCPU measurement | File-backed | Preloaded |
| --- | ---: | ---: |
| Frames drained | 288,000 | 288,000 |
| Underruns at drain | 675 | 33 |
| First to last submit observation | 20,950 ms | 6,620 ms |
| Cumulative decode wall time | 17,530 ms | below sampled resolution |
| In-decode WAV file transactions and maximum | 287; 260 ms | 0 |
| Maximum sampled submission / producer gap | 90 / 260 ms | 140 / 320 ms |
| Maximum observed audiod poll gap with starvation | 20 ms | 90 ms |

Removing in-playback VFS reads explained most missed deadlines in this
pair. This isolates the file-backed path including the driver's/service's
work, IPC and scheduling of that path; it does not assign the wall time
to FAT or block service CPU time. Preloaded gaps still starved an empty
queue with DMA progressing. The remaining gap includes worker scheduling,
IPC, virtual time and host contention. Runnable-to-running latency, timer
delay and CPU-only decoder/IPC times were not isolated. No scheduling or
buffer changes were made for TCG. Earlier TCG Terminal launch timeouts
remain in the ledger.

## Readiness

| Gate | Result |
| --- | --- |
| A. Media foundations | PASS · host, native checksums and 120-cycle census |
| B. Native playback correctness | PASS · independent capture on KVM; historical controls and new close evidence |
| C. File picker integration | PASS · FAT and tmpfs enumeration, native selection, cancel and filter |
| D. Track replacement | PASS for the exercised UI matrix; see receipts for PCM and generation boundaries |
| E. Audio resource settlement | PARTIAL · playback/capture ownership settles; global census and strict host tail bound open |
| F. Voice recording | PASS for non-silent synthetic capture/save/preview/close; digital silence previously covered |
| G. KVM real-time performance | MIXED · passed verified intervals at 2/4 vCPU; 1-vCPU WAV starved |
| H. TCG real-time performance | FAIL · file-backed and preloaded workload still underrun |
| I. Physical hardware qualification | NOT RUN |

The original MEDIA-02 gates cover the bounded source, timebase, generation
and lease APIs, host tests, native large-file/checksum/lifetime checks,
HDA and actual WAV/Ogg transport and Recorder preview. Those gates passed
on the verified configurations. The historical VFS test failure remains
separate. TCG real-time starvation, full service census, host audio latency
and physical hardware remain open; they do not materially prevent the
isolated MEDIA-03A JPEG decode/lease gate, which does not run timed playback.
No MEDIA-03A work was performed.

Artifacts are under `target/media02b`. The runner records QEMU argv,
action offsets, screenshots and any timeouts. The diagnostics are opt-in:
`SUNLIGHT_MEDIA_AUDIO_TRACE=1` in Mina, `SUNLIGHT_MEDIA_SETTLEMENT_TRACE=1`
in audiod and the kernel for queue, DMA and dialog SHM observations, and
`SUNLIGHT_MEDIA_DIAG_PRELOADED_WAV=1` only in the diagnostic
Mina variant. For the replacement matrix run `tools/test_media_apps.py`
with `--accel kvm --cpus 2 --tracks WAV --mina TRACE_ELF --replacements 24
--capture-timeline` on the qualification ISO. Use a new artifact directory.
