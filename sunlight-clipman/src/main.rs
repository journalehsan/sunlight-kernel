#![no_std]
#![no_main]
#![allow(static_mut_refs)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use sun_font::advanced::{FontCache, SizedFont};

use sunlight_clipd::{decode_summary_list, ClipboardKind, ClipboardSummary};
use sunlight_ipc::{debug_log, ProcessExit};
use sunlight_ui::{
    clipboard::{self, ClipboardError},
    request_close,
    widgets::RichLabel,
    App, Canvas, Event, Point, Rect, Theme, VecText, Window, WindowConfig, WindowDecoration,
    WindowEvent,
};

const WIN_W: u32 = 360;
const WIN_H: u32 = 420;
const HEADER_H: i32 = 40;
const FOOTER_H: i32 = 24;
const PAD: i32 = 12;
const ROW_H: i32 = 83;
const LATIN: &[u8] = include_bytes!("../../docs/fonts/Inter/static/Inter_18pt-Regular.ttf");
const ARABIC: &[u8] = include_bytes!("../fonts/NotoNaskhArabic-Regular.ttf");

const KEY_ESC: u8 = 0x01;
const KEY_ENTER: u8 = 0x1C;
const KEY_UP: u8 = 0x48;
const KEY_DOWN: u8 = 0x50;

#[global_allocator]
static ALLOCATOR: sunlight_libc::alloc::SunlightAlloc = sunlight_libc::alloc::SunlightAlloc;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    debug_log("[CLIPMAN] panic\n");
    ProcessExit::exit(101);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LoadState {
    Loading,
    Ready,
    Empty,
    ServiceUnavailable,
    Error,
}

struct ClipmanApp<'a> {
    font: SizedFont<'a, 'static>,
    font_context: &'a RefCell<FontCache<'static>>,
    width: u32,
    height: u32,
    items: Vec<ClipboardSummary>,
    load_state: LoadState,
    selected: usize,
    hover: Option<usize>,
    status: String,
    ready_draws: u8,
}

impl<'a> ClipmanApp<'a> {
    fn new(font: SizedFont<'a, 'static>, font_context: &'a RefCell<FontCache<'static>>) -> Self {
        Self {
            font,
            font_context,
            width: WIN_W,
            height: WIN_H,
            items: Vec::new(),
            load_state: LoadState::Loading,
            selected: 0,
            hover: None,
            ready_draws: 0,
            status: String::from("Loading clipboard history"),
        }
    }

    fn trace_cache(&self) {
        let (layout, masks) = self.font_context.borrow().stats();
        clipboard::trace(format_args!(
            "[CLIPMAN] pid={} close layout_bytes={} mask_bytes={} layout_hits={} mask_hits={}\n",
            sunlight_ipc::getpid(),
            layout.bytes,
            masks.bytes,
            layout.hits,
            masks.hits,
        ));
    }

    fn reload(&mut self) {
        let started = sunlight_ipc::monotonic_millis();
        let mut page = [0; clipboard::MAX_ITEM_BYTES];
        let result = clipboard::list_history_into(&mut page).and_then(|len| {
            if len == 0 {
                return Ok(Vec::new());
            }
            decode_summary_list(&page[..len]).map_err(|_| ClipboardError::Invalid)
        });
        self.items.clear();
        self.hover = None;
        match result {
            Ok(list) if list.is_empty() => {
                self.load_state = LoadState::Empty;
                self.status = String::from("Clipboard history is empty");
            }
            Ok(list) => {
                self.selected = list.iter().position(|item| item.is_current).unwrap_or(0);
                self.items = list;
                self.load_state = LoadState::Ready;
                self.status = String::from("Enter or click to select");
            }
            Err(err) => self.show_error(err),
        }
        clipboard::trace(format_args!(
            "[CLIPMAN] pid={} refresh_ms={} rows={} status={}\n",
            sunlight_ipc::getpid(),
            sunlight_ipc::monotonic_millis().saturating_sub(started),
            self.items.len(),
            self.status,
        ));
    }

    fn show_error(&mut self, err: ClipboardError) {
        self.load_state = if err == ClipboardError::Unavailable {
            LoadState::ServiceUnavailable
        } else {
            LoadState::Error
        };
        self.status = String::from(err.message());
    }

    fn content_rect(&self) -> Rect {
        Rect::new(
            0,
            HEADER_H,
            self.width,
            self.height.saturating_sub((HEADER_H + FOOTER_H) as u32),
        )
    }

    fn row_rect(&self, index: usize) -> Rect {
        Rect::new(
            PAD,
            HEADER_H + 8 + index as i32 * ROW_H,
            self.width.saturating_sub((PAD as u32) * 2),
            (ROW_H - 6) as u32,
        )
    }

    fn item_at(&self, x: i32, y: i32) -> Option<usize> {
        let point = Point::new(x, y);
        if !self.content_rect().contains(point) {
            return None;
        }
        (0..self.items.len()).find(|&index| self.row_rect(index).contains(point))
    }

    fn select_current(&mut self) -> bool {
        let Some(item) = self.items.get(self.selected) else {
            return false;
        };
        match clipboard::select_history_item(item.id, item.created_at_ms) {
            Ok(()) => {
                self.trace_cache();
                request_close();
            }
            Err(ClipboardError::Empty) => {
                self.reload();
                if matches!(self.load_state, LoadState::Ready | LoadState::Empty) {
                    self.status = String::from("Clipboard item is no longer available");
                }
            }
            Err(err) => {
                self.items.clear();
                self.show_error(err);
            }
        }
        true
    }

    fn move_selection(&mut self, delta: i32) -> bool {
        if self.items.is_empty() {
            return false;
        }
        let len = self.items.len() as i32;
        let next = (self.selected as i32 + delta).clamp(0, len - 1) as usize;
        if next != self.selected {
            self.selected = next;
            return true;
        }
        false
    }

    fn kind_marker(kind: ClipboardKind) -> &'static str {
        match kind {
            ClipboardKind::Text => "TXT",
            ClipboardKind::FileList => "FIL",
            ClipboardKind::Binary => "BIN",
        }
    }

    fn age_text(created_at_ms: u64) -> String {
        let now = sunlight_ipc::monotonic_millis();
        let delta = now.saturating_sub(created_at_ms);
        if delta < 1_000 {
            String::from("now")
        } else if delta < 60_000 {
            let mut out = String::new();
            append_u64(&mut out, delta / 1_000);
            out.push('s');
            out
        } else if delta < 3_600_000 {
            let mut out = String::new();
            append_u64(&mut out, delta / 60_000);
            out.push('m');
            out
        } else {
            let mut out = String::new();
            append_u64(&mut out, delta / 3_600_000);
            out.push('h');
            out
        }
    }
}

impl App for ClipmanApp<'_> {
    fn view(&mut self, canvas: &mut Canvas, theme: &Theme) {
        let panel = Rect::new(0, 0, self.width, self.height);
        canvas.fill_rect(panel, theme.panel);
        canvas.draw_rect(panel, theme.border);
        canvas.fill_rect(
            Rect::new(0, 0, self.width, HEADER_H as u32),
            theme.panel_alt,
        );
        canvas.hbar(0, HEADER_H - 1, self.width, 1, theme.border);
        canvas.draw_text(12, 14, "Sunlight Clipman", theme.text);
        canvas.draw_text((self.width as i32) - 84, 14, "Win+V", theme.accent);

        match self.load_state {
            LoadState::Ready => {
                let started = sunlight_ipc::monotonic_millis();
                let content = self.content_rect();
                if content.h == 0 {
                    return;
                }
                let mut canvas = canvas.sub_canvas(content);
                for (index, item) in self.items.iter().enumerate() {
                    let mut rect = self.row_rect(index);
                    rect.y -= HEADER_H;
                    let Some(clip) = rect.intersect(Rect::new(0, 0, canvas.width, canvas.height))
                    else {
                        break;
                    };
                    let mut canvas = canvas.sub_canvas(clip);
                    rect.x -= clip.x;
                    rect.y -= clip.y;
                    let hovered = self.hover == Some(index);
                    let selected = self.selected == index;
                    let bg = if selected {
                        theme.panel_alt
                    } else if hovered {
                        theme.panel_alt.lighten(12)
                    } else if index % 2 == 0 {
                        theme.panel
                    } else {
                        theme.panel_alt
                    };
                    canvas.fill_rect(rect, bg);
                    canvas.draw_rect(rect, if selected { theme.accent } else { theme.border });

                    let marker_rect = Rect::new(rect.x + 8, rect.y + 8, 38, 22);
                    canvas.fill_rect(
                        marker_rect,
                        if selected { theme.accent } else { theme.border },
                    );
                    canvas.draw_text(
                        marker_rect.x + 7,
                        marker_rect.y + 7,
                        Self::kind_marker(item.kind),
                        if selected {
                            theme.text_on_accent
                        } else {
                            theme.text_dim
                        },
                    );

                    let mime = fit_text(&item.mime, 18);
                    let meta = {
                        let mut out = String::new();
                        out.push_str(&mime);
                        out.push(' ');
                        out.push('|');
                        out.push(' ');
                        append_u64(&mut out, item.size as u64);
                        out.push('b');
                        out.push(' ');
                        out.push('|');
                        out.push(' ');
                        out.push_str(&Self::age_text(item.created_at_ms));
                        out
                    };
                    let line_height = self.font.line_height();
                    let preview_height = rect.h.saturating_sub(18) / line_height * line_height;
                    let preview = Rect::new(
                        rect.x + 56,
                        rect.y + 4,
                        rect.w.saturating_sub(64),
                        preview_height,
                    );
                    if let Some(label) = RichLabel::new(preview, &item.summary, &self.font) {
                        label.draw(&mut canvas, theme);
                    }
                    canvas.draw_text(rect.x + 56, rect.bottom() - 13, &meta, theme.text_dim);
                    if item.is_current {
                        canvas.draw_text(marker_rect.x + 7, rect.y + 37, "Now", theme.text_dim);
                    }
                }
                if self.ready_draws < 2 {
                    self.ready_draws += 1;
                    clipboard::trace(format_args!(
                        "[CLIPMAN] pid={} draw={} ms={} heap_live={}\n",
                        sunlight_ipc::getpid(),
                        self.ready_draws,
                        sunlight_ipc::monotonic_millis().saturating_sub(started),
                        sunlight_libc::alloc::heap_stats().requested_user_bytes,
                    ));
                }
            }
            LoadState::Empty => {
                canvas.draw_text(74, 172, "Clipboard history is empty", theme.text);
                canvas.draw_text(88, 194, "Copy something to see it here", theme.text_dim);
            }
            LoadState::ServiceUnavailable => {
                canvas.draw_text(72, 172, "Clipboard service unavailable", theme.danger);
                canvas.draw_text(90, 194, "Refocus or reopen to retry", theme.text_dim);
            }
            LoadState::Error => {
                canvas.draw_text(100, 172, "Clipboard error", theme.danger);
                let line = fit_text(&self.status, 46);
                canvas.draw_text(28, 194, &line, theme.text_dim);
            }
            LoadState::Loading => {
                canvas.draw_text(132, 184, "Loading...", theme.text);
            }
        }

        canvas.hbar(
            0,
            (self.height as i32) - FOOTER_H,
            self.width,
            1,
            theme.border,
        );
        canvas.fill_rect(
            Rect::new(
                0,
                (self.height as i32) - FOOTER_H + 1,
                self.width,
                (FOOTER_H - 1) as u32,
            ),
            theme.panel_alt,
        );
        let footer = fit_text(&self.status, 52);
        canvas.draw_text(10, (self.height as i32) - 16, &footer, theme.text_dim);
    }

    fn window_event(&mut self, event: WindowEvent) -> bool {
        let WindowEvent::Resized { width, height } = event;
        self.width = width;
        self.height = height;
        self.hover = None;
        true
    }

    fn update(&mut self, event: Event) -> bool {
        match event {
            Event::MouseDown { x, y, button: 0 } => {
                clipboard::trace(format_args!(
                    "[CLIPMAN] pid={} down x={x} y={y}\n",
                    sunlight_ipc::getpid(),
                ));
            }
            Event::FocusChanged { focused: true } => {
                // Initial activation and later focus changes use the same path.
                self.reload();
                return true;
            }
            Event::MouseMove { x, y } => {
                let hover = self.item_at(x, y);
                if hover != self.hover {
                    self.hover = hover;
                    if let Some(index) = hover {
                        self.selected = index;
                    }
                    return true;
                }
            }
            Event::Click { x, y } => {
                let hit = self.item_at(x, y);
                clipboard::trace(format_args!(
                    "[CLIPMAN] pid={} click x={x} y={y} item={:?}\n",
                    sunlight_ipc::getpid(),
                    hit.map(|index| self.items[index].id),
                ));
                if let Some(index) = hit {
                    self.selected = index;
                    return self.select_current();
                }
            }
            Event::KeyPress {
                keycode: KEY_ESC,
                pressed: true,
                ..
            } => {
                self.trace_cache();
                request_close();
                return true;
            }
            Event::KeyPress {
                keycode: KEY_UP,
                pressed: true,
                ..
            } => return self.move_selection(-1),
            Event::KeyPress {
                keycode: KEY_DOWN,
                pressed: true,
                ..
            } => return self.move_selection(1),
            Event::KeyPress {
                keycode: KEY_ENTER,
                pressed: true,
                ..
            } => return self.select_current(),
            Event::Key('\n') => return self.select_current(),
            _ => {}
        }
        false
    }
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    let started = sunlight_ipc::monotonic_millis();
    let Some(catalog) = FontCache::new(&[LATIN, ARABIC]) else {
        debug_log("[CLIPMAN] could not register preview fonts\n");
        ProcessExit::exit(1);
    };
    let context = RefCell::new(catalog);
    let Some(font) = SizedFont::new(&context, 16, 0) else {
        ProcessExit::exit(1);
    };
    let mut app = ClipmanApp::new(font, &context);
    let mut window = match Window::connect(WindowConfig {
        width: WIN_W,
        height: WIN_H,
        title: "Sunlight Clipman",
        decoration: WindowDecoration::HiddenOverlay,
    }) {
        Some(window) => window,
        None => ProcessExit::exit(1),
    };
    let theme = if cfg!(feature = "light-theme") {
        Theme::sunlight_light()
    } else {
        Theme::sunlight_dark()
    };
    clipboard::trace(format_args!(
        "[CLIPMAN] pid={} startup_ms={} font_bytes={} heap_live={}\n",
        sunlight_ipc::getpid(),
        sunlight_ipc::monotonic_millis().saturating_sub(started),
        LATIN.len() + ARABIC.len(),
        sunlight_libc::alloc::heap_stats().requested_user_bytes,
    ));
    window.run_with(&mut app, &theme);
    ProcessExit::exit(0);
}

fn fit_text(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return String::from(text);
    }
    let mut out = String::new();
    for ch in text.chars().take(max_chars.saturating_sub(1)) {
        out.push(if ch.is_control() { ' ' } else { ch });
    }
    out.push('…');
    out
}

fn append_u64(out: &mut String, mut value: u64) {
    if value == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 20];
    let mut len = 0usize;
    while value > 0 {
        buf[len] = b'0' + (value % 10) as u8;
        value /= 10;
        len += 1;
    }
    while len > 0 {
        len -= 1;
        out.push(buf[len] as char);
    }
}
