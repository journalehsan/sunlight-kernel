//! Application framework — event-loop wrapper around the display server SGP protocol.
//!
//! Provides [`App`] trait and [`Window`] struct that let app developers write:
//!
//! The following sketch illustrates the shape of a native application.
//!
//! ```text
//! struct MyApp { ... }
//!
//! impl App for MyApp {
//!     fn view(&mut self, canvas: &mut Canvas, theme: &Theme) { ... }
//!     fn update(&mut self, event: Event) -> bool { ... }
//! }
//!
//! let mut window = Window::connect(WindowConfig {
//!     width: 640,
//!     height: 480,
//!     title: "My App",
//!     decoration: WindowDecoration::Normal,
//! }).unwrap();
//! window.run(&mut app);
//! ```

use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use sunlight_ipc::{
    ipc_call, ipc_call_timeout,
    launch_trace::{self, LaunchSource, LaunchTrace},
    monotonic_millis, nameserver_lookup, shm_create, shm_free, shm_map, CapabilityToken, IpcMsg,
    SgpMsg,
};

use crate::event::{Event, WindowEvent};
use crate::paint::Canvas;
use crate::theme::Theme;
use crate::Rect;

/// Default timeout for `EVENT_POLL` (milliseconds).
/// When no event arrives within this window, the loop delivers `Event::Tick`.
const POLL_TIMEOUT_MS: u64 = 200;
const RUNNABLE_EVENT_POLL_TIMEOUT_MS: u64 = 16;
const MAX_LOCAL_TICKS_BEFORE_EVENT_POLL: u8 = 8;
const WINDOW_IPC_TIMEOUT_MS: u64 = 500;
const WINDOW_CREATE_BASE_TIMEOUT_MS: u64 = 2_000;
const WINDOW_CREATE_PER_MIB_TIMEOUT_MS: u64 = 1_000;
const WINDOW_CREATE_MAX_TIMEOUT_MS: u64 = 15_000;
const MIB_BYTES: u64 = 1024 * 1024;
const SURFACE_BYTES_PER_PIXEL: usize = core::mem::size_of::<u32>();
const MAX_CLIENT_SURFACE_DIM: u32 = 8192;
/// Maximum number of desktop overlay rectangles a frame can publish. The
/// display service promotes each rectangle above application windows.
pub const MAX_DESKTOP_OVERLAYS: usize = 3;
static CLOSE_REQUESTED: AtomicBool = AtomicBool::new(false);
static CLIENT_CURSOR: AtomicU8 = AtomicU8::new(u8::MAX);
static CLIENT_WIDTH: AtomicU32 = AtomicU32::new(0);
static CLIENT_HEIGHT: AtomicU32 = AtomicU32::new(0);

const fn should_deliver_local_tick(timeout_ms: u64, local_tick_streak: u8) -> bool {
    timeout_ms == 0 && local_tick_streak < MAX_LOCAL_TICKS_BEFORE_EVENT_POLL
}

fn window_create_timeout_ms(width: u32, height: u32) -> u64 {
    let surface_bytes = u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(core::mem::size_of::<u32>() as u64);
    let surface_mib = surface_bytes.saturating_add(MIB_BYTES - 1) / MIB_BYTES;
    WINDOW_CREATE_BASE_TIMEOUT_MS
        .saturating_add(surface_mib.saturating_mul(WINDOW_CREATE_PER_MIB_TIMEOUT_MS))
        .min(WINDOW_CREATE_MAX_TIMEOUT_MS)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ResizeSurfaceReply {
    width: u32,
    height: u32,
    generation: u64,
    stride_pixels: u32,
    buffer_size: usize,
    cap: CapabilityToken,
}

/// Validate every compositor-provided value before constructing a slice from
/// the replacement mapping. Current surfaces are tightly packed XRGB/ARGB32;
/// rejecting any other stride keeps the existing Canvas/commit path simple.
fn decode_resize_surface_reply(reply: &IpcMsg) -> Option<ResizeSurfaceReply> {
    if reply.label != SgpMsg::REPLY
        || reply.words[3] & SgpMsg::EVENT_FLAG_WINDOW_VALID == 0
        || reply.words[3] & SgpMsg::EVENT_FLAG_RESIZED == 0
        || reply.cap_count == 0
        || reply.caps[0] == CapabilityToken::INVALID
    {
        return None;
    }
    let width = reply.words[0] as u32;
    let height = (reply.words[0] >> 32) as u32;
    let generation = reply.words[1] & SgpMsg::EVENT_SURFACE_GENERATION_MASK;
    let stride_bytes = reply.words[2] as u32;
    let buffer_size = (reply.words[2] >> 32) as usize;
    if width == 0
        || height == 0
        || width > MAX_CLIENT_SURFACE_DIM
        || height > MAX_CLIENT_SURFACE_DIM
        || generation == 0
        || stride_bytes != width.checked_mul(SURFACE_BYTES_PER_PIXEL as u32)?
    {
        return None;
    }
    let required = (stride_bytes as usize).checked_mul(height as usize)?;
    if required > buffer_size {
        return None;
    }
    Some(ResizeSurfaceReply {
        width,
        height,
        generation,
        stride_pixels: stride_bytes / SURFACE_BYTES_PER_PIXEL as u32,
        buffer_size,
        cap: reply.caps[0],
    })
}

/// Decode a packed display-server key word into an [`Event`].
///
/// Returns `None` when `key_word == 0` (no key in this poll). Printable ASCII,
/// backspace, and enter without Ctrl/Alt/Super become [`Event::Key`]; everything else becomes
/// [`Event::KeyPress`] (including key-up and pure modifiers).
fn decode_key_event_word(key_word: u64) -> Option<Event> {
    decode_key_event_word_with_controls(key_word, false)
}

fn decode_key_event_word_with_controls(key_word: u64, physical_controls: bool) -> Option<Event> {
    if sunlight_ipc::is_text_commit(key_word) {
        return sunlight_ipc::unpack_text_commit(key_word)
            .filter(|c| !c.is_control())
            .map(Event::key);
    }
    if key_word == 0 {
        return None;
    }
    let (keycode, pressed, shift, ctrl, alt, super_key, ascii) =
        sunlight_ipc::unpack_key_event(key_word);
    if key_word & sunlight_ipc::KEY_COMPOSING != 0 {
        return None;
    }
    if pressed && !ctrl && !alt && !super_key {
        if let Some(ch) = ascii {
            match ch {
                0x20..=0x7E if key_word & sunlight_ipc::KEY_SEPARATE_TEXT == 0 => {
                    return Some(Event::key(ch as char))
                }
                0x08 if !physical_controls => return Some(Event::key('\u{8}')),
                b'\r' | b'\n' if !physical_controls => return Some(Event::key('\n')),
                _ => {}
            }
        }
    }
    Some(Event::KeyPress {
        keycode,
        extended: key_word & sunlight_ipc::KEY_EXTENDED != 0,
        pressed,
        shift,
        ctrl,
        alt,
        super_key,
    })
}

/// Park until the existing poll deadline. This private endpoint does not
/// consume display replies or change the input polling cadence.
fn idle_wait_remaining(wait_ep: sunlight_ipc::EndpointId, started_ms: u64, budget_ms: u64) {
    let remaining = started_ms
        .saturating_add(budget_ms)
        .saturating_sub(monotonic_millis());
    if remaining != 0 {
        let _ = sunlight_ipc::ipc_recv_timeout(wait_ep, remaining);
    }
}

/// Cursor shape the client requests from the compositor.
///
/// Discriminants must stay in sync with the display server's `CursorShape`
/// enum so that the packed u8 discriminant transmitted via [`SgpMsg::SET_CURSOR`]
/// maps to the same shape in both processes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CursorShape {
    Pointer = 0,
    Hand = 1,
    ResizeHorizontal = 2,
    ResizeVertical = 3,
    ResizeNwse = 4,
    ResizeNesw = 5,
    Move = 6,
    Wait = 7,
    Help = 8,
    Text = 9,
}

/// Request a cursor shape for the active window.  Call this from
/// [`App::update`] to change the cursor when the pointer moves over
/// different document regions.  The Window's event loop applies the
/// request after each update cycle.  If no request is made, the
/// previously-set cursor remains in effect.
///
/// This is a static trampoline because the [`App`] trait does not
/// receive a mutable reference to the [`Window`].  The initial cursor
/// is always [`CursorShape::Pointer`].
pub fn set_client_cursor(shape: CursorShape) {
    if shape == CursorShape::Pointer {
        // Pointer is the fallback. Preserve a more-specific request made by
        // another widget during the same event dispatch (for example when a
        // pointer crosses directly between two text inputs).
        let _ = CLIENT_CURSOR.compare_exchange(
            u8::MAX,
            shape as u8,
            Ordering::Relaxed,
            Ordering::Relaxed,
        );
    } else {
        CLIENT_CURSOR.store(shape as u8, Ordering::Relaxed);
    }
}

impl CursorShape {
    fn from_discriminant(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Pointer),
            1 => Some(Self::Hand),
            2 => Some(Self::ResizeHorizontal),
            3 => Some(Self::ResizeVertical),
            4 => Some(Self::ResizeNwse),
            5 => Some(Self::ResizeNesw),
            6 => Some(Self::Move),
            7 => Some(Self::Wait),
            8 => Some(Self::Help),
            9 => Some(Self::Text),
            _ => None,
        }
    }
}

pub fn request_close() {
    CLOSE_REQUESTED.store(true, Ordering::Relaxed);
}

fn take_requested_cursor() -> Option<CursorShape> {
    let v = CLIENT_CURSOR.swap(u8::MAX, Ordering::Relaxed);
    CursorShape::from_discriminant(v)
}

pub(crate) fn active_client_bounds() -> Option<crate::geom::Rect> {
    let width = CLIENT_WIDTH.load(Ordering::Relaxed);
    let height = CLIENT_HEIGHT.load(Ordering::Relaxed);
    (width > 0 && height > 0).then_some(crate::geom::Rect::new(0, 0, width, height))
}

/// Consume a close request in an application-owned native event loop.
pub fn take_close_requested() -> bool {
    CLOSE_REQUESTED.swap(false, Ordering::Relaxed)
}

/// Configuration passed to [`Window::connect`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum WindowDecoration {
    Normal = 0,
    CompactClose = 1,
    CompactCloseMinimize = 2,
    HiddenOverlay = 3,
}

impl WindowDecoration {
    const fn config_flag_bits(self) -> u64 {
        (self as u64) << sunlight_ipc::sgp::SgpMsg::config_flags::DECORATION_SHIFT
    }
}

pub struct WindowConfig {
    pub width: u32,
    pub height: u32,
    pub title: &'static str,
    pub decoration: WindowDecoration,
}

/// Explicit compositor material for a native window surface.
///
/// `Opaque` retains the historical XRGB copy path.
///
/// `WindowGlass` is a **reserved compatibility value**. It still requests
/// straight-alpha ARGB client composition so unused root pixels can be left
/// transparent, but the compositor maps it to **opaque** window chrome (solid
/// charcoal body and titlebar). It is **not** background blur, acrylic, or a
/// live translucent desktop backdrop. Prefer `Opaque` for new windows; keep
/// dense content opaque either way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMaterial {
    Opaque,
    /// Reserved: straight-alpha client pixels over opaque compositor chrome.
    WindowGlass,
}

impl WindowMaterial {
    const fn config_flag_bits(self) -> u64 {
        match self {
            Self::Opaque => 0,
            Self::WindowGlass => sunlight_ipc::sgp::SgpMsg::config_flags::MATERIAL_WINDOW_GLASS,
        }
    }
}

/// Monotonic client-side evidence for the window event route.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EventPollCounters {
    pub window_id: u64,
    pub display_polls: u64,
    pub events_available: u64,
    pub events_dequeued: u64,
    pub wrong_window_replies: u64,
    pub local_ticks: u64,
    pub interleaved_polls: u64,
    pub active_workspace_id: u8,
    pub integrated_top_panel: bool,
}

/// An event-loop–driven window connected to the display server.
///
/// Owns the SHM-mapped framebuffer and manages the poll–update–commit cycle.
pub struct Window {
    damage_supported: bool,
    pending_damage: crate::damage::DamageRegion,
    needs_full: bool,
    pub width: u32,
    pub height: u32,

    win_id: u64,
    title: &'static str,
    buffer: *mut u32,
    buffer_size: usize,
    buffer_stride_pixels: u32,
    surface_generation: u64,
    display_ep: CapabilityToken,
    idle_wait_ep: sunlight_ipc::EndpointId,
    shm_cap: CapabilityToken,
    launch_trace: LaunchTrace,

    /// Client-area origin reported by the display server (updated each poll).
    pub client_x: i32,
    pub client_y: i32,

    /// Previous poll button state, for detecting press/release transitions.
    prev_buttons: u8,
    /// Previous cursor position (screen coordinates), for detecting movement.
    prev_mouse_x: i32,
    prev_mouse_y: i32,
    prev_focused: bool,
    prev_pointer_owned: bool,
    prev_pointer_captured: bool,
    pending_event: Option<Event>,
    pending_window_event: Option<WindowEvent>,
    event_counters: EventPollCounters,
    /// Last cursor shape sent to the compositor, to avoid redundant IPC.
    current_cursor: CursorShape,
    window_valid: bool,
    physical_controls: bool,
}

// SAFETY: the buffer pointer is valid for the lifetime of the Window.
unsafe impl Send for Window {}
unsafe impl Sync for Window {}

impl Window {
    fn display_call(&self, msg: IpcMsg) -> bool {
        matches!(
            ipc_call_timeout(self.display_ep, msg, WINDOW_IPC_TIMEOUT_MS),
            Ok(reply) if reply.label == SgpMsg::REPLY
        )
    }

    fn frame_len(&self) -> usize {
        self.width as usize * self.height as usize
    }

    fn draw_buffer_offset(&self) -> usize {
        let frame_len = self.frame_len();
        if self.buffer_size / 4 >= frame_len.saturating_mul(2) {
            frame_len
        } else {
            0
        }
    }

    /// Look up the display server, create a window, and map the shared buffer.
    pub fn connect(config: WindowConfig) -> Option<Self> {
        Self::connect_with_flags(config, 0)
    }

    pub fn connect_with_material(config: WindowConfig, material: WindowMaterial) -> Option<Self> {
        Self::connect_with_flags(config, material.config_flag_bits())
    }

    pub fn connect_with_flags(config: WindowConfig, config_flags: u64) -> Option<Self> {
        let trace =
            launch_trace::current().unwrap_or(LaunchTrace::new(0, LaunchSource::Unknown, 0));
        let pid = sunlight_ipc::getpid();
        launch_trace::log_phase_now(trace, config.title, "display_connect_start", Some(pid));
        let display_ep = nameserver_lookup("display_server")?;
        launch_trace::log_phase_now(trace, config.title, "display_connect_done", Some(pid));

        if trace.is_active() {
            let _ = ipc_call_timeout(
                display_ep,
                IpcMsg::with_label(SgpMsg::LAUNCH_TRACE)
                    .word(0, trace.launch_id)
                    .word(1, trace.source as u64)
                    .word(2, pid)
                    .word(3, trace.requested_at_ms),
                50,
            );
        }

        launch_trace::log_phase_now(trace, config.title, "window_create_request_sent", Some(pid));
        let title_bytes = config.title.as_bytes();
        let mut title_words = [0u64; 4];
        for (i, &b) in title_bytes.iter().enumerate().take(32) {
            title_words[i / 8] |= (b as u64) << ((i % 8) * 8);
        }
        let reply = ipc_call_timeout(
            display_ep,
            IpcMsg::with_label(SgpMsg::CREATE_WINDOW)
                .word(0, config.width as u64 | ((config.height as u64) << 32))
                .word(1, config.decoration.config_flag_bits() | config_flags | SgpMsg::OFFER_DAMAGE_V1)
                .word(2, pid)
                .word(3, title_words[0]),
            window_create_timeout_ms(config.width, config.height),
        )
        .ok()?;

        if reply.label != SgpMsg::REPLY || reply.cap_count == 0 {
            return None;
        }

        let win_id = reply.words[0];
        let buffer_size = reply.words[1] as usize;
        let buffer_stride_pixels = (reply.words[2] as u32) / SURFACE_BYTES_PER_PIXEL as u32;
        let shm_cap = reply.caps[0];

        // Map the shared framebuffer
        let buffer = shm_map(shm_cap).ok()? as *mut u32;

        // Set window title via CONFIGURE_WINDOW
        let mut title_cap = CapabilityToken::INVALID;
        let mut cfg = IpcMsg::with_label(SgpMsg::CONFIGURE_WINDOW)
            .word(0, win_id)
            .word(1, 0) // config_flags = 0 (no border changes)
            .word(2, 0) // pid|ppid
            .word(3, title_words[0]);

        if let Ok((title_ptr, cap)) = shm_create(4096, 0) {
            let copy_len = title_bytes.len().min(4095);
            unsafe {
                core::ptr::write_bytes(title_ptr, 0, 4096);
                core::ptr::copy_nonoverlapping(title_bytes.as_ptr(), title_ptr, copy_len);
            }
            cfg.caps[0] = cap;
            cfg.cap_count = 1;
            title_cap = cap;
        }
        let _ = ipc_call_timeout(display_ep, cfg, WINDOW_IPC_TIMEOUT_MS);
        if title_cap != CapabilityToken::INVALID {
            let _ = shm_free(title_cap);
        }
        launch_trace::log_phase_now(trace, config.title, "window_registered", Some(pid));

        CLIENT_WIDTH.store(config.width, Ordering::Relaxed);
        CLIENT_HEIGHT.store(config.height, Ordering::Relaxed);

        Some(Self {
            width: config.width,
            damage_supported: reply.words[2] & SgpMsg::OFFER_DAMAGE_V1 != 0,
            pending_damage: Default::default(),
            needs_full: true,
            height: config.height,
            win_id,
            title: config.title,
            buffer,
            buffer_size,
            buffer_stride_pixels,
            surface_generation: 1,
            display_ep,
            idle_wait_ep: sunlight_ipc::endpoint_create(),
            shm_cap,
            launch_trace: trace,
            client_x: 0,
            client_y: 0,
            prev_buttons: 0,
            prev_mouse_x: 0,
            prev_mouse_y: 0,
            prev_focused: false,
            prev_pointer_owned: false,
            prev_pointer_captured: false,
            pending_event: None,
            pending_window_event: None,
            event_counters: EventPollCounters {
                window_id: win_id,
                ..EventPollCounters::default()
            },
            current_cursor: CursorShape::Pointer,
            window_valid: true,
            physical_controls: false,
        })
    }

    /// Keep Enter and Backspace as physical events. Text commits are unchanged.
    pub fn use_physical_keyboard_controls(&mut self) {
        self.physical_controls = true;
    }

    fn decode_key(&self, word: u64) -> Option<Event> {
        if self.physical_controls {
            decode_key_event_word_with_controls(word, true)
        } else {
            decode_key_event_word(word)
        }
    }

    pub const fn id(&self) -> u64 {
        self.win_id
    }

    /// Whether the most recent poll resolved this window in the compositor.
    /// A native close removes the window and makes subsequent polls report a
    /// stale window, which lets a host event loop forward a protocol close.
    pub fn is_valid(&self) -> bool {
        self.window_valid
    }

    /// Poll the display server for the next event.
    ///
    /// Uses a bounded timeout so the caller can refresh state even when
    /// no user input is arriving.
    pub fn poll_event(&mut self) -> Event {
        self.poll_event_timeout(POLL_TIMEOUT_MS)
    }

    /// Poll with an application-selected idle timeout. Interactive runtimes
    /// can request short idle waits while work is runnable, then return to the
    /// ordinary low-CPU cadence while blocked for input.
    ///
    /// # Why EVENT_POLL must not use a short `ipc_call_timeout`
    ///
    /// The display server **pops** a pending key into the EVENT_POLL reply.
    /// If the client arms a short IPC deadline and the display is busy
    /// compositing (full desktop redraws can take longer than 16–200 ms), the
    /// kernel late-drops the reply after the deadline — **and the key is
    /// already gone from the window queue**. Serial then shows
    /// `[DISPLAY] queued key win=N` with no matching app-side `Event::Key`.
    /// That is the sunlight-terminal "keyboard is dead" failure mode.
    ///
    /// Display always replies when it dequeues the request, so waiting without
    /// a short client deadline is correct. Idle `Event::Tick` cadence is
    /// implemented with a post-reply timed block when the snapshot is empty.
    pub fn poll_event_timeout(&mut self, timeout_ms: u64) -> Event {
        self.poll_event_observed(timeout_ms, || {})
    }

    pub fn poll_event_observed(&mut self, timeout_ms: u64, snapshot_done: impl FnOnce()) -> Event {
        self.poll_with_budget(Some(timeout_ms), snapshot_done)
    }

    /// Take one authoritative snapshot after diagnostic readiness. Also return
    /// any second decoded event saved by the focus-edge path.
    #[cfg(feature = "deadline-clock")]
    pub fn diagnostic_input(&mut self) -> (Event, Option<Event>) {
        let first = self.poll_with_budget(None, || {});
        (first, self.pending_event.take())
    }

    fn poll_with_budget(&mut self, timeout_ms: Option<u64>, snapshot_done: impl FnOnce()) -> Event {
        if let Some(event) = self.pending_event.take() {
            return event;
        }
        let idle_ms = timeout_ms.map(|ms| ms.clamp(1, POLL_TIMEOUT_MS));
        let poll_started = monotonic_millis();
        let snapshot = self.poll_window_snapshot();
        snapshot_done();
        let Some(words) = snapshot else {
            if self.pending_window_event.is_none() {
                if let Some(ms) = idle_ms { idle_wait_remaining(self.idle_wait_ep, poll_started, ms); }
            }
            return Event::Tick;
        };

        if timeout_ms.is_none() && words[3] & SgpMsg::EVENT_FLAG_CLOSE_REQUESTED != 0 {
            request_close();
        }
        let desktop_state = words[3];
        self.event_counters.active_workspace_id =
            ((desktop_state & SgpMsg::EVENT_DESKTOP_ACTIVE_WORKSPACE_MASK)
                >> SgpMsg::EVENT_DESKTOP_ACTIVE_WORKSPACE_SHIFT) as u8;
        self.event_counters.integrated_top_panel =
            desktop_state & SgpMsg::EVENT_DESKTOP_INTEGRATED_PANEL != 0;

        // words[0]: mouse_x (low 16) | mouse_y (high 16)
        let packed = words[0];
        let mouse_x = (packed & 0xFFFF) as i32;
        let mouse_y = ((packed >> 16) & 0xFFFF) as i32;

        // words[1]: client-area origin (low 32 = clx, high 32 = cly)
        let origin = words[1];
        if origin != 0 {
            self.client_x = (origin & 0xFFFF_FFFF) as i32;
            self.client_y = (origin >> 32) as i32;
        }

        // words[3]: mouse buttons plus focus/input-ownership flags.
        let input_word = words[3];
        let buttons = (input_word & 0xFF) as u8;
        let focused = input_word & SgpMsg::EVENT_FLAG_FOCUSED != 0;
        let pointer_owned = input_word & SgpMsg::EVENT_FLAG_POINTER_OWNED != 0;
        let pointer_captured = input_word & SgpMsg::EVENT_FLAG_POINTER_CAPTURED != 0;
        let focus_press = input_word & SgpMsg::EVENT_FLAG_FOCUS_PRESS != 0;
        let local_x = mouse_x.saturating_sub(self.client_x);
        let local_y = mouse_y.saturating_sub(self.client_y);
        let changed = buttons ^ self.prev_buttons;
        // words[2]: packed key event (0 = none). Read early so a focus-edge
        // transition cannot permanently drop a key that arrived in the same
        // poll — that was a common "terminal has focus but no typing" failure
        // mode for apps that handle FocusChanged and then expect the next
        // poll to still carry the key.
        let key_word = words[2];
        let wheel_event = if input_word & SgpMsg::EVENT_FLAG_WHEEL_VALID != 0 {
            let raw = ((packed & SgpMsg::EVENT_WHEEL_DELTA_MASK) >> SgpMsg::EVENT_WHEEL_DELTA_SHIFT)
                as u16;
            let delta = raw as i16;
            (delta != 0).then_some(Event::mouse_wheel(local_x, local_y, delta))
        } else {
            None
        };

        if focused != self.prev_focused {
            self.prev_focused = focused;
            // Never synthesize a press when focus returns, and never retain a
            // stale physical state after focus is lost.
            if focused && focus_press && changed != 0 {
                for btn in 0..3u8 {
                    let mask = 1u8 << btn;
                    if changed & mask != 0 && buttons & mask != 0 {
                        self.pending_event = Some(Event::mouse_down(local_x, local_y, btn));
                        break;
                    }
                }
            }
            // If no mouse edge was stashed, keep the key for the next poll so
            // FocusChanged does not steal the user's first keystroke.
            if self.pending_event.is_none() {
                if let Some(key_event) = self.decode_key(key_word) {
                    self.pending_event = Some(key_event);
                } else if let Some(wheel_event) = wheel_event {
                    self.pending_event = Some(wheel_event);
                }
            }
            self.prev_buttons = buttons;
            return Event::FocusChanged { focused };
        }
        let ownership_changed = pointer_owned != self.prev_pointer_owned
            || pointer_captured != self.prev_pointer_captured;
        if ownership_changed {
            self.prev_pointer_owned = pointer_owned;
            self.prev_pointer_captured = pointer_captured;
        }

        if let Some(key_event) = self.decode_key(key_word) {
            return key_event;
        }

        if let Some(wheel_event) = wheel_event {
            // Update tracking so stale movement is not replayed as
            // a redundant MouseMove on the next poll.
            self.prev_mouse_x = mouse_x;
            self.prev_mouse_y = mouse_y;
            return wheel_event;
        }

        // Detect button transitions (press/release) for each of the 3 buttons.
        // Priority: left > right > middle.
        for btn in 0..3u8 {
            let mask = 1u8 << btn;
            if changed & mask != 0 {
                let now_down = buttons & mask != 0;
                self.prev_buttons = buttons;
                self.prev_mouse_x = mouse_x;
                self.prev_mouse_y = mouse_y;
                return if now_down {
                    Event::mouse_down(local_x, local_y, btn)
                } else {
                    // Emit Click on left-button release for backwards compatibility.
                    if btn == 0 {
                        Event::click(local_x, local_y)
                    } else {
                        Event::mouse_up(local_x, local_y, btn)
                    }
                };
            }
        }

        if ownership_changed {
            return Event::PointerOwnership {
                owned: pointer_owned,
                captured: pointer_captured,
            };
        }

        // No button change — report movement if cursor moved.
        if mouse_x != self.prev_mouse_x || mouse_y != self.prev_mouse_y {
            self.prev_mouse_x = mouse_x;
            self.prev_mouse_y = mouse_y;
            return Event::mouse_move(local_x, local_y);
        }

        // Empty snapshot: wait out the idle budget so the app loop does not
        // spin at full CPU (44k+ EVENT_POLLs per session were observed).
        if let Some(ms) = idle_ms { idle_wait_remaining(self.idle_wait_ep, poll_started, ms); }
        Event::Tick
    }

    /// Poll the native input snapshot without converting physical keys to text.
    /// Resize notifications update the drawable mapping and are available via
    /// `take_window_event`. A missing snapshot carries no input.
    pub fn poll_window_snapshot(&mut self) -> Option<[u64; 8]> {
        self.event_counters.display_polls = self.event_counters.display_polls.wrapping_add(1);
        // Unbounded wait for the display reply — see doc comment above.
        let reply = ipc_call(
            self.display_ep,
            IpcMsg::with_label(SgpMsg::EVENT_POLL)
                .word(0, self.win_id)
                .word(
                    1,
                    SgpMsg::EVENT_RESIZE_PROTOCOL_V1
                        | (self.surface_generation & SgpMsg::EVENT_SURFACE_GENERATION_MASK),
                ),
        );
        if reply.label != SgpMsg::REPLY {
            return None;
        }

        if reply.words[3] & SgpMsg::EVENT_FLAG_WINDOW_VALID == 0 {
            self.event_counters.wrong_window_replies =
                self.event_counters.wrong_window_replies.wrapping_add(1);
            self.window_valid = false;
            return None;
        }
        self.window_valid = true;

        if reply.words[3] & SgpMsg::EVENT_FLAG_RESIZED != 0 {
            let Some(resized) = decode_resize_surface_reply(&reply) else {
                return None;
            };
            let Ok(mapped) = shm_map(resized.cap) else {
                // Keep the old valid pointer and generation. The compositor
                // will repeat its current generation on the next poll.
                return None;
            };

            let old_cap = self.shm_cap;
            self.buffer = mapped as *mut u32;
            self.buffer_size = resized.buffer_size;
            self.buffer_stride_pixels = resized.stride_pixels;
            self.shm_cap = resized.cap;
            self.surface_generation = resized.generation;
            self.pending_damage = Default::default();
            self.needs_full = true;
            self.width = resized.width;
            self.height = resized.height;
            CLIENT_WIDTH.store(resized.width, Ordering::Relaxed);
            CLIENT_HEIGHT.store(resized.height, Ordering::Relaxed);
            let _ = shm_free(old_cap);
            self.pending_window_event = Some(WindowEvent::Resized {
                width: resized.width,
                height: resized.height,
            });
            return None;
        }

        Some(reply.words)
    }

    /// Mark the current framebuffer contents as ready for composition.
    ///
    /// Frame publication waits without the generic short window-operation
    /// deadline. A timed-out state-changing call can be canceled before a busy
    /// compositor dequeues it, leaving a newly created window permanently
    /// non-visible. The display server always acknowledges accepted commits.
    pub fn commit(&mut self) {
        self.commit_reply();
    }

    pub fn supports_damage(&self) -> bool {
        self.damage_supported
    }

    pub fn invalidate_rect(&mut self, rect: Rect) {
        self.pending_damage.insert(rect);
    }

    pub fn invalidate_region(&mut self, region: &crate::damage::DamageRegion) {
        self.pending_damage.union(region);
    }

    pub fn invalidate_all(&mut self) {
        self.pending_damage = crate::damage::DamageRegion::full();
    }

    /// Publish changes since acceptance. Paint the entire canvas on creation
    /// and resize. A failed submission promotes the next retry to full.
    pub fn present_damage(&mut self, region: &crate::damage::DamageRegion) -> bool {
        self.invalidate_region(region);
        self.present_pending()
    }

    pub fn present_pending(&mut self) -> bool {
        let mut damage = self.pending_damage.clipped(self.width, self.height);
        if damage.is_empty() {
            return true;
        }
        if !self.damage_supported {
            return self.commit_reply();
        }
        if self.needs_full {
            damage = crate::damage::DamageRegion::full();
        }
        let offset = self.draw_buffer_offset();
        if offset != 0 {
            if damage.is_full() {
                unsafe {
                    ptr::copy_nonoverlapping(self.buffer.add(offset), self.buffer, self.frame_len());
                }
            } else {
                for rect in damage.rects() {
                    for row in rect.y as usize..rect.y as usize + rect.h as usize {
                        let start = row * self.buffer_stride_pixels as usize + rect.x as usize;
                        unsafe {
                            let dest = self.buffer.add(start);
                            ptr::copy_nonoverlapping(dest.add(offset), dest, rect.w as usize);
                        }
                    }
                }
            }
        }
        let msg = damage.publication(self.win_id, self.surface_generation).unwrap();
        let reply = ipc_call(self.display_ep, msg);
        let accepted = reply.label == SgpMsg::REPLY && reply.words[0] == self.surface_generation;
        self.needs_full = !accepted;
        self.pending_damage = if accepted { Default::default() } else { crate::damage::DamageRegion::full() };
        accepted
    }

    /// A protocol reply does not certify window ownership or scanout.
    pub fn commit_reply(&mut self) -> bool {
        self.commit_with_desktop_overlay([None; MAX_DESKTOP_OVERLAYS], false)
    }

    fn commit_with_desktop_overlay(
        &mut self,
        overlays: [Option<Rect>; MAX_DESKTOP_OVERLAYS],
        keep_focus: bool,
    ) -> bool {
        self.commit_observed_internal(overlays, keep_focus, || {})
    }

    pub fn commit_observed(&mut self, copied: impl FnOnce()) -> bool {
        self.commit_observed_internal([None; MAX_DESKTOP_OVERLAYS], false, copied)
    }

    fn commit_observed_internal(
        &mut self,
        overlays: [Option<Rect>; MAX_DESKTOP_OVERLAYS],
        keep_focus: bool,
        copied: impl FnOnce(),
    ) -> bool {
        let frame_len = self.frame_len();
        let draw_offset = self.draw_buffer_offset();
        if draw_offset != 0 {
            unsafe {
                // Draw into the hidden half of the shared mapping, then publish
                // the completed frame into the compositor-visible surface.
                ptr::copy_nonoverlapping(self.buffer.add(draw_offset), self.buffer, frame_len);
            }
        }
        copied();
        let mut msg = IpcMsg::with_label(if keep_focus {
            SgpMsg::COMMIT_DESKTOP_OVERVIEW
        } else {
            SgpMsg::COMMIT_FRAME
        })
        .word(0, self.win_id);
        for (index, overlay) in
            overlays
                .iter()
                .enumerate()
                .take(if keep_focus { 1 } else { MAX_DESKTOP_OVERLAYS })
        {
            let rect = overlay.unwrap_or_default();
            msg = msg
                .word(
                    1 + index * 2,
                    rect.x as u32 as u64 | ((rect.y as u32 as u64) << 32),
                )
                .word(2 + index * 2, rect.w as u64 | ((rect.h as u64) << 32));
        }
        let accepted = ipc_call(self.display_ep, msg).label == SgpMsg::REPLY;
        self.needs_full = true;
        self.pending_damage = if accepted { Default::default() } else { crate::damage::DamageRegion::full() };
        accepted
    }

    /// Tell the compositor to remove this window.
    ///
    /// Best-effort and idempotent: the display server simply ignores a
    /// `CLOSE_WINDOW` for a window it no longer tracks, so calling this more
    /// than once (e.g. from the event loop and again from `Drop`) is harmless.
    ///
    /// This must be sent explicitly because apps terminate via
    /// `ProcessExit::exit`, which diverges and therefore never runs the
    /// `Window` destructor. Without this the process dies but its window stays
    /// registered in the compositor — visible, frozen, and unable to receive
    /// input — until something force-closes it (Ctrl+W).
    fn notify_close(&self) {
        let _ = self.display_call(IpcMsg::with_label(SgpMsg::CLOSE_WINDOW).word(0, self.win_id));
    }

    /// Permit bounded owner cleanup when the compositor closes this window.
    /// The app still exits on close; a stuck owner is killed after the grace.
    pub fn set_close_grace(&self, milliseconds: u64) -> bool {
        matches!(ipc_call_timeout(self.display_ep, IpcMsg::with_label(SgpMsg::SET_CLOSE_GRACE)
            .word(0, self.win_id).word(1, milliseconds), WINDOW_IPC_TIMEOUT_MS),
            Ok(reply) if reply.label == SgpMsg::REPLY && reply.words[0] != 0)
    }

    pub fn set_size_hints(&self, hints: sunlight_ipc::sgp::SizeHints) -> bool {
        let pack = |[width, height]: [i32; 2]| width as u32 as u64 | ((height as u32 as u64) << 32);
        matches!(ipc_call_timeout(self.display_ep, IpcMsg::with_label(SgpMsg::SET_SIZE_HINTS)
            .word(0, self.win_id).word(1, pack(hints.min)).word(2, pack(hints.max)), WINDOW_IPC_TIMEOUT_MS),
            Ok(reply) if reply.label == SgpMsg::REPLY && reply.words[0] == 1)
    }

    pub fn set_client_size(&mut self, width: u32, height: u32) -> bool {
        let packed = u64::from(width) | (u64::from(height) << 32);
        if !matches!(ipc_call_timeout(self.display_ep, IpcMsg::with_label(SgpMsg::SET_CLIENT_SIZE)
            .word(0, self.win_id).word(1, packed), WINDOW_IPC_TIMEOUT_MS),
            Ok(reply) if reply.label == SgpMsg::REPLY && reply.words[0] == 1) {
            return false;
        }
        let _ = self.poll_window_snapshot();
        self.width == width && self.height == height
    }

    pub fn set_input_region(&self, rectangles: Option<&[[i32; 4]]>) -> bool {
        use SgpMsg::input_region::*;
        let send = |operation, left, right| {
            matches!(ipc_call_timeout(self.display_ep, IpcMsg::with_label(SgpMsg::INPUT_REGION)
                .word(0, self.win_id).word(1, operation).word(2,left).word(3,right), WINDOW_IPC_TIMEOUT_MS),
                Ok(reply) if reply.label == SgpMsg::REPLY && reply.words[0] == 1)
        };
        let Some(rectangles) = rectangles else { return send(RESET,0,0); };
        let pack = |x:i32,y:i32| x as u32 as u64 | ((y as u32 as u64)<<32);
        rectangles.len() <= LIMIT && send(BEGIN,0,0) && rectangles.iter().all(|&[x,y,r,b]|
            send(APPEND,pack(x,y),pack(r,b))) && send(APPLY,0,0)
    }

    /// Send a `CONFIGURE_WINDOW` message to update window type, state, and border
    /// flags after the window has been created.
    ///
    /// `flags` uses the same bit layout as the SGP `config_flags` field:
    /// - bits [1:0]: window type (0=Normal, 1=Dialog, 2=Desktop, 3=Widget)
    /// - bits [3:2]: state (0=Normal, 1=Minimized, 2=Maximized, 3=Fullscreen)
    /// - bit  [4]:   border (0=Full chrome, 1=None)
    /// - bit  [5]:   z-index type (0=Normal, 1=OnTop)
    /// - bits [12:6]: z-index value 1–100 (0 = keep default)
    /// - bits [18:17]: decoration
    /// - bits [20:19]: explicit surface material
    ///
    /// Passing `flags = 0` is a no-op (the display server interprets zero as
    /// "no flags change").
    pub fn configure_flags(&self, flags: u64) {
        if flags == 0 {
            return;
        }
        let _ = self.display_call(
            IpcMsg::with_label(SgpMsg::CONFIGURE_WINDOW)
                .word(0, self.win_id)
                .word(1, flags)
                .word(2, 0)
                .word(3, 0),
        );
    }

    /// Request a cursor shape for this window's client area.
    ///
    /// Sends [`SgpMsg::SET_CURSOR`] to the compositor.  The compositor
    /// overrides the client-area cursor only when the pointer is inside
    /// the client area; window-chrome cursors (resize borders,
    /// title-bar pointer, etc.) always take priority.
    ///
    /// Callers should avoid spurious re-requests: the compositor itself
    /// caches the last known cursor shape, but the IPC is synchronous
    /// and unnecessary calls waste time.
    pub fn set_cursor(&self, shape: CursorShape) {
        let packed = self.win_id | ((shape as u64) << 32);
        let _ = self.display_call(IpcMsg::with_label(SgpMsg::SET_CURSOR).word(0, packed));
    }

    /// Update the compositor title without retaining or leaking a title string.
    pub fn set_title(&self, title: &str) -> bool {
        let Ok((ptr, cap)) = shm_create(4096, 0) else {
            return false;
        };
        let bytes = title.as_bytes();
        let len = bytes.len().min(4095);
        unsafe {
            core::ptr::write_bytes(ptr, 0, 4096);
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, len);
        }
        let result = self.display_call(
            IpcMsg::with_label(SgpMsg::CONFIGURE_WINDOW)
                .word(0, self.win_id)
                .with_cap(0, cap),
        );
        let _ = shm_free(cap);
        result
    }

    /// Bring this application's window to the foreground.
    pub fn activate(&self) -> bool {
        self.display_call(IpcMsg::with_label(SgpMsg::ACTIVATE_WINDOW).word(0, self.win_id))
    }

    /// Build a `Canvas` wrapping the shared framebuffer.
    pub fn canvas(&mut self) -> Canvas<'_> {
        let frame_len = self.frame_len();
        let offset = self.draw_buffer_offset();
        let pixels = unsafe { core::slice::from_raw_parts_mut(self.buffer.add(offset), frame_len) };
        Canvas::new(pixels, self.buffer_stride_pixels, self.width, self.height)
    }

    /// Take a pending host/window-system event. Applications using [`run`](Self::run)
    /// receive these through [`App::window_event`]; manual event loops can use
    /// this method after `poll_event` returns.
    pub fn take_window_event(&mut self) -> Option<WindowEvent> {
        self.pending_window_event.take()
    }

    /// Run the application event loop.
    ///
    /// This is a convenience wrapper around [`Window::run_with`] that
    /// uses [`App`] and `Theme::sunlight_dark()`.
    pub fn run<A: App>(&mut self, app: &mut A) {
        let theme = Theme::sunlight_dark();
        self.run_with(app, &theme);
    }

    /// Run the event loop with a custom theme.
    pub fn run_with<A: App>(&mut self, app: &mut A, theme: &Theme) {
        take_close_requested();
        launch_trace::log_phase_now(
            self.launch_trace,
            self.title,
            "first_frame_or_first_draw",
            Some(sunlight_ipc::getpid()),
        );
        // Paint and commit the initial UI shell immediately so the window
        // appears on screen before any deferred/expensive work starts.
        {
            let mut c = self.canvas();
            app.view(&mut c, theme);
            self.commit_with_desktop_overlay(
                app.desktop_overlay_rects(),
                app.desktop_overlay_keeps_focus(),
            );
        }

        // First frame is committed and visible. Fire on_ready() so the app
        // can kick off deferred work (filesystem discovery, network probing,
        // metadata refresh) without blocking the initial paint.
        // If on_ready() requests a redraw we honour it right away.
        launch_trace::log_phase_now(
            self.launch_trace,
            self.title,
            "on_ready_start",
            Some(sunlight_ipc::getpid()),
        );
        if app.on_ready() {
            let mut c = self.canvas();
            app.view(&mut c, theme);
            self.commit_with_desktop_overlay(
                app.desktop_overlay_rects(),
                app.desktop_overlay_keeps_focus(),
            );
        }
        launch_trace::log_phase_now(
            self.launch_trace,
            self.title,
            "on_ready_done",
            Some(sunlight_ipc::getpid()),
        );

        let mut local_tick_streak = 0u8;
        loop {
            let timeout_ms = app.poll_timeout_ms();
            // Runnable apps receive a bounded local burst, then one bounded
            // display poll. This preserves input-independent progress without
            // allowing continuous execution to starve pointer/key snapshots.
            let event = if should_deliver_local_tick(timeout_ms, local_tick_streak) {
                local_tick_streak += 1;
                self.event_counters.local_ticks = self.event_counters.local_ticks.wrapping_add(1);
                Event::Tick
            } else {
                if timeout_ms == 0 {
                    self.event_counters.interleaved_polls =
                        self.event_counters.interleaved_polls.wrapping_add(1);
                }
                local_tick_streak = 0;
                self.poll_event_timeout(if timeout_ms == 0 {
                    RUNNABLE_EVENT_POLL_TIMEOUT_MS
                } else {
                    timeout_ms
                })
            };
            if !matches!(event, Event::Tick) {
                self.event_counters.events_available =
                    self.event_counters.events_available.wrapping_add(1);
                self.event_counters.events_dequeued =
                    self.event_counters.events_dequeued.wrapping_add(1);
            }
            let event_poll_redraw = app.event_poll_counters(self.event_counters);
            let window_event_redraw = self
                .take_window_event()
                .map(|event| app.window_event(event))
                .unwrap_or(false);

            // Redraw requested?
            let needs_redraw = app.update(event) || event_poll_redraw || window_event_redraw;

            // Apply any cursor shape the app requested during update().
            if let Some(shape) = take_requested_cursor() {
                if shape != self.current_cursor {
                    self.set_cursor(shape);
                    self.current_cursor = shape;
                }
            }

            if take_close_requested() {
                // Remove our window from the compositor before returning. The
                // caller will `ProcessExit::exit`, which skips `Drop`, so this
                // is the only point the close actually reaches the display
                // server on a normal self-close.
                self.notify_close();
                break;
            }

            if !self.window_valid {
                break;
            }

            if needs_redraw {
                let mut c = self.canvas();
                app.view(&mut c, theme);
                self.commit_with_desktop_overlay(
                    app.desktop_overlay_rects(),
                    app.desktop_overlay_keeps_focus(),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        decode_key_event_word, decode_resize_surface_reply, should_deliver_local_tick,
        window_create_timeout_ms, Event, WindowDecoration, WindowEvent,
        MAX_LOCAL_TICKS_BEFORE_EVENT_POLL,
    };
    use sunlight_ipc::{CapabilityToken, IpcMsg, SgpMsg};

    fn resize_reply(width: u32, height: u32, generation: u64) -> IpcMsg {
        IpcMsg::with_label(SgpMsg::REPLY)
            .word(0, u64::from(width) | (u64::from(height) << 32))
            .word(1, generation)
            .word(
                2,
                u64::from(width.saturating_mul(4))
                    | (u64::from(width.saturating_mul(height).saturating_mul(4)) << 32),
            )
            .word(
                3,
                SgpMsg::EVENT_FLAG_WINDOW_VALID | SgpMsg::EVENT_FLAG_RESIZED,
            )
            .with_cap(0, CapabilityToken(7))
    }

    #[test]
    fn physical_controls_preserve_enter_identity_for_opted_in_windows() {
        let main =
            sunlight_ipc::pack_key_event(0x1c, true, false, false, false, false, Some(b'\r'));
        let keypad = sunlight_ipc::pack_key_event(0x1c, true, false, false, false, false, None)
            | sunlight_ipc::KEY_EXTENDED;
        assert_eq!(decode_key_event_word(main), Some(Event::Key('\n')));
        for (raw, expected_extended) in [(main, false), (keypad, true)] {
            assert!(matches!(
                super::decode_key_event_word_with_controls(raw, true),
                Some(Event::KeyPress { keycode: 0x1c, pressed: true, extended, .. })
                    if extended == expected_extended
            ));
        }
        let text = sunlight_ipc::pack_text_commit('a');
        assert_eq!(
            super::decode_key_event_word_with_controls(text, true),
            Some(Event::Key('a'))
        );
    }

    #[test]
    fn unicode_commits_reject_malformed_words_and_do_not_duplicate_text() {
        let physical = sunlight_ipc::pack_key_event(0x4b, true, false, false, false, false, None)
            | sunlight_ipc::KEY_EXTENDED;
        assert!(matches!(
            decode_key_event_word(physical),
            Some(Event::KeyPress {
                extended: true,
                keycode: 0x4b,
                ..
            })
        ));
        for c in ['é', 'م', '😠', '\u{301}'] {
            assert_eq!(
                decode_key_event_word(sunlight_ipc::pack_text_commit(c)),
                Some(Event::Key(c))
            );
        }
        for word in [0xd800, 0x110000, 1 << 40] {
            assert_eq!(
                decode_key_event_word(sunlight_ipc::TEXT_COMMIT_TAG | word),
                None
            );
        }
        let raw = sunlight_ipc::pack_key_event(0x1e, true, false, false, false, false, Some(b'a'))
            | (1 << 56);
        assert!(matches!(
            decode_key_event_word(raw),
            Some(Event::KeyPress { .. })
        ));
    }

    #[test]
    fn printable_clipboard_chords_keep_modifiers() {
        for (keycode, ascii) in [(0x2E, b'c'), (0x2D, b'x'), (0x2F, b'v'), (0x1E, b'a')] {
            let packed =
                sunlight_ipc::pack_key_event(keycode, true, false, true, false, false, Some(ascii));
            assert!(
                matches!(decode_key_event_word(packed), Some(Event::KeyPress { keycode: code, ctrl: true, pressed: true, .. }) if code == keycode)
            );
            let plain = sunlight_ipc::pack_key_event(
                keycode,
                true,
                false,
                false,
                false,
                false,
                Some(ascii),
            );
            assert!(
                matches!(decode_key_event_word(plain), Some(Event::Key(ch)) if ch == ascii as char)
            );
        }
    }

    #[test]
    fn decoration_flag_bits_match_protocol_layout() {
        assert_eq!(WindowDecoration::Normal.config_flag_bits(), 0);
        assert_eq!(WindowDecoration::CompactClose.config_flag_bits(), 1 << 17);
        assert_eq!(
            WindowDecoration::CompactCloseMinimize.config_flag_bits(),
            2 << 17
        );
        assert_eq!(WindowDecoration::HiddenOverlay.config_flag_bits(), 3 << 17);
    }

    #[test]
    fn runnable_local_ticks_are_bounded_by_an_event_poll() {
        for streak in 0..MAX_LOCAL_TICKS_BEFORE_EVENT_POLL {
            assert!(should_deliver_local_tick(0, streak));
        }
        assert!(!should_deliver_local_tick(
            0,
            MAX_LOCAL_TICKS_BEFORE_EVENT_POLL
        ));
        assert!(!should_deliver_local_tick(16, 0));
    }

    #[test]
    fn window_create_timeout_scales_with_surface_allocation() {
        assert_eq!(window_create_timeout_ms(1, 1), 3_000);
        assert_eq!(window_create_timeout_ms(960, 620), 5_000);
        assert_eq!(window_create_timeout_ms(1220, 760), 6_000);
        assert_eq!(window_create_timeout_ms(8192, 8192), 15_000);
    }

    #[test]
    fn resize_reply_carries_authoritative_client_geometry() {
        let decoded = decode_resize_surface_reply(&resize_reply(1024, 700, 2)).unwrap();
        assert_eq!((decoded.width, decoded.height), (1024, 700));
        assert_eq!(decoded.stride_pixels, 1024);
        assert_eq!(decoded.buffer_size, 1024 * 700 * 4);
        assert_eq!(decoded.generation, 2);
    }

    #[test]
    fn resize_reply_rejects_tiny_invalid_and_oversized_surfaces() {
        assert!(decode_resize_surface_reply(&resize_reply(0, 1, 2)).is_none());
        assert!(decode_resize_surface_reply(&resize_reply(1, 0, 2)).is_none());
        assert!(decode_resize_surface_reply(&resize_reply(8193, 1, 2)).is_none());
        assert!(decode_resize_surface_reply(&resize_reply(1, 8193, 2)).is_none());
        assert!(decode_resize_surface_reply(&resize_reply(1, 1, 0)).is_none());

        let truncated = resize_reply(10, 10, 2).word(2, 40 | (399u64 << 32));
        assert!(decode_resize_surface_reply(&truncated).is_none());
    }

    #[test]
    fn resize_window_event_is_typed_and_exact() {
        assert_eq!(
            WindowEvent::Resized {
                width: 800,
                height: 600
            },
            WindowEvent::Resized {
                width: 800,
                height: 600
            },
        );
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // Normal window lifecycle cleanup: tell the compositor to forget this
        // window before we release our local SHM mapping. Drop must stay best-effort.
        let _closed = self.display_call(IpcMsg::with_label(SgpMsg::CLOSE_WINDOW).word(0, self.win_id));
        // Client-side SHM cleanup still happens even if the display server is
        // already gone or the process is exiting.
        let _released = shm_free(self.shm_cap);
        let _destroyed = sunlight_ipc::endpoint_destroy(self.idle_wait_ep);
        #[cfg(feature = "deadline-clock")]
        sunlight_ipc::debug_log(&alloc::format!(
            "HR06B window={} close_ack={} shm={} idle_endpoint={}\n",
            self.win_id, _closed, _released.is_ok(), _destroyed
        ));
    }
}

/// Application trait — the primary interface for GUI programs.
///
/// Implementations define what to draw each frame and how to respond to
/// user input. The framework handles the event loop, IPC, and commit cycle.
///
/// # Startup responsiveness
///
/// The framework guarantees that `view()` is called and committed **before**
/// `on_ready()` is invoked, so the window shell is always visible to the user
/// before any deferred startup work begins.
///
/// Preferred pattern for apps that need to load data at startup:
///
/// This illustrative fragment assumes application-specific fields and methods.
///
/// ```text
/// fn view(&mut self, canvas: &mut Canvas, theme: &Theme) {
///     // Draw the window skeleton / loading placeholder immediately.
/// }
///
/// fn on_ready(&mut self) -> bool {
///     // Now kick off the expensive part: scan the filesystem, probe network,
///     // refresh metadata, etc.  Return true to request a redraw once done.
///     self.load_directory("/home");
///     true  // redraw with real content
/// }
///
/// fn update(&mut self, event: Event) -> bool {
///     // For work that must be chunked across ticks, do one small piece here
///     // each time Event::Tick fires (every ~200 ms) — this avoids blocking
///     // the event loop for long operations.
///     if matches!(event, Event::Tick) && self.pending_scan {
///         self.scan_next_chunk();
///     }
///     false
/// }
/// ```
pub trait App {
    /// Desktop-only modal rectangles, published with the painted frame. The
    /// compositor restores each region above applications and gives the desktop
    /// input until the next commit clears them. Ordinary windows ignore them.
    fn desktop_overlay_rects(&self) -> [Option<Rect>; MAX_DESKTOP_OVERLAYS] {
        let mut overlays = [None; MAX_DESKTOP_OVERLAYS];
        overlays[0] = self.desktop_overlay_rect();
        overlays
    }

    /// Keep the currently focused app while routing input to a desktop overlay.
    fn desktop_overlay_keeps_focus(&self) -> bool {
        false
    }

    /// Compatibility for applications publishing a single desktop overlay.
    fn desktop_overlay_rect(&self) -> Option<Rect> {
        None
    }

    /// Draw the current application state into the canvas.
    ///
    /// Called immediately at startup (before `on_ready`) and whenever
    /// `update()` or `on_ready()` returns `true`.
    fn view(&mut self, canvas: &mut Canvas, theme: &Theme);

    /// Handle an incoming event.
    ///
    /// Return `true` to request a redraw (your `view()` will be called).
    fn update(&mut self, event: Event) -> bool;

    /// Handle a host/window-system event. The default preserves existing
    /// applications; responsive roots opt in here and invalidate layout once.
    fn window_event(&mut self, _event: WindowEvent) -> bool {
        false
    }

    /// Maximum event-poll sleep between update opportunities. Returning zero
    /// requests an immediate app-local [`Event::Tick`] without a display IPC
    /// round trip. The default preserves the normal low-idle-CPU 200 ms cadence.
    /// Apps should request immediate ticks only for bounded cooperative work.
    fn poll_timeout_ms(&self) -> u64 {
        POLL_TIMEOUT_MS
    }

    /// Receive monotonic evidence from the window event route. The default is
    /// a no-op; runtimes can retain or log it alongside their own input state.
    fn event_poll_counters(&mut self, _counters: EventPollCounters) -> bool {
        false
    }

    /// Called once after the **first frame is committed and visible** on screen.
    ///
    /// Use this hook to defer non-critical startup work — filesystem discovery,
    /// volume probing, network discovery, metadata refresh — so the window
    /// shell appears immediately even when that work is slow.
    ///
    /// Return `true` to request a redraw after this call completes.
    ///
    /// The default implementation is a no-op — existing apps that do not
    /// override this method continue to behave exactly as before.
    fn on_ready(&mut self) -> bool {
        false
    }
}
