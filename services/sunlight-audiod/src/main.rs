//! audiod — SunlightOS system playback service (`audio.v1`).
//!
//! Owns master volume/mute, the single output stream, and the HDA driver.
//! Applications never program PCI or DMA; they talk to this service.

#![no_std]
#![no_main]

use sunlight_audio::{
    effective_system_gain,
    es1371::Es1371CaptureSource,
    hda::{ENGINE_PERIOD_BYTES, ENGINE_PERIOD_COUNT, PERIOD_FRAME_COUNT},
    pcm::{validate_pcm, AudioBuffer, AudioFormat, MAX_PCM_BYTES, NATIVE_RATE_HZ},
    render_persisted_buf, AudioDeviceState, AudioError, AudioPlayback, MasterVolume,
    OutputDeviceKind, PersistedAudio, SystemSoundSettings,
};
use sunlight_audiod::{
    capture::{valid_open_request, CaptureQueue, CaptureState, CAPTURE_PERIOD_BYTES},
    decode_system_sound_request, restore_audio_settings, PcmQueue, QueuedSystemSound,
    StreamProgressTracker, SystemSoundEnqueue, SystemSoundMode, SystemSoundQueue, DEFAULT_TONE_HZ,
    DEFAULT_TONE_MS,
};
use sunlight_ipc::{
    debug_log, endpoint_create, es1371_info, es1371_set_state, hda_info, ipc_recv_timeout,
    ipc_reply_result, ipc_try_recv, monotonic_millis, nameserver_register, pack_audio_status,
    pack_audio_stream_status, shm_free, shm_map, AudioStatus, AudiodMsg, IpcMsg,
};
use sunlight_libc as libc;

mod system_assets;

const CONFIG_PATH: &str = "/root/.config/sunlight/audio.toml";
const CONFIG_TMP_PATH: &str = "/root/.config/sunlight/audio.toml.tmp";
const ENGINE_WAIT_MS: u64 = 8;
const TONE_DEFAULT_FRAMES: u32 = NATIVE_RATE_HZ; // 1 second
const DMA_FIRST_LOG_FRAMES: u64 = NATIVE_RATE_HZ as u64 / 2;
const DMA_STEADY_LOG_FRAMES: u64 = NATIVE_RATE_HZ as u64 * 60;
const IPC_DIAGNOSTICS: bool = option_env!("SUNLIGHT_AUDIO_IPC_DIAGNOSTICS").is_some();
const MEDIA_SETTLEMENT_TRACE: bool = option_env!("SUNLIGHT_MEDIA_SETTLEMENT_TRACE").is_some();
const OUTPUT_RETRY_MS: u64 = 250;

#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => {{
        use core::fmt::Write;
        let mut buf = heapless::String::<256>::new();
        let _ = write!(&mut buf, $($arg)*);
        debug_log(&buf);
    }};
}

struct ServiceState {
    volume: MasterVolume,
    device: Option<AudioPlayback>,
    capture: CaptureQueue,
    capture_state: CaptureState,
    capture_owner: Option<u64>,
    capture_monitor_only: bool,
    capture_last_request_ms: u64,
    capture_lost_base: u64,
    kind: OutputDeviceKind,
    vendor_id: u16,
    device_id: u16,
    queue: PcmQueue,
    queue_owner: Option<u64>,
    stream_underruns_base: u32,
    stream_progress: StreamProgressTracker,
    system_settings: SystemSoundSettings,
    system_queue: SystemSoundQueue,
    active_system_sound: Option<ActiveSystemSound>,
    sound_assets: [Option<&'static [u8]>; sunlight_audio::SYSTEM_SOUND_COUNT],
    tone_frames_left: u32,
    tone_phase: u32,
    tone_hz: u32,
    last_state: AudioDeviceState,
    last_dma_log_frames: u64,
    persist_dirty: bool,
    status_diag_count: u8,
    pcm_diag_count: u8,
    last_pump_ms: Option<u64>,
    late_ticks: u64,
    next_timing_log_ms: u64,
    pump_gap_max_ms: u64,
    last_starvation_log_ms: u64,
    last_logged_underruns: u32,
    next_output_probe_ms: u64,
    next_es1371_diag_ms: u64,
    es1371_diag_count: u8,
}

struct ActiveSystemSound {
    request: QueuedSystemSound,
    pcm: &'static [u8],
    offset: usize,
}

impl ServiceState {
    fn probe_output() -> (Option<AudioPlayback>, OutputDeviceKind, u16, u16, bool) {
        let mut device = None;
        let mut kind = OutputDeviceKind::None;
        let mut vendor_id = 0;
        let mut device_id = 0;
        let mut retry = true;

        if let Some(info) = es1371_info() {
            retry = false;
            vendor_id = info.vendor_id;
            device_id = info.device_id;
            kind = OutputDeviceKind::EnsoniqEs1371;
            match sunlight_audio::es1371::Es1371Playback::open() {
                Ok(mut es) => {
                    if let Err(err) = es.start() {
                        let _ = es1371_set_state(false);
                        serial_println!(
                            "[AUDIOD] ES1371 stream start failed stage={} code={}",
                            err.as_str(),
                            err as u8
                        );
                    } else {
                        match es.fill_silence_ready() {
                            Ok(_) if es1371_set_state(true) => {
                                serial_println!(
                                    "[ES1371] stream started {}Hz 16-bit stereo irq={}",
                                    NATIVE_RATE_HZ,
                                    es.irq()
                                );
                                device = Some(AudioPlayback::Es1371(es));
                            }
                            Ok(_) => {
                                es.stop();
                                serial_println!("[AUDIOD] ES1371 state publication failed");
                            }
                            Err(err) => {
                                let _ = es1371_set_state(false);
                                serial_println!(
                                    "[AUDIOD] ES1371 silence priming failed stage={} code={}",
                                    err.as_str(),
                                    err as u8
                                );
                            }
                        }
                    }
                }
                Err(err) => {
                    let _ = es1371_set_state(false);
                    serial_println!(
                        "[AUDIOD] ES1371 init failed stage={} code={}",
                        err.as_str(),
                        err as u8
                    );
                }
            }
        } else if let Some(info) = hda_info() {
            retry = false;
            vendor_id = info.vendor_id;
            device_id = info.device_id;
            kind = OutputDeviceKind::from_pci(vendor_id, device_id);
        }

        if device.is_none() {
            match sunlight_audio::hda::HdaPlayback::open() {
                Ok(mut hda) => {
                    let caps = hda.capabilities();
                    kind = caps.kind;
                    vendor_id = caps.vendor_id;
                    device_id = caps.device_id;
                    if let Err(err) = hda.start() {
                        serial_println!(
                            "[AUDIOD] stream start failed stage={} code={}",
                            err.as_str(),
                            err as u8
                        );
                    } else {
                        let _ = hda.fill_silence_ready();
                        serial_println!("[HDA] stream started {}Hz 16-bit stereo", NATIVE_RATE_HZ);
                        serial_println!(
                            "[HDA] input {}",
                            if hda.input_available() {
                                "detected"
                            } else {
                                "unavailable"
                            }
                        );
                        device = Some(AudioPlayback::Hda(hda));
                    }
                    serial_println!(
                        "[AUDIOD] output {} ({:04x}:{:04x})",
                        kind.as_str(),
                        vendor_id,
                        device_id
                    );
                }
                Err(sunlight_audio::hda::HdaError::NoDevice) => {}
                Err(err) => {
                    serial_println!(
                        "[AUDIOD] device init failed stage={} code={}",
                        err.as_str(),
                        err as u8
                    );
                }
            }
        }
        (device, kind, vendor_id, device_id, retry)
    }

    fn new() -> Self {
        let (volume, system_settings) = restore_audio_settings(load_config_text().as_deref());
        let (device, kind, vendor_id, device_id, retry) = Self::probe_output();
        let mut sound_assets = [None; sunlight_audio::SYSTEM_SOUND_COUNT];
        for sound in sunlight_audio::SystemSound::ALL {
            match system_assets::resolve(sound) {
                Ok(wav) => sound_assets[sound.index()] = Some(wav.pcm),
                Err(_) => serial_println!(
                    "[AUDIOD] invalid system sound id={} name={}",
                    sound as u16,
                    system_assets::asset_for(sound).canonical_name
                ),
            }
        }
        Self {
            volume,
            device,
            capture: CaptureQueue::new(),
            capture_state: CaptureState::Closed,
            capture_owner: None,
            capture_monitor_only: false,
            capture_last_request_ms: 0,
            capture_lost_base: 0,
            kind,
            vendor_id,
            device_id,
            queue: PcmQueue::new(),
            queue_owner: None,
            stream_underruns_base: 0,
            stream_progress: StreamProgressTracker::new(),
            system_settings,
            system_queue: SystemSoundQueue::new(),
            active_system_sound: None,
            sound_assets,
            tone_frames_left: 0,
            tone_phase: 0,
            tone_hz: DEFAULT_TONE_HZ,
            last_state: AudioDeviceState::Unavailable,
            last_dma_log_frames: 0,
            persist_dirty: false,
            status_diag_count: 0,
            pcm_diag_count: 0,
            last_pump_ms: None,
            late_ticks: 0,
            next_timing_log_ms: 0,
            pump_gap_max_ms: 0,
            last_starvation_log_ms: 0,
            last_logged_underruns: 0,
            next_output_probe_ms: if retry {
                monotonic_millis().saturating_add(OUTPUT_RETRY_MS)
            } else {
                u64::MAX
            },
            next_es1371_diag_ms: 0,
            es1371_diag_count: 0,
        }
    }

    fn reprobe_output(&mut self) {
        if self.device.is_some() || monotonic_millis() < self.next_output_probe_ms {
            return;
        }
        self.next_output_probe_ms = monotonic_millis().saturating_add(OUTPUT_RETRY_MS);
        let (device, kind, vendor_id, device_id, retry) = Self::probe_output();
        self.next_output_probe_ms = if retry {
            monotonic_millis().saturating_add(OUTPUT_RETRY_MS)
        } else {
            u64::MAX
        };
        if device.is_some() {
            self.device = device;
            self.kind = kind;
            self.vendor_id = vendor_id;
            self.device_id = device_id;
            serial_println!("[AUDIOD] output became available: {}", self.kind.as_str());
        }
    }

    fn state(&self) -> AudioDeviceState {
        match self.device.as_ref() {
            None => {
                if self.kind == OutputDeviceKind::None {
                    AudioDeviceState::Unavailable
                } else {
                    AudioDeviceState::Failed
                }
            }
            Some(dev) => {
                if self.tone_frames_left > 0
                    || self.active_system_sound.is_some()
                    || !self.system_queue.is_empty()
                    || !self.queue.is_empty()
                {
                    AudioDeviceState::Playing
                } else if dev.underruns() > 0 && !dev.state().is_usable() {
                    AudioDeviceState::Underrun
                } else {
                    dev.state()
                }
            }
        }
    }

    fn status(&self) -> AudioStatus {
        let played = self
            .device
            .as_ref()
            .map(|d| d.frames_played() as u32)
            .unwrap_or(0);
        let underruns = self.device.as_ref().map(|d| d.underruns()).unwrap_or(0);
        let usable = self.device.is_some();
        AudioStatus {
            state: self.state() as u8,
            volume: self.volume.volume(),
            muted: self.volume.muted(),
            last_nonzero: self.volume.last_nonzero(),
            sample_rate_hz: if usable { NATIVE_RATE_HZ } else { 0 },
            channels: if usable { 2 } else { 0 },
            bits: if usable { 16 } else { 0 },
            underruns,
            frames_played: played,
            system_sounds_enabled: self.system_settings.enabled,
            system_sounds_volume: self.system_settings.volume,
            system_sound_queue_len: self.system_queue.len().min(u8::MAX as usize) as u8,
        }
    }

    fn stream_underruns(&self) -> u32 {
        if self.queue_owner.is_none() {
            return 0;
        }
        self.device
            .as_ref()
            .map(|dev| dev.underruns().saturating_sub(self.stream_underruns_base))
            .unwrap_or(0)
    }

    fn start_tone(&mut self, freq_hz: u32, duration_ms: u32) -> bool {
        if self.device.is_none() {
            return false;
        }
        self.tone_hz = freq_hz;
        self.tone_phase = 0;
        self.tone_frames_left = ((NATIVE_RATE_HZ as u64 * duration_ms as u64) / 1000) as u32;
        if self.tone_frames_left == 0 {
            self.tone_frames_left = TONE_DEFAULT_FRAMES;
        }
        serial_println!("[AUDIOD] test-tone started {}Hz {}ms", freq_hz, duration_ms);
        true
    }

    fn pump(&mut self) {
        self.reprobe_output();
        let now = monotonic_millis();
        if self.capture_state == CaptureState::Running {
            if let Some(device) = self.device.as_mut() {
                let capture = &mut self.capture;
                if self.capture_monitor_only {
                    device.poll_capture(|bytes| capture.observe_level(bytes));
                } else {
                    device.poll_capture(|bytes| capture.push(bytes));
                }
            }
        }
        // A dead client cannot hold the microphone indefinitely. Active
        // readers and the Sound page refresh this lease on each request.
        if self.capture_owner.is_some() && now.saturating_sub(self.capture_last_request_ms) > 5_000
        {
            self.close_capture();
        }
        if let Some(previous) = self.last_pump_ms.replace(now) {
            let gap = now.saturating_sub(previous);
            self.pump_gap_max_ms = self.pump_gap_max_ms.max(gap);
            if gap > PERIOD_FRAME_COUNT as u64 * 1000 / NATIVE_RATE_HZ as u64 {
                self.late_ticks = self.late_ticks.saturating_add(1);
            }
        }
        // Catch up all free descriptors before sleeping or handling another
        // IPC request. Bound the burst so producers still get serviced.
        for _ in 0..ENGINE_PERIOD_COUNT {
            if !self.pump_period() {
                break;
            }
        }
        if option_env!("SUNLIGHT_UI_AUDIO_DIAGNOSTICS").is_some() && now >= self.next_timing_log_ms
        {
            serial_println!(
                "[AUDIOD][timing] late_ticks={} max_gap_ms={} queue_frames={} sound_queue={}",
                self.late_ticks,
                self.pump_gap_max_ms,
                self.queue.len() / 4,
                self.system_queue.len()
            );
            self.next_timing_log_ms = now.saturating_add(1000);
        }
        let underruns = self.stream_underruns();
        if self.queue_owner.is_some()
            && underruns > self.last_logged_underruns
            && now.saturating_sub(self.last_starvation_log_ms) >= 1_000
        {
            serial_println!(
                "[AUDIOD][starvation] timestamp_ms={} underruns={} poll_gap_max_ms={} queue_frames={}",
                now, underruns, self.pump_gap_max_ms, self.queue.len() / 4,
            );
            self.last_starvation_log_ms = now;
            self.last_logged_underruns = underruns;
            self.pump_gap_max_ms = 0;
        }
    }

    fn close_capture(&mut self) {
        if let Some(device) = self.device.as_mut() {
            device.stop_capture();
        }
        self.capture.clear();
        self.capture_owner = None;
        self.capture_monitor_only = false;
        self.capture_state = CaptureState::Closed;
    }

    fn pump_period(&mut self) -> bool {
        if self.tone_frames_left == 0 && self.active_system_sound.is_none() {
            self.activate_next_system_sound();
        }
        let Some(dev) = self.device.as_mut() else {
            return false;
        };
        // Retire old ownership before tagging freshly written descriptors.
        let progress = dev.poll_dma_progress_report();
        self.stream_progress.observe_dma(
            progress.first_completed_period as usize,
            progress.completed_periods as usize,
            progress.current_period as usize,
            progress.current_period_frames,
        );
        // Capture a bounded startup snapshot even when the ring is not full.
        // This distinguishes a DMA engine that never advances from a queue
        // or ownership problem without flooding the serial console.
        if self.es1371_diag_count < 8 {
            let now = monotonic_millis();
            if now >= self.next_es1371_diag_ms {
                if let Some(regs) = dev.es1371_dma_registers() {
                    serial_println!(
                        "[AUDIOD][es1371-state] frames={} current_period={} current_frames={} can_submit={} control={:#x} serial={:#x} dac2_size={:#x} dac2_count={:#x} adc_size={:#x} adc_count={:#x} status={:#x} acks={} capture_lost={} io_failed={}",
                        progress.total_frames,
                        progress.current_period,
                        progress.current_period_frames,
                        dev.can_submit_period(),
                        regs.control,
                        regs.serial,
                        regs.size,
                        regs.count,
                        regs.adc_size,
                        regs.adc_count,
                        regs.status,
                        regs.acknowledgements,
                        dev.capture_lost_periods(),
                        regs.io_failed,
                    );
                }
                self.es1371_diag_count += 1;
                self.next_es1371_diag_ms = now.saturating_add(250);
            }
        }
        if !dev.can_submit_period() {
            return false;
        }
        let vol = self.volume.effective();
        let mut tmp = [0u8; ENGINE_PERIOD_BYTES];
        let submitted = if self.tone_frames_left > 0 {
            match dev.fill_sine(&mut self.tone_phase, self.tone_hz, vol) {
                Ok(true) => {
                    self.stream_progress
                        .clear_period(dev.last_submitted_period());
                    self.tone_frames_left = self
                        .tone_frames_left
                        .saturating_sub(PERIOD_FRAME_COUNT as u32);
                    if self.tone_frames_left == 0 {
                        serial_println!("[AUDIOD] test-tone done");
                    }
                    true
                }
                Ok(false) => false,
                Err(_) => {
                    serial_println!("[AUDIOD] tone submit failed");
                    self.tone_frames_left = 0;
                    false
                }
            }
        } else if self.active_system_sound.is_some() || !self.queue.is_empty() {
            // Both inputs advance in the same DMA period. Never consume either
            // input until hardware accepted it, and tag only music frames.
            let music_bytes = self.queue.peek_into(&mut tmp);
            sunlight_audio::pcm::apply_gain_s16le(&mut tmp[..music_bytes], vol);
            let mut sound_bytes = 0;
            if let Some(active) = self.active_system_sound.as_ref() {
                sound_bytes = (active.pcm.len() - active.offset).min(ENGINE_PERIOD_BYTES);
                sunlight_audiod::mix_system_pcm(
                    &mut tmp,
                    &active.pcm[active.offset..active.offset + sound_bytes],
                    effective_system_gain(vol, self.system_settings.volume),
                );
            }
            match dev.fill_pcm(&tmp[..music_bytes.max(sound_bytes)], 100) {
                Ok(true) => {
                    let period = dev.last_submitted_period();
                    self.stream_progress.clear_period(period);
                    if let Some(owner) = self.queue_owner {
                        self.stream_progress
                            .tag_period(period, owner, music_bytes / 4);
                    }
                    self.queue.consume(music_bytes);
                    if let Some(active) = self.active_system_sound.as_mut() {
                        active.offset += sound_bytes;
                        if active.offset == active.pcm.len() {
                            self.active_system_sound = None;
                        }
                    }
                    true
                }
                Ok(false) => false,
                Err(_) => false,
            }
        } else if self.queue_owner.is_some() {
            // The media producer may deliver its next period shortly. Keep
            // free descriptors silent but writable until their DMA deadline.
            dev.prime_free_silence();
            false
        } else {
            let filled = dev.fill_silence_ready().unwrap_or(0);
            for offset in 0..filled as usize {
                let period = (dev.last_submitted_period() + ENGINE_PERIOD_COUNT - offset)
                    % ENGINE_PERIOD_COUNT;
                self.stream_progress.clear_period(period);
            }
            filled != 0
        };
        let played = progress.total_frames;
        let log_interval = if self.last_dma_log_frames == 0 {
            DMA_FIRST_LOG_FRAMES
        } else {
            DMA_STEADY_LOG_FRAMES
        };
        if played.saturating_sub(self.last_dma_log_frames) >= log_interval {
            serial_println!(
                "[AUDIOD] dma-progress frames={} lpib={}",
                played,
                dev.position_frames()
            );
            self.last_dma_log_frames = played;
        }
        submitted
    }

    fn persist_if_dirty(&mut self) {
        if !self.persist_dirty || self.queue_owner.is_some() || self.active_system_sound.is_some() {
            return;
        }
        let mut persisted = self.volume.snapshot();
        persisted.system_sounds_enabled = self.system_settings.enabled;
        persisted.system_sounds_volume = self.system_settings.volume;
        if save_config(persisted) {
            self.persist_dirty = false;
        }
    }

    fn activate_next_system_sound(&mut self) {
        while let Some(request) = self.system_queue.pop() {
            if let Some(pcm) = self.sound_assets[request.sound.index()] {
                self.active_system_sound = Some(ActiveSystemSound {
                    request,
                    pcm,
                    offset: 0,
                });
                return;
            }
        }
    }

    fn stop_automatic_system_sounds(&mut self) {
        self.system_queue.remove_automatic();
        if self
            .active_system_sound
            .as_ref()
            .map(|active| active.request.mode == SystemSoundMode::Automatic)
            .unwrap_or(false)
        {
            self.active_system_sound = None;
        }
    }
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    serial_println!("[AUDIOD] PANIC: {}", info);
    loop {}
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    debug_log("[AUDIOD] sunlight-audiod starting");
    let ep = endpoint_create();
    nameserver_register("audiod", ep);
    let capture_ep = endpoint_create();
    if nameserver_register("audiod.capture", capture_ep) {
        debug_log("[AUDIOD] registered as 'audiod.capture'");
    } else {
        debug_log("[AUDIOD] capture endpoint registration failed");
    }
    debug_log("[AUDIOD] registered as 'audiod'");

    let mut state = ServiceState::new();
    serial_println!(
        "[AUDIOD] ready volume={} muted={} device={}",
        state.volume.volume(),
        if state.volume.muted() { 1 } else { 0 },
        state.kind.as_str()
    );
    serial_println!(
        "[AUDIOD] system-sounds theme={} enabled={} volume={} queue_cap={}",
        system_assets::THEME_NAME,
        state.system_settings.enabled as u8,
        state.system_settings.volume,
        sunlight_audiod::SYSTEM_SOUND_QUEUE_CAPACITY
    );
    state.last_state = state.state();
    if option_env!("SUNLIGHT_INJECT_AUDIO_TEST") == Some("1") {
        let _ = state.start_tone(DEFAULT_TONE_HZ, DEFAULT_TONE_MS);
    }

    loop {
        state.pump();
        state.persist_if_dirty();
        match ipc_recv_timeout(ep, ENGINE_WAIT_MS) {
            Some(msg) => {
                let status_diag = IPC_DIAGNOSTICS
                    && msg.label == AudiodMsg::GET_STREAM_STATUS
                    && state.status_diag_count < 16;
                let pcm_diag = IPC_DIAGNOSTICS
                    && msg.label == AudiodMsg::SUBMIT_PCM
                    && state.pcm_diag_count < 4;
                if status_diag {
                    serial_println!(
                        "[AUDIOD][status-request] sender_pid={} endpoint={} opcode={:#x} request_words={} status_request_bytes={}",
                        msg.badge,
                        ep.0,
                        msg.label,
                        msg.word_count,
                        msg.word_count.saturating_mul(8)
                    );
                    state.status_diag_count += 1;
                }
                if pcm_diag {
                    serial_println!(
                        "[AUDIOD][pcm-request] sender_pid={} endpoint={} opcode={:#x} request_words={} request_caps={} pcm_bytes={}",
                        msg.badge,
                        ep.0,
                        msg.label,
                        msg.word_count,
                        msg.cap_count,
                        msg.words[0]
                    );
                    state.pcm_diag_count += 1;
                }
                let reply = handle_msg(&mut state, &msg);
                let reply_result = ipc_reply_result(reply);
                if status_diag {
                    serial_println!(
                        "[AUDIOD][status-reply] sender_pid={} result={:?} reply_tag={:#x} status_reply_bytes={} expected_status_reply_bytes=32 decode_shape={}",
                        msg.badge,
                        reply_result,
                        reply.label,
                        reply.word_count.saturating_mul(8),
                        if reply.label == AudiodMsg::REPLY && reply.word_count == 4 { "ok" } else { "invalid" }
                    );
                }
                if pcm_diag {
                    serial_println!(
                        "[AUDIOD][pcm-reply] sender_pid={} result={:?} reply_tag={:#x} reply_bytes={} expected_reply_bytes=32",
                        msg.badge,
                        reply_result,
                        reply.label,
                        reply.word_count.saturating_mul(8)
                    );
                }
            }
            None => {}
        }
        if let Some(msg) = ipc_try_recv(capture_ep) {
            let reply = handle_capture_msg(&mut state, &msg);
            if ipc_reply_result(reply).is_err() {
                debug_log("[AUDIOD] capture reply failed");
            }
        }
        let now_state = state.state();
        if now_state != state.last_state {
            serial_println!("[AUDIOD] state {}", now_state.as_str());
            state.last_state = now_state;
        }
    }
}

fn handle_msg(state: &mut ServiceState, msg: &IpcMsg) -> IpcMsg {
    match msg.label {
        AudiodMsg::GET_STATUS | AudiodMsg::GET_VOLUME => pack_audio_status(state.status()),
        AudiodMsg::GET_SYSTEM_SOUNDS => pack_audio_status(state.status()),
        AudiodMsg::GET_STREAM_STATUS => {
            let underruns = state.stream_underruns();
            pack_audio_stream_status(state.stream_progress.status(msg.badge, underruns))
        }
        AudiodMsg::GET_DEVICE => IpcMsg::with_label(AudiodMsg::REPLY)
            .word(0, state.kind as u64)
            .word(1, state.vendor_id as u64 | ((state.device_id as u64) << 16))
            .word(2, state.state() as u64),
        AudiodMsg::SET_VOLUME => {
            if msg.words[0] > 100 {
                return err(AudiodMsg::ERR_BAD_REQUEST);
            }
            state.volume.set_volume(msg.words[0] as u8);
            state.persist_dirty = true;
            pack_audio_status(state.status())
        }
        AudiodMsg::SET_MUTE => {
            if msg.words[0] > 1 {
                return err(AudiodMsg::ERR_BAD_REQUEST);
            }
            state.volume.set_muted(msg.words[0] != 0);
            state.persist_dirty = true;
            pack_audio_status(state.status())
        }
        AudiodMsg::SET_SYSTEM_SOUNDS_ENABLED => {
            if msg.word_count != 1 || msg.words[0] > 1 {
                return err(AudiodMsg::ERR_BAD_REQUEST);
            }
            state.system_settings.enabled = msg.words[0] != 0;
            if !state.system_settings.enabled {
                state.stop_automatic_system_sounds();
            }
            state.persist_dirty = true;
            pack_audio_status(state.status())
        }
        AudiodMsg::SET_SYSTEM_SOUNDS_VOLUME => {
            if msg.word_count != 1 || msg.words[0] > 100 {
                return err(AudiodMsg::ERR_BAD_REQUEST);
            }
            state.system_settings.volume = msg.words[0] as u8;
            state.persist_dirty = true;
            pack_audio_status(state.status())
        }
        AudiodMsg::PLAY_TONE => {
            if state.device.is_none() {
                return err(AudiodMsg::ERR_UNAVAILABLE);
            }
            let freq = if msg.words[0] == 0 {
                DEFAULT_TONE_HZ
            } else if msg.words[0] > 8_000 {
                return err(AudiodMsg::ERR_BAD_REQUEST);
            } else {
                msg.words[0] as u32
            };
            let ms = if msg.words[1] == 0 {
                DEFAULT_TONE_MS
            } else if msg.words[1] > 5_000 {
                return err(AudiodMsg::ERR_BAD_REQUEST);
            } else {
                msg.words[1] as u32
            };
            let _ = state.start_tone(freq, ms);
            pack_audio_status(state.status())
        }
        AudiodMsg::SUBMIT_PCM => submit_pcm(state, msg),
        AudiodMsg::PLAY_SYSTEM_SOUND => {
            if state.device.is_none() {
                return err(AudiodMsg::ERR_UNAVAILABLE);
            }
            let request = match decode_system_sound_request(msg) {
                Ok(request) => request,
                Err(_) => return err(AudiodMsg::ERR_BAD_REQUEST),
            };
            let outcome = state.system_queue.enqueue(
                request,
                state
                    .active_system_sound
                    .as_ref()
                    .map(|active| active.request),
                monotonic_millis(),
                state.system_settings,
                state.volume.effective(),
            );
            if outcome == SystemSoundEnqueue::QueueFull {
                err(AudiodMsg::ERR_OVERFLOW)
            } else {
                pack_audio_status(state.status())
            }
        }
        AudiodMsg::STOP => {
            if MEDIA_SETTLEMENT_TRACE && state.queue_owner.is_some() {
                serial_println!(
                    "[MEDIA-SERVICE] stop-enter ms={} sender={} owner={:?} queue_frames={}",
                    monotonic_millis(), msg.badge, state.queue_owner, state.queue.len() / 4,
                );
            }
            if let Some(device) = state.device.as_mut() {
                let progress = match device.flush_with_progress() {
                    Ok(progress) => progress,
                    Err(_) => return err(AudiodMsg::ERR_DEVICE_FAILED),
                };
                state.stream_progress.observe_dma(
                    progress.first_completed_period as usize,
                    progress.completed_periods as usize,
                    progress.current_period as usize,
                    progress.current_period_frames,
                );
                if MEDIA_SETTLEMENT_TRACE && state.queue_owner.is_some() {
                    serial_println!(
                        "[MEDIA-SERVICE] dma-reset ms={} period={} period_frame={} position_after={}",
                        monotonic_millis(), progress.current_period, progress.current_period_frames,
                        device.position_frames(),
                    );
                }
            }
            let underruns = state.stream_underruns();
            let stopped = state.stream_progress.status(msg.badge, underruns);
            state.tone_frames_left = 0;
            state.queue.clear();
            state.queue_owner = None;
            state.system_queue.clear();
            state.active_system_sound = None;
            state.stream_progress.reset();
            if MEDIA_SETTLEMENT_TRACE {
                serial_println!(
                    "[MEDIA-SERVICE] stop-settled ms={} sender={} queue_frames={} owner={:?} capture_owner={:?} capture_bytes={}",
                    monotonic_millis(), msg.badge, state.queue.len() / 4, state.queue_owner,
                    state.capture_owner, state.capture.len(),
                );
            }
            pack_audio_stream_status(stopped)
        }
        _ => err(AudiodMsg::ERR_BAD_REQUEST),
    }
}

fn capture_status(state: &ServiceState) -> IpcMsg {
    let lost = state
        .device
        .as_ref()
        .map(|d| d.capture_lost_periods())
        .unwrap_or(0)
        .saturating_sub(state.capture_lost_base);
    IpcMsg::with_label(AudiodMsg::REPLY)
        .word(
            0,
            state.capture_state as u64
                | ((state.capture.peak as u64) << 8)
                | ((state.capture.len() as u64) << 24),
        )
        .word(1, state.capture.received_periods)
        .word(2, state.capture.dropped_periods.saturating_add(lost))
        .word(3, 0)
}

fn handle_capture_msg(state: &mut ServiceState, msg: &IpcMsg) -> IpcMsg {
    if msg.label == AudiodMsg::INPUT_DEVICE {
        if msg.word_count != 0 || msg.cap_count != 0 {
            return err(AudiodMsg::ERR_BAD_REQUEST);
        }
        return IpcMsg::with_label(AudiodMsg::REPLY)
            .word(
                0,
                state
                    .device
                    .as_ref()
                    .map(|d| d.input_available())
                    .unwrap_or(false) as u64,
            )
            .word(1, 48_000 | (2 << 32) | (16 << 40));
    }
    if msg.label == AudiodMsg::CAPTURE_OPEN {
        if msg.word_count != 2 || msg.cap_count != 0 || msg.words[1] > 1 {
            return err(AudiodMsg::ERR_BAD_REQUEST);
        }
        if !valid_open_request(msg) {
            return err(AudiodMsg::ERR_INVALID_FORMAT);
        }
        if !state
            .device
            .as_ref()
            .map(|d| d.input_available())
            .unwrap_or(false)
        {
            return err(AudiodMsg::ERR_UNAVAILABLE);
        }
        if state.capture_owner.is_some() {
            return err(AudiodMsg::ERR_OVERFLOW);
        }
        state.capture.reset();
        state.capture_lost_base = state
            .device
            .as_ref()
            .map(|d| d.capture_lost_periods())
            .unwrap_or(0);
        state.capture_owner = Some(msg.badge);
        state.capture_monitor_only = msg.words[1] == 1;
        state.capture_state = CaptureState::Open;
        state.capture_last_request_ms = monotonic_millis();
        return capture_status(state);
    }
    if state.capture_owner != Some(msg.badge) {
        return err(AudiodMsg::ERR_BAD_REQUEST);
    }
    state.capture_last_request_ms = monotonic_millis();
    match msg.label {
        AudiodMsg::CAPTURE_START if msg.word_count == 0 && msg.cap_count == 0 => {
            if state.capture_state != CaptureState::Open {
                return err(AudiodMsg::ERR_BAD_REQUEST);
            }
            state.capture.clear();
            if state.device.as_mut().unwrap().start_capture().is_err() {
                state.close_capture();
                return err(AudiodMsg::ERR_DEVICE_FAILED);
            }
            state.capture_state = CaptureState::Running;
            capture_status(state)
        }
        AudiodMsg::CAPTURE_STOP if msg.word_count == 0 && msg.cap_count == 0 => {
            if state.capture_state == CaptureState::Running {
                state.device.as_mut().unwrap().stop_capture();
                state.capture_state = CaptureState::Open;
            }
            capture_status(state)
        }
        AudiodMsg::CAPTURE_CLOSE if msg.word_count == 0 && msg.cap_count == 0 => {
            state.close_capture();
            if MEDIA_SETTLEMENT_TRACE {
                serial_println!(
                    "[MEDIA-SERVICE] capture-closed ms={} sender={} owner={:?} bytes={}",
                    monotonic_millis(), msg.badge, state.capture_owner, state.capture.len(),
                );
            }
            capture_status(state)
        }
        AudiodMsg::CAPTURE_STATUS if msg.word_count == 0 && msg.cap_count == 0 => {
            capture_status(state)
        }
        AudiodMsg::CAPTURE_SET_SOURCE if msg.word_count == 1 && msg.cap_count == 0 => {
            let source = match msg.words[0] {
                0 => Es1371CaptureSource::Microphone,
                1 => Es1371CaptureSource::LineIn,
                _ => return err(AudiodMsg::ERR_BAD_REQUEST),
            };
            match state
                .device
                .as_mut()
                .and_then(|device| device.set_capture_source(source).ok())
            {
                Some(()) => capture_status(state),
                None => err(AudiodMsg::ERR_UNSUPPORTED),
            }
        }
        AudiodMsg::CAPTURE_SET_GAIN if msg.word_count == 1 && msg.cap_count == 0 => {
            if msg.words[0] > 100 {
                return err(AudiodMsg::ERR_BAD_REQUEST);
            }
            match state
                .device
                .as_mut()
                .and_then(|device| device.set_capture_gain(msg.words[0] as u8).ok())
            {
                Some(()) => capture_status(state),
                None => err(AudiodMsg::ERR_UNSUPPORTED),
            }
        }
        AudiodMsg::CAPTURE_SET_MUTE if msg.word_count == 1 && msg.cap_count == 0 => {
            if msg.words[0] > 1 {
                return err(AudiodMsg::ERR_BAD_REQUEST);
            }
            match state
                .device
                .as_mut()
                .and_then(|device| device.set_capture_muted(msg.words[0] != 0).ok())
            {
                Some(()) => capture_status(state),
                None => err(AudiodMsg::ERR_UNSUPPORTED),
            }
        }
        AudiodMsg::CAPTURE_READ if msg.word_count == 0 && msg.cap_count == 1 => {
            if !sunlight_audiod::capture::can_read(state.capture_state, state.capture_monitor_only)
            {
                return err(AudiodMsg::ERR_BAD_REQUEST);
            }
            let Ok(ptr) = shm_map(msg.caps[0]) else {
                return err(AudiodMsg::ERR_BAD_REQUEST);
            };
            let dst = unsafe { core::slice::from_raw_parts_mut(ptr, CAPTURE_PERIOD_BYTES) };
            let available = state.capture.pop_into(dst);
            let _ = shm_free(msg.caps[0]);
            capture_status(state).word(
                3,
                if available {
                    CAPTURE_PERIOD_BYTES as u64
                } else {
                    0
                },
            )
        }
        _ => err(AudiodMsg::ERR_BAD_REQUEST),
    }
}

fn submit_pcm(state: &mut ServiceState, msg: &IpcMsg) -> IpcMsg {
    if state.device.is_none() {
        return err(AudiodMsg::ERR_UNAVAILABLE);
    }
    let len = msg.words[0] as usize;
    if len == 0 || len > MAX_PCM_BYTES {
        return err(AudiodMsg::ERR_OVERFLOW);
    }
    if msg.cap_count == 0 {
        return err(AudiodMsg::ERR_BAD_REQUEST);
    }
    if state.queue_owner.is_some() && state.queue_owner != Some(msg.badge) {
        return err(AudiodMsg::ERR_OVERFLOW);
    }
    let Ok(ptr) = shm_map(msg.caps[0]) else {
        return err(AudiodMsg::ERR_BAD_REQUEST);
    };
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len.min(4096)) };
    let validation = validate_pcm(AudioBuffer {
        bytes,
        format: AudioFormat::NATIVE,
    });
    match validation {
        sunlight_audio::PcmValidation::Err(AudioError::UnsupportedFormat) => {
            let _ = shm_free(msg.caps[0]);
            return err(AudiodMsg::ERR_INVALID_FORMAT);
        }
        sunlight_audio::PcmValidation::Err(_) => {
            let _ = shm_free(msg.caps[0]);
            return err(AudiodMsg::ERR_OVERFLOW);
        }
        sunlight_audio::PcmValidation::Ok { .. } => {}
    }
    // PcmQueue owns a copy. Drop audiod's received mapping now so every
    // submission does not permanently consume a shared-memory mapping.
    let queued = state.queue.push(bytes);
    let _ = shm_free(msg.caps[0]);
    match queued {
        Ok(()) => {
            if state.queue_owner.is_none() {
                state.last_pump_ms = Some(monotonic_millis());
                state.pump_gap_max_ms = 0;
                state.last_starvation_log_ms = 0;
                state.last_logged_underruns = 0;
                state.stream_underruns_base = state
                    .device
                    .as_ref()
                    .map(|dev| dev.underruns())
                    .unwrap_or(0);
            }
            state.queue_owner = Some(msg.badge);
            if !state
                .stream_progress
                .begin_submission(msg.badge, len as u64 / 4)
            {
                state.queue.clear();
                state.queue_owner = None;
                return err(AudiodMsg::ERR_OVERFLOW);
            }
            let underruns = state.stream_underruns();
            pack_audio_stream_status(state.stream_progress.status(msg.badge, underruns))
        }
        Err(_) => err(AudiodMsg::ERR_OVERFLOW),
    }
}

fn err(code: u64) -> IpcMsg {
    IpcMsg::with_label(AudiodMsg::ERROR).word(0, code)
}

fn load_config_text() -> Option<heapless::String<256>> {
    let fd = libc::open(CONFIG_PATH.as_bytes()).ok()?;
    let mut raw = [0u8; 256];
    let n = match libc::read(fd, &mut raw) {
        Ok(n) => n,
        Err(_) => {
            let _ = libc::close(fd);
            return None;
        }
    };
    let _ = libc::close(fd);
    let text = core::str::from_utf8(&raw[..n]).ok()?;
    let mut out = heapless::String::<256>::new();
    let _ = out.push_str(text);
    Some(out)
}

fn save_config(cfg: PersistedAudio) -> bool {
    if libc::mkdir_recursive(b"/root/.config/sunlight").is_err() {
        return false;
    }
    let rendered = render_persisted_buf(cfg);
    let fd = match libc::open_with_flags(
        CONFIG_TMP_PATH.as_bytes(),
        libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC,
    ) {
        Ok(fd) => fd,
        Err(_) => return false,
    };
    let ok = libc::write_all(fd, rendered.as_bytes()).is_ok();
    let _ = libc::close(fd);
    if !ok {
        return false;
    }
    libc::rename(CONFIG_TMP_PATH.as_bytes(), CONFIG_PATH.as_bytes()).is_ok()
}
