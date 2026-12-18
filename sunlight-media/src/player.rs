//! High-level player API and bounded native playback worker.

use alloc::boxed::Box;
#[cfg(target_os = "none")]
use alloc::vec::Vec;
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering},
};

#[cfg(target_os = "none")]
use crate::{
    decoder::{
        AudioDecoder, NativeWavSource, ProbeDecoder, WavDecoder, WavSource, MAX_COMPRESSED_BYTES,
    },
    output::{AudioSink, PcmPacketizer, SunlightAudioSink},
    resampler::LinearResampler,
    state::{transition, PlaybackAction},
};
use crate::{
    error::{MediaError, MediaErrorKind},
    types::{AudioStreamInfo, MediaTime, PcmFormat, PlaybackState},
    visualization::{VisualizationFrame, MAX_VISUALIZATION_BINS},
};

const MAX_PATH_BYTES: usize = sunlight_libc::MAX_PATH - 1;
const COMMAND_NONE: u8 = 0;
const COMMAND_OPEN: u8 = 1;
const COMMAND_PLAY: u8 = 2;
const COMMAND_PAUSE: u8 = 3;
const COMMAND_STOP: u8 = 4;
const COMMAND_SEEK: u8 = 5;
const COMMAND_CLOSE: u8 = 7;
#[cfg(target_os = "none")]
const COMMAND_SHUTDOWN: u8 = 6;
#[cfg(target_os = "none")]
pub(crate) const NATIVE_AUDIO_TRACE: bool = option_env!("SUNLIGHT_MEDIA_AUDIO_TRACE").is_some();

#[cfg(any(target_os = "none", test))]
fn validate_output_contract(info: AudioStreamInfo) -> Result<(), MediaError> {
    if !(8_000..=192_000).contains(&info.sample_rate_hz)
        || !matches!(info.channels, 1 | 2)
        || info.sample_format != PcmFormat::Signed16LeInterleaved
    {
        return Err(MediaError::new(
            MediaErrorKind::UnsupportedSampleFormat,
            (info.sample_rate_hz / 100).saturating_add(info.channels as u32),
        ));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MediaSnapshot {
    /// Monotonically increasing source identity. Consumers use this to reject
    /// snapshots captured for a source that has since been replaced.
    pub generation: u64,
    pub state: PlaybackState,
    pub position: MediaTime,
    /// Increments after the worker finishes an explicit seek.
    pub seek_epoch: u64,
    pub stream: Option<AudioStreamInfo>,
    pub volume: u8,
    pub error: Option<MediaError>,
    pub visualization: VisualizationFrame,
}

struct PathSlot {
    bytes: [u8; MAX_PATH_BYTES],
    len: usize,
}

struct Shared {
    command: AtomicU8,
    command_locked: AtomicBool,
    generation: AtomicU64,
    state: AtomicU8,
    error: AtomicU8,
    error_detail: AtomicU64,
    position_ms: AtomicU64,
    seek_epoch: AtomicU64,
    duration_ms: AtomicU64,
    duration_known: AtomicBool,
    rate_hz: AtomicU64,
    channels: AtomicU8,
    seekable: AtomicBool,
    seek_ms: AtomicU64,
    volume: AtomicU8,
    path_locked: AtomicBool,
    path: UnsafeCell<PathSlot>,
    visualization_len: AtomicU8,
    visualization: [AtomicU8; MAX_VISUALIZATION_BINS],
    #[cfg(target_os = "none")]
    done: AtomicBool,
    #[cfg(target_os = "none")]
    closing: alloc::sync::Arc<AtomicBool>,
}

// SAFETY: `path` is accessed only while `path_locked` is held. Every other
// field is atomic and the allocation stays pinned for the worker lifetime.
unsafe impl Sync for Shared {}

impl Shared {
    fn new() -> Self {
        Self {
            command: AtomicU8::new(COMMAND_NONE),
            command_locked: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            state: AtomicU8::new(PlaybackState::Idle as u8),
            error: AtomicU8::new(MediaErrorKind::None as u8),
            error_detail: AtomicU64::new(0),
            position_ms: AtomicU64::new(0),
            seek_epoch: AtomicU64::new(0),
            duration_ms: AtomicU64::new(0),
            duration_known: AtomicBool::new(false),
            rate_hz: AtomicU64::new(0),
            channels: AtomicU8::new(0),
            seekable: AtomicBool::new(false),
            seek_ms: AtomicU64::new(0),
            volume: AtomicU8::new(68),
            path_locked: AtomicBool::new(false),
            path: UnsafeCell::new(PathSlot {
                bytes: [0; MAX_PATH_BYTES],
                len: 0,
            }),
            visualization_len: AtomicU8::new(0),
            visualization: core::array::from_fn(|_| AtomicU8::new(0)),
            #[cfg(target_os = "none")]
            done: AtomicBool::new(false),
            #[cfg(target_os = "none")]
            closing: alloc::sync::Arc::new(AtomicBool::new(false)),
        }
    }

    #[cfg(target_os = "none")]
    fn publish_error(&self, error: MediaError) {
        self.error_detail
            .store(error.detail as u64, Ordering::Release);
        self.error.store(error.kind as u8, Ordering::Release);
        self.state
            .store(PlaybackState::Error as u8, Ordering::Release);
    }

    #[cfg(target_os = "none")]
    fn clear_error(&self) {
        self.error
            .store(MediaErrorKind::None as u8, Ordering::Release);
        self.error_detail.store(0, Ordering::Release);
    }

    #[cfg(target_os = "none")]
    fn publish_stream(&self, info: AudioStreamInfo) {
        self.rate_hz
            .store(info.sample_rate_hz as u64, Ordering::Release);
        self.channels.store(info.channels, Ordering::Release);
        self.seekable.store(info.seekable, Ordering::Release);
        if let Some(duration) = info.duration {
            self.duration_ms
                .store(duration.as_millis(), Ordering::Release);
            self.duration_known.store(true, Ordering::Release);
        } else {
            self.duration_known.store(false, Ordering::Release);
            self.duration_ms.store(0, Ordering::Release);
        }
    }

    #[cfg(target_os = "none")]
    fn publish_visualization(&self, frame: &VisualizationFrame) {
        for (target, value) in self.visualization.iter().zip(frame.bins.iter()) {
            target.store(*value, Ordering::Relaxed);
        }
        self.visualization_len.store(frame.len, Ordering::Release);
    }

    #[cfg(target_os = "none")]
    fn clear_visualization(&self) {
        for target in &self.visualization {
            target.store(0, Ordering::Relaxed);
        }
        self.visualization_len.store(0, Ordering::Release);
    }
}

pub struct MediaPlayer {
    shared: Option<Box<Shared>>,
    #[cfg(target_os = "none")]
    _worker: Option<sunlight_libc::thread::JoinHandle>,
}

impl MediaPlayer {
    pub fn new() -> Self {
        let shared = Box::new(Shared::new());
        #[cfg(target_os = "none")]
        let worker = {
            let ptr = (&*shared as *const Shared).cast_mut().cast::<u8>();
            match unsafe { sunlight_libc::thread::spawn(worker_entry, ptr) } {
                Ok(handle) => Some(handle),
                Err(_) => {
                    shared.publish_error(MediaError::new(MediaErrorKind::Worker, 1));
                    None
                }
            }
        };
        Self {
            shared: Some(shared),
            #[cfg(target_os = "none")]
            _worker: worker,
        }
    }

    fn shared(&self) -> &Shared {
        self.shared.as_deref().expect("media shared state")
    }

    pub fn command_pending(&self) -> bool {
        self.shared().command.load(Ordering::Acquire) != COMMAND_NONE
    }

    fn command(&self, command: u8) -> Result<(), MediaError> {
        #[cfg(target_os = "none")]
        if self._worker.is_none() {
            return Err(MediaError::new(MediaErrorKind::Worker, 1));
        }
        let shared = self.shared();
        if shared
            .command_locked
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            return Err(MediaError::new(MediaErrorKind::Busy, command as u32));
        }
        let result = shared
            .command
            .compare_exchange(COMMAND_NONE, command, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|_| MediaError::new(MediaErrorKind::Busy, command as u32));
        shared.command_locked.store(false, Ordering::Release);
        result
    }

    pub fn snapshot(&self) -> MediaSnapshot {
        let shared = self.shared();
        // Observe the acknowledgement before the position it publishes.
        let seek_epoch = shared.seek_epoch.load(Ordering::Acquire);
        let position_ms = shared.position_ms.load(Ordering::Acquire);
        let rate_hz = shared.rate_hz.load(Ordering::Acquire) as u32;
        let channels = shared.channels.load(Ordering::Acquire);
        let stream = (rate_hz != 0 && channels != 0).then(|| AudioStreamInfo {
            sample_rate_hz: rate_hz,
            channels,
            sample_format: PcmFormat::Signed16LeInterleaved,
            duration: shared
                .duration_known
                .load(Ordering::Acquire)
                .then(|| MediaTime::from_millis(shared.duration_ms.load(Ordering::Acquire))),
            seekable: shared.seekable.load(Ordering::Acquire),
        });
        let kind = MediaErrorKind::from_u8(shared.error.load(Ordering::Acquire));
        let mut visualization = VisualizationFrame::empty();
        visualization.len = shared
            .visualization_len
            .load(Ordering::Acquire)
            .min(MAX_VISUALIZATION_BINS as u8);
        for (target, source) in visualization
            .bins
            .iter_mut()
            .zip(shared.visualization.iter())
        {
            *target = source.load(Ordering::Relaxed);
        }
        MediaSnapshot {
            generation: shared.generation.load(Ordering::Acquire),
            state: PlaybackState::from_u8(shared.state.load(Ordering::Acquire)),
            position: MediaTime::from_millis(position_ms),
            seek_epoch,
            stream,
            volume: shared.volume.load(Ordering::Acquire).min(100),
            error: (kind != MediaErrorKind::None)
                .then(|| MediaError::new(kind, shared.error_detail.load(Ordering::Acquire) as u32)),
            visualization,
        }
    }

    pub fn open(&mut self, path: &str) -> Result<(), MediaError> {
        #[cfg(target_os = "none")]
        if self._worker.is_none() {
            return Err(MediaError::new(MediaErrorKind::Worker, 1));
        }
        if path.is_empty() || path.len() > MAX_PATH_BYTES || path.as_bytes().contains(&0) {
            return Err(MediaError::new(MediaErrorKind::FileOpen, 1));
        }
        let shared = self.shared();
        if PlaybackState::from_u8(shared.state.load(Ordering::Acquire)) == PlaybackState::Loading {
            return Err(MediaError::new(MediaErrorKind::Busy, COMMAND_OPEN as u32));
        }
        if shared
            .command_locked
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            return Err(MediaError::new(MediaErrorKind::Busy, COMMAND_OPEN as u32));
        }
        if shared.command.load(Ordering::Acquire) != COMMAND_NONE {
            shared.command_locked.store(false, Ordering::Release);
            return Err(MediaError::new(MediaErrorKind::Busy, COMMAND_OPEN as u32));
        }
        if shared
            .path_locked
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            shared.command_locked.store(false, Ordering::Release);
            return Err(MediaError::new(MediaErrorKind::Busy, COMMAND_OPEN as u32));
        }
        // SAFETY: this thread owns `path_locked` until the release below.
        unsafe {
            let slot = &mut *shared.path.get();
            slot.bytes[..path.len()].copy_from_slice(path.as_bytes());
            slot.len = path.len();
        }
        // Publish Loading synchronously. This closes the small window in which
        // a second Open could replace the path slot before the worker copied it
        // and gives clients an immediate, authoritative control state.
        shared.generation.fetch_add(1, Ordering::AcqRel);
        shared
            .error
            .store(MediaErrorKind::None as u8, Ordering::Release);
        shared.error_detail.store(0, Ordering::Release);
        shared.position_ms.store(0, Ordering::Release);
        shared.duration_ms.store(0, Ordering::Release);
        shared.duration_known.store(false, Ordering::Release);
        shared.rate_hz.store(0, Ordering::Release);
        shared.channels.store(0, Ordering::Release);
        shared.seekable.store(false, Ordering::Release);
        shared
            .state
            .store(PlaybackState::Loading as u8, Ordering::Release);
        shared.path_locked.store(false, Ordering::Release);
        shared.command.store(COMMAND_OPEN, Ordering::Release);
        shared.command_locked.store(false, Ordering::Release);
        Ok(())
    }

    pub fn play(&mut self) -> Result<(), MediaError> {
        self.command(COMMAND_PLAY)
    }

    pub fn pause(&mut self) -> Result<(), MediaError> {
        self.command(COMMAND_PAUSE)
    }

    pub fn stop(&mut self) -> Result<(), MediaError> {
        self.command(COMMAND_STOP)
    }

    /// Release the loaded source and audio handle after discarding a document.
    pub fn close(&mut self) -> Result<(), MediaError> {
        self.command(COMMAND_CLOSE)
    }

    pub fn seek(&mut self, position: MediaTime) -> Result<(), MediaError> {
        #[cfg(target_os = "none")]
        if self._worker.is_none() {
            return Err(MediaError::new(MediaErrorKind::Worker, 1));
        }
        let shared = self.shared();
        if shared
            .command_locked
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            return Err(MediaError::new(MediaErrorKind::Busy, COMMAND_SEEK as u32));
        }
        if shared.command.load(Ordering::Acquire) != COMMAND_NONE {
            shared.command_locked.store(false, Ordering::Release);
            return Err(MediaError::new(MediaErrorKind::Busy, COMMAND_SEEK as u32));
        }
        shared
            .seek_ms
            .store(position.as_millis(), Ordering::Release);
        shared.command.store(COMMAND_SEEK, Ordering::Release);
        shared.command_locked.store(false, Ordering::Release);
        Ok(())
    }

    pub fn set_volume(&mut self, volume: u8) -> Result<(), MediaError> {
        if volume > 100 {
            return Err(MediaError::new(MediaErrorKind::InvalidState, 100));
        }
        self.shared().volume.store(volume, Ordering::Release);
        Ok(())
    }
}

impl Default for MediaPlayer {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for MediaPlayer {
    fn drop(&mut self) {
        #[cfg(target_os = "none")]
        if self._worker.is_some() {
            self.shared().closing.store(true, Ordering::Release);
            self.shared()
                .state
                .store(PlaybackState::Idle as u8, Ordering::Release);
            if NATIVE_AUDIO_TRACE {
                sunlight_ipc::debug_log(&alloc::format!(
                    "[MEDIA][cancel] at_ms={}\n",
                    sunlight_ipc::monotonic_millis()
                ));
            }
            let deadline = sunlight_ipc::monotonic_millis().saturating_add(2_000);
            while self.command(COMMAND_SHUTDOWN).is_err()
                && sunlight_ipc::monotonic_millis() < deadline
            {
                sunlight_ipc::process_yield();
            }
            while !self.shared().done.load(Ordering::Acquire)
                && sunlight_ipc::monotonic_millis() < deadline
            {
                sunlight_ipc::process_yield();
            }
            if !self.shared().done.load(Ordering::Acquire) {
                if let Some(shared) = self.shared.take() {
                    let _ = Box::leak(shared);
                }
            }
        }
    }
}

/// Buffered compressed sources retain their original bound; PCM WAV sources
/// use a file descriptor and the same decoder, resampler, and audiod sink.
#[cfg(target_os = "none")]
struct LoadedMedia {
    decoder: LoadedDecoder,
    _source: Option<Box<[u8]>>,
    info: AudioStreamInfo,
}

#[cfg(target_os = "none")]
enum LoadedDecoder {
    Buffered(ProbeDecoder<'static>),
    Wav(WavDecoder<NativeWavSource>),
}

#[cfg(target_os = "none")]
impl AudioDecoder for LoadedDecoder {
    fn stream_info(&self) -> AudioStreamInfo {
        match self {
            Self::Buffered(d) => d.stream_info(),
            Self::Wav(d) => d.stream_info(),
        }
    }
    fn decode(&mut self, output: &mut [i16]) -> Result<crate::decoder::DecodeChunk, MediaError> {
        match self {
            Self::Buffered(d) => d.decode(output),
            Self::Wav(d) => d.decode(output),
        }
    }
    fn seek(&mut self, position: MediaTime) -> Result<MediaTime, MediaError> {
        match self {
            Self::Buffered(d) => d.seek(position),
            Self::Wav(d) => d.seek(position),
        }
    }
}

#[cfg(target_os = "none")]
impl LoadedDecoder {
    fn wav_diagnostics(&self) -> Option<crate::decoder::WavDiagnostics> {
        match self {
            Self::Buffered(d) => d.wav_diagnostics(),
            Self::Wav(d) => Some(d.diagnostics()),
        }
    }
}

#[cfg(target_os = "none")]
impl LoadedMedia {
    fn open(path: &[u8; sunlight_libc::MAX_PATH]) -> Result<Self, MediaError> {
        let len = path
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(path.len());
        let mut file = NativeWavSource::open(&path[..len])?;
        let mut magic = [0u8; 4];
        file.read_at(0, &mut magic)?;
        if &magic == b"RIFF"
            && option_env!("SUNLIGHT_MEDIA_DIAG_PRELOADED_WAV") != Some("1")
        {
            let decoder = WavDecoder::open(file)?;
            let info = decoder.stream_info();
            return Ok(Self {
                decoder: LoadedDecoder::Wav(decoder),
                _source: None,
                info,
            });
        }
        drop(file);
        let source = read_source(path)?;
        if &magic == b"RIFF" {
            sunlight_ipc::debug_log("[MEDIA][diagnostic] preloaded WAV\n");
        }
        let slice = unsafe { core::slice::from_raw_parts(source.as_ptr(), source.len()) };
        let decoder = ProbeDecoder::open(slice)?;
        let info = decoder.stream_info();
        Ok(Self {
            decoder: LoadedDecoder::Buffered(decoder),
            _source: Some(source),
            info,
        })
    }
}

#[cfg(target_os = "none")]
extern "C" fn worker_entry(arg: *mut u8) -> *mut u8 {
    let shared = unsafe { &*(arg.cast::<Shared>()) };
    run_worker(shared);
    if NATIVE_AUDIO_TRACE {
        sunlight_ipc::debug_log(&alloc::format!(
            "[MEDIA][worker-exit] at_ms={}\n",
            sunlight_ipc::monotonic_millis()
        ));
    }
    shared.done.store(true, Ordering::Release);
    core::ptr::null_mut()
}

#[cfg(target_os = "none")]
fn run_worker(shared: &Shared) {
    // A timed kernel wait keeps the decoder off the run queue while idle.
    // Repeated ProcessYield calls incur the scheduler's short-burst penalty,
    // which can leave this worker under-prioritized when playback begins.
    let idle_endpoint = sunlight_ipc::endpoint_create();
    let mut loaded: Option<LoadedMedia> = None;
    let mut sink: Option<SunlightAudioSink> = None;
    let mut visualization = VisualizationFrame::empty();
    let mut first_pcm_generation = None;
    let mut resampler = LinearResampler::new(
        sunlight_audio::NATIVE_RATE_HZ,
        sunlight_audio::NATIVE_RATE_HZ,
    );
    let mut packetizer = PcmPacketizer::new();
    let mut decoded_frames = 0u64;
    let mut decoded_ms = 0u64;
    let mut decode_max_ms = 0u64;
    let mut next_trace_frame = 48_000u64;
    loop {
        // Keep the slot occupied through command completion. Clearing it at
        // dispatch let Open race an in-flight Play/Seek and observe the old
        // source's state after publishing the new generation.
        let command = shared.command.load(Ordering::Acquire);
        if command != COMMAND_NONE {
            let started = if NATIVE_AUDIO_TRACE {
                sunlight_ipc::monotonic_millis()
            } else {
                0
            };
            if command == COMMAND_SHUTDOWN {
                if let Some(output) = sink.as_mut() {
                    output.trace_close();
                    let _ = output.flush();
                }
                shared.command.store(COMMAND_NONE, Ordering::Release);
                if idle_endpoint.0 != u64::MAX {
                    sunlight_ipc::endpoint_destroy(idle_endpoint);
                }
                return;
            }
            let was_playing = PlaybackState::from_u8(shared.state.load(Ordering::Acquire))
                == PlaybackState::Playing;
            if let Err(error) = handle_command(command, shared, &mut loaded, &mut sink) {
                shared.publish_error(error);
            } else if command != COMMAND_PLAY || !was_playing {
                packetizer.clear();
                if command == COMMAND_OPEN {
                    resampler = LinearResampler::new(
                        loaded
                            .as_ref()
                            .map_or(sunlight_audio::NATIVE_RATE_HZ, |media| {
                                media.info.sample_rate_hz
                            }),
                        sunlight_audio::NATIVE_RATE_HZ,
                    );
                } else {
                    resampler.reset();
                }
            }
            if NATIVE_AUDIO_TRACE {
                sunlight_ipc::debug_log(&alloc::format!(
                    "[MEDIA][action] command={} state={:?} generation={} seek_epoch={} position_ms={} command_ms={} duration_ms={}\n",
                    command,
                    PlaybackState::from_u8(shared.state.load(Ordering::Acquire)),
                    shared.generation.load(Ordering::Acquire),
                    shared.seek_epoch.load(Ordering::Acquire),
                    shared.position_ms.load(Ordering::Acquire),
                    sunlight_ipc::monotonic_millis().saturating_sub(started),
                    shared.duration_ms.load(Ordering::Acquire),
                ));
                decoded_frames = 0;
                decoded_ms = 0;
                decode_max_ms = 0;
                next_trace_frame = 48_000;
            }
            shared.command.store(COMMAND_NONE, Ordering::Release);
        }
        if PlaybackState::from_u8(shared.state.load(Ordering::Acquire)) != PlaybackState::Playing {
            if idle_endpoint.0 == u64::MAX {
                sunlight_ipc::process_yield();
            } else {
                let _ = sunlight_ipc::ipc_recv_timeout(idle_endpoint, 5);
            }
            continue;
        }
        let (Some(media), Some(output)) = (loaded.as_mut(), sink.as_mut()) else {
            shared.publish_error(MediaError::new(MediaErrorKind::InvalidState, 20));
            continue;
        };
        output.set_volume(shared.volume.load(Ordering::Acquire));
        let mut decoded = [0i16; 2048];
        let channels = media.info.channels as usize;
        let capacity = 1024usize.saturating_mul(channels).min(decoded.len());
        let decode_started = if NATIVE_AUDIO_TRACE {
            sunlight_ipc::monotonic_millis()
        } else {
            0
        };
        let result = match media.decoder.decode(&mut decoded[..capacity]) {
            Ok(result) => result,
            Err(error) => {
                let _ = output.flush();
                if PlaybackState::from_u8(shared.state.load(Ordering::Acquire))
                    == PlaybackState::Playing
                {
                    shared.publish_error(error);
                }
                continue;
            }
        };
        if shared.closing.load(Ordering::Acquire) {
            continue;
        }
        if NATIVE_AUDIO_TRACE {
            let elapsed = sunlight_ipc::monotonic_millis().saturating_sub(decode_started);
            decoded_frames += result.frames as u64;
            decoded_ms += elapsed;
            decode_max_ms = decode_max_ms.max(elapsed);
            if decoded_frames >= next_trace_frame || result.end_of_stream {
                let (read_count, read_max_ms) = match &media.decoder {
                    LoadedDecoder::Wav(decoder) => decoder.native_read_trace(),
                    LoadedDecoder::Buffered(_) => (0, 0),
                };
                sunlight_ipc::debug_log(&alloc::format!(
                    "[MEDIA][decode] generated_frames={decoded_frames} decode_ms={decoded_ms} decode_max_ms={decode_max_ms} wav_reads={read_count} wav_read_max_ms={read_max_ms}\n"
                ));
                next_trace_frame += 48_000;
            }
        }
        if result.frames != 0 {
            let mut visual_pcm = [0u8; sunlight_ipc::SHM_PAGE];
            for (index, frame) in decoded[..result.frames * channels]
                .chunks_exact(channels)
                .enumerate()
            {
                let left = frame[0].to_le_bytes();
                let right = frame[if channels == 1 { 0 } else { 1 }].to_le_bytes();
                visual_pcm[index * 4..index * 4 + 2].copy_from_slice(&left);
                visual_pcm[index * 4 + 2..index * 4 + 4].copy_from_slice(&right);
            }
            visualization
                .analyze_s16_stereo(&visual_pcm[..result.frames * 4], MAX_VISUALIZATION_BINS);
            shared.publish_visualization(&visualization);
            let mut last_consumed = None;
            let converted =
                resampler.process(&decoded[..result.frames * channels], channels, |frame| {
                    if let Some(consumed) = packetizer.push(frame, output)? {
                        last_consumed = Some(consumed);
                    }
                    Ok(())
                });
            if let Err(error) = converted {
                if shared.closing.load(Ordering::Acquire) {
                    continue;
                }
                let _ = output.flush();
                packetizer.clear();
                if PlaybackState::from_u8(shared.state.load(Ordering::Acquire))
                    == PlaybackState::Playing
                {
                    shared.publish_error(error);
                }
                continue;
            }
            if let Some(consumed) = last_consumed {
                shared.position_ms.store(
                    MediaTime::from_frames(consumed, sunlight_audio::NATIVE_RATE_HZ).as_millis(),
                    Ordering::Release,
                );
                let generation = shared.generation.load(Ordering::Acquire);
                if first_pcm_generation != Some(generation) {
                    log_first_pcm(
                        &decoded[..result.frames * channels],
                        result.frames,
                        consumed,
                    );
                    first_pcm_generation = Some(generation);
                }
            }
        }
        if result.end_of_stream {
            let completed = resampler
                .finish(|frame| {
                    packetizer.push(frame, output)?;
                    Ok(())
                })
                .and_then(|_| packetizer.finish(output).map(|_| ()));
            if let Err(error) = completed {
                if shared.closing.load(Ordering::Acquire) {
                    continue;
                }
                let _ = output.flush();
                shared.publish_error(error);
                continue;
            }
            match output.drain() {
                Ok(consumed) => {
                    shared.position_ms.store(
                        MediaTime::from_frames(consumed, sunlight_audio::NATIVE_RATE_HZ)
                            .as_millis(),
                        Ordering::Release,
                    );
                    let next = transition(PlaybackState::Playing, PlaybackAction::End)
                        .unwrap_or(PlaybackState::Error);
                    if shared
                        .state
                        .compare_exchange(
                            PlaybackState::Playing as u8,
                            next as u8,
                            Ordering::AcqRel,
                            Ordering::Acquire,
                        )
                        .is_ok()
                    {
                        shared.clear_visualization();
                        log_eof(media.info, consumed);
                    }
                }
                Err(error) => {
                    if shared.closing.load(Ordering::Acquire) {
                        continue;
                    }
                    let _ = output.flush();
                    shared.publish_error(error);
                }
            }
        }
    }
}

#[cfg(target_os = "none")]
fn handle_command(
    command: u8,
    shared: &Shared,
    loaded: &mut Option<LoadedMedia>,
    sink: &mut Option<SunlightAudioSink>,
) -> Result<(), MediaError> {
    match command {
        COMMAND_CLOSE => {
            if let Some(output) = sink.as_mut() {
                output.flush()?;
            }
            *loaded = None;
            *sink = None;
            shared.clear_error();
            shared.clear_visualization();
            shared.position_ms.store(0, Ordering::Release);
            shared.rate_hz.store(0, Ordering::Release);
            shared.channels.store(0, Ordering::Release);
            shared
                .state
                .store(PlaybackState::Idle as u8, Ordering::Release);
            Ok(())
        }
        COMMAND_OPEN => {
            // Only the playback worker owns the stream clock. Stopping it in
            // open() could reset audiod while this worker was pacing a write,
            // leaving the writer waiting forever for frames that were erased.
            if let Some(output) = sink.as_mut() {
                output.flush()?;
            }
            *loaded = None;
            *sink = None;
            shared.clear_error();
            shared.clear_visualization();
            shared.position_ms.store(0, Ordering::Release);
            shared.rate_hz.store(0, Ordering::Release);
            shared.channels.store(0, Ordering::Release);
            let current = PlaybackState::from_u8(shared.state.load(Ordering::Acquire));
            let loading = transition(current, PlaybackAction::BeginOpen)?;
            shared.state.store(loading as u8, Ordering::Release);
            let path = copy_path(shared)?;
            let media = LoadedMedia::open(&path)?;
            validate_output_contract(media.info)?;
            log_opened_media(&media);
            let mut output = SunlightAudioSink::open(shared.volume.load(Ordering::Acquire))?;
            output.cancel_on_close(alloc::sync::Arc::clone(&shared.closing));
            log_output_contract(media.info);
            shared.publish_stream(media.info);
            *loaded = Some(media);
            *sink = Some(output);
            let ready = transition(loading, PlaybackAction::LoadReady)?;
            shared.state.store(ready as u8, Ordering::Release);
            Ok(())
        }
        COMMAND_PLAY => {
            let current = PlaybackState::from_u8(shared.state.load(Ordering::Acquire));
            let next = transition(current, PlaybackAction::Play)?;
            match current {
                PlaybackState::Ready | PlaybackState::Paused => {}
                PlaybackState::Ended => {
                    let media = loaded
                        .as_mut()
                        .ok_or_else(|| MediaError::new(MediaErrorKind::InvalidState, 30))?;
                    media.decoder.seek(MediaTime::ZERO)?;
                    sink.as_mut()
                        .ok_or_else(|| MediaError::new(MediaErrorKind::InvalidState, 31))?
                        .flush()?;
                    sink.as_mut()
                        .ok_or_else(|| MediaError::new(MediaErrorKind::InvalidState, 32))?
                        .set_position_frames(0);
                    shared.position_ms.store(0, Ordering::Release);
                }
                PlaybackState::Playing => {}
                _ => {}
            }
            shared.state.store(next as u8, Ordering::Release);
            Ok(())
        }
        COMMAND_PAUSE => {
            if PlaybackState::from_u8(shared.state.load(Ordering::Acquire))
                != PlaybackState::Playing
            {
                return Ok(());
            }
            let media = loaded
                .as_mut()
                .ok_or_else(|| MediaError::new(MediaErrorKind::InvalidState, 33))?;
            let output = sink
                .as_mut()
                .ok_or_else(|| MediaError::new(MediaErrorKind::InvalidState, 34))?;
            output.flush()?;
            let consumed = output.position_frames()?;
            let position = MediaTime::from_frames(consumed, sunlight_audio::NATIVE_RATE_HZ);
            let actual = media.decoder.seek(position)?;
            output.set_position_frames(actual.frames_at(sunlight_audio::NATIVE_RATE_HZ));
            shared.clear_visualization();
            shared
                .position_ms
                .store(actual.as_millis(), Ordering::Release);
            let next = transition(PlaybackState::Playing, PlaybackAction::Pause)?;
            shared.state.store(next as u8, Ordering::Release);
            Ok(())
        }
        COMMAND_STOP => {
            if let Some(output) = sink.as_mut() {
                output.flush()?;
                output.set_position_frames(0);
            }
            if let Some(media) = loaded.as_mut() {
                media.decoder.seek(MediaTime::ZERO)?;
                shared.position_ms.store(0, Ordering::Release);
                shared.clear_visualization();
                let current = PlaybackState::from_u8(shared.state.load(Ordering::Acquire));
                let next = transition(current, PlaybackAction::Stop { loaded: true })?;
                shared.state.store(next as u8, Ordering::Release);
            } else {
                let current = PlaybackState::from_u8(shared.state.load(Ordering::Acquire));
                let next = transition(current, PlaybackAction::Stop { loaded: false })?;
                shared.state.store(next as u8, Ordering::Release);
            }
            Ok(())
        }
        COMMAND_SEEK => {
            let state = PlaybackState::from_u8(shared.state.load(Ordering::Acquire));
            let resume = state == PlaybackState::Playing;
            let media = loaded
                .as_mut()
                .ok_or_else(|| MediaError::new(MediaErrorKind::InvalidState, 35))?;
            let output = sink
                .as_mut()
                .ok_or_else(|| MediaError::new(MediaErrorKind::InvalidState, 36))?;
            output.flush()?;
            let target = MediaTime::from_millis(shared.seek_ms.load(Ordering::Acquire));
            let actual = media.decoder.seek(target)?;
            output.set_position_frames(actual.frames_at(sunlight_audio::NATIVE_RATE_HZ));
            shared
                .position_ms
                .store(actual.as_millis(), Ordering::Release);
            shared.seek_epoch.fetch_add(1, Ordering::AcqRel);
            let next = transition(state, PlaybackAction::SeekComplete { resume })?;
            shared.state.store(next as u8, Ordering::Release);
            Ok(())
        }
        _ => Err(MediaError::new(
            MediaErrorKind::InvalidState,
            command as u32,
        )),
    }
}

#[cfg(target_os = "none")]
fn debug_log_u64(mut value: u64) {
    if value == 0 {
        sunlight_ipc::debug_log("0");
        return;
    }
    let mut reversed = [0u8; 20];
    let mut len = 0usize;
    while value != 0 {
        reversed[len] = b'0' + (value % 10) as u8;
        value /= 10;
        len += 1;
    }
    let mut output = [0u8; 20];
    for index in 0..len {
        output[index] = reversed[len - index - 1];
    }
    if let Ok(text) = core::str::from_utf8(&output[..len]) {
        sunlight_ipc::debug_log(text);
    }
}

#[cfg(target_os = "none")]
fn log_opened_media(media: &LoadedMedia) {
    let Some(wav) = media.decoder.wav_diagnostics() else {
        return;
    };
    sunlight_ipc::debug_log("[MEDIA][wav-open] encoding=pcm-s16le rate_hz=");
    debug_log_u64(media.info.sample_rate_hz as u64);
    sunlight_ipc::debug_log(" channels=");
    debug_log_u64(media.info.channels as u64);
    sunlight_ipc::debug_log(" bits=16 data_offset=");
    debug_log_u64(wav.data_offset as u64);
    sunlight_ipc::debug_log(" data_bytes=");
    debug_log_u64(wav.data_bytes as u64);
    sunlight_ipc::debug_log(" total_frames=");
    debug_log_u64(wav.total_frames);
    sunlight_ipc::debug_log(" duration_ms=");
    debug_log_u64(media.info.duration.unwrap_or(MediaTime::ZERO).as_millis());
    sunlight_ipc::debug_log("\n");
}

#[cfg(target_os = "none")]
fn log_output_contract(info: AudioStreamInfo) {
    sunlight_ipc::debug_log("[MEDIA][format] input_rate_hz=");
    debug_log_u64(info.sample_rate_hz as u64);
    sunlight_ipc::debug_log(" input_channels=");
    debug_log_u64(info.channels as u64);
    sunlight_ipc::debug_log(" output_rate_hz=");
    debug_log_u64(sunlight_audio::NATIVE_RATE_HZ as u64);
    sunlight_ipc::debug_log(" output_channels=2 period_frames=");
    debug_log_u64(crate::output::PERIOD_FRAMES as u64);
    sunlight_ipc::debug_log(" startup_buffer_ms=");
    debug_log_u64(
        crate::output::STARTUP_PERIODS as u64 * crate::output::PERIOD_FRAMES as u64 * 1000
            / sunlight_audio::NATIVE_RATE_HZ as u64,
    );
    sunlight_ipc::debug_log(" target_buffer_ms=");
    debug_log_u64(
        8 * crate::output::PERIOD_FRAMES as u64 * 1000 / sunlight_audio::NATIVE_RATE_HZ as u64,
    );
    sunlight_ipc::debug_log("\n");
}

#[cfg(target_os = "none")]
fn log_first_pcm(samples: &[i16], frame_count: usize, consumed_frames: u64) {
    let min = samples.iter().copied().min().unwrap_or(0);
    let max = samples.iter().copied().max().unwrap_or(0);
    let peak = samples
        .iter()
        .map(|sample| sample.unsigned_abs())
        .max()
        .unwrap_or(0);
    sunlight_ipc::debug_log("[MEDIA][pcm-first] frame_count=");
    debug_log_u64(frame_count as u64);
    sunlight_ipc::debug_log(" sample_count=");
    debug_log_u64(samples.len() as u64);
    sunlight_ipc::debug_log(" byte_count=");
    debug_log_u64((samples.len() * 2) as u64);
    sunlight_ipc::debug_log(" nonzero=");
    debug_log_u64(samples.iter().filter(|sample| **sample != 0).count() as u64);
    sunlight_ipc::debug_log(" min=");
    debug_log_i64(min as i64);
    sunlight_ipc::debug_log(" max=");
    debug_log_i64(max as i64);
    sunlight_ipc::debug_log(" peak=");
    debug_log_u64(peak as u64);
    sunlight_ipc::debug_log(" consumed_frames=");
    debug_log_u64(consumed_frames);
    sunlight_ipc::debug_log(" sink=48000Hz/s16le/stereo\n");
}

#[cfg(target_os = "none")]
fn debug_log_i64(value: i64) {
    if value < 0 {
        sunlight_ipc::debug_log("-");
        debug_log_u64(value.unsigned_abs());
    } else {
        debug_log_u64(value as u64);
    }
}

#[cfg(target_os = "none")]
fn log_eof(info: AudioStreamInfo, consumed_frames: u64) {
    sunlight_ipc::debug_log("[MEDIA][eof] consumed_frames=");
    debug_log_u64(consumed_frames);
    sunlight_ipc::debug_log(" position_ms=");
    debug_log_u64(
        MediaTime::from_frames(consumed_frames, sunlight_audio::NATIVE_RATE_HZ).as_millis(),
    );
    sunlight_ipc::debug_log(" duration_ms=");
    debug_log_u64(info.duration.unwrap_or(MediaTime::ZERO).as_millis());
    sunlight_ipc::debug_log(" state=Ended\n");
}

#[cfg(target_os = "none")]
fn copy_path(shared: &Shared) -> Result<[u8; sunlight_libc::MAX_PATH], MediaError> {
    while shared
        .path_locked
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        sunlight_ipc::process_yield();
    }
    let mut path = [0u8; sunlight_libc::MAX_PATH];
    // SAFETY: worker owns `path_locked`.
    let slot = unsafe { &*shared.path.get() };
    if slot.len == 0 || slot.len > MAX_PATH_BYTES {
        shared.path_locked.store(false, Ordering::Release);
        return Err(MediaError::new(MediaErrorKind::FileOpen, 2));
    }
    path[..slot.len].copy_from_slice(&slot.bytes[..slot.len]);
    shared.path_locked.store(false, Ordering::Release);
    Ok(path)
}

#[cfg(target_os = "none")]
fn read_source(path: &[u8; sunlight_libc::MAX_PATH]) -> Result<Box<[u8]>, MediaError> {
    let len = path
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(path.len());
    let fd = sunlight_libc::open(&path[..len])
        .map_err(|_| MediaError::new(MediaErrorKind::FileOpen, 3))?;
    let size = match sunlight_libc::lseek(fd, 0, sunlight_libc::SEEK_END) {
        Ok(size) if size > 0 && size <= MAX_COMPRESSED_BYTES as u64 => size as usize,
        Ok(_) => {
            let _ = sunlight_libc::close(fd);
            return Err(MediaError::new(MediaErrorKind::SourceTooLarge, 1));
        }
        Err(_) => {
            let _ = sunlight_libc::close(fd);
            return Err(MediaError::new(MediaErrorKind::FileRead, 1));
        }
    };
    if sunlight_libc::lseek(fd, 0, sunlight_libc::SEEK_SET).is_err() {
        let _ = sunlight_libc::close(fd);
        return Err(MediaError::new(MediaErrorKind::FileRead, 2));
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(size)
        .map_err(|_| MediaError::new(MediaErrorKind::SourceTooLarge, 2))?;
    bytes.resize(size, 0);
    let mut offset = 0usize;
    while offset < size {
        match sunlight_libc::read(fd, &mut bytes[offset..]) {
            Ok(0) => break,
            Ok(count) => offset = offset.saturating_add(count),
            Err(_) => {
                let _ = sunlight_libc::close(fd);
                return Err(MediaError::new(MediaErrorKind::FileRead, 3));
            }
        }
    }
    let _ = sunlight_libc::close(fd);
    if offset != size {
        return Err(MediaError::new(MediaErrorKind::FileRead, 4));
    }
    Ok(bytes.into_boxed_slice())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_defaults_are_idle_and_empty() {
        let player = MediaPlayer::new();
        let snapshot = player.snapshot();
        assert_eq!(snapshot.state, PlaybackState::Idle);
        assert!(snapshot.stream.is_none());
        assert!(snapshot.error.is_none());
        assert_eq!(snapshot.generation, 0);
        assert_eq!(snapshot.volume, 68);
    }

    #[test]
    fn commands_are_bounded_to_one_pending_update() {
        let mut player = MediaPlayer::new();
        assert!(player.play().is_ok());
        assert_eq!(player.pause().unwrap_err().kind, MediaErrorKind::Busy);
    }

    #[test]
    fn open_immediately_publishes_loading_and_rejects_replacement_race() {
        let mut player = MediaPlayer::new();
        player.open("/music/one.ogg").unwrap();
        let snapshot = player.snapshot();
        assert_eq!(snapshot.state, PlaybackState::Loading);
        assert_eq!(snapshot.generation, 1);
        assert_eq!(
            player.open("/music/two.ogg").unwrap_err().kind,
            MediaErrorKind::Busy
        );
    }

    #[test]
    fn common_non_native_sample_rate_is_accepted_but_invalid_rate_is_rejected() {
        let info = AudioStreamInfo {
            sample_rate_hz: 44_100,
            channels: 2,
            sample_format: PcmFormat::Signed16LeInterleaved,
            duration: Some(MediaTime::from_millis(194_704)),
            seekable: true,
        };
        assert!(validate_output_contract(info).is_ok());
        let error = validate_output_contract(AudioStreamInfo {
            sample_rate_hz: 0,
            ..info
        })
        .unwrap_err();
        assert_eq!(error.kind, MediaErrorKind::UnsupportedSampleFormat);
    }
}
