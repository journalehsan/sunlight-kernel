//! Vortex Shell — SunlightOS desktop surface.
//!
//! Renders the wallpaper fullscreen plus two shell panel strips:
//!   • Top bar:    [☀ workspaces]  [App Title / SunlightOS]  [status cluster]
//!   • Bottom bar: [overview|sidebar|settings]  [grid|term|tasks|calc]  [Search…]
//!
//! Top-right status cluster (implemented here):
//!   [power] [network] [battery] HH:MM AM/PM
//!
//! Clock source: "tz" service via TzMsg::GET_LOCAL_TIME (civil fields plus weekday).
//!   Same path used internally by sunlight-top (telemetry fill_local_time calls tz).
//!   Compact 12h format (e.g. "5:29 AM").
//!
//! Network status source: "networkd" via NetworkdMsg::LIST_INTERFACES + unpack_iface_summary.
//!   Any non-Loopback iface with link in {Up, Carrier} => connected glyph (green).
//!   Only loopback or none => disabled glyph. Direct IPC, not shelling to networkctl.
//!
//! Battery: static placeholder icon. No ACPI queries.
//!   TODO(battery): integrate real battery via powerd context or future battery service.
//!
//! Top-bar power button: icon only, click is a no-op. Session/power actions
//!   (Sleep/Restart/Shut Down) live in the Start Menu footer instead — see
//!   `start_menu.rs` and `docs/GUI/START_MENU.md`. Restart/Shut Down call
//!   `sunlight_libc::power` directly (kernel `PowerCtl` syscall / ACPI);
//!   Sleep has no kernel support yet and just shows a notification.
//!
//! Start Menu: dark, structured app launcher opened via the dock's grid icon.
//!   Search, Pinned/All Apps/Recent sections, footer power actions. See
//!   `start_menu.rs` for the view model/layout and `docs/GUI/START_MENU.md`
//!   for the architecture writeup and known limitations.
//!
//! Update frequency: driven by Window::POLL_TIMEOUT_MS (~200 ms Event::Tick).
//!   Redraw is requested only on visible change (minute rollover or net state flip)
//!   to keep commits minimal. The shell uses double-buffered SHM; full view() on
//!   dirty still yields no visible flicker for small status updates.
//!
//! Constraints observed:
//!   - No battery driver logic.
//!   - No networkd changes.
//!   - sunlight-top left unchanged.
//!   - Existing shell appearance and layout preserved.
//!
//! Deliverables (this file):
//!   changed files: services/sunlight-vortex-shell/src/main.rs
//!   clock source used: "tz" (TzMsg::GET_LOCAL_TIME)
//!   network status source used: "networkd" (LIST_INTERFACES + IfaceSummary)
//!   update frequency: ~200 ms Tick (POLL_TIMEOUT_MS), redraw only on content change
//!   fake battery behavior: static icon (BAT_ROWS), no queries
//!   TODOs: see TODO(battery) marker above.

#![cfg_attr(all(not(test), not(feature = "native-svg")), no_std)]
#![cfg_attr(all(not(test), not(feature = "native-svg")), no_main)]

extern crate alloc;

mod calendar_math;
mod lock_presenter;
mod search_palette;
mod sidebar;
mod start_menu;
mod workspace_switcher;

use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicBool, Ordering};
use sun_font::{self, draw_text_vcenter, measure_text, FontRole, TextStyle};
use sunlight_audio::VolumeIconKind;
use sunlight_audiod::{AudioClient, AudioClientError, AudioSnapshot};
use sunlight_calendar::{
    build_selected_day_previews, SelectedDayReminderPreview, SelectedDayTaskPreview,
};
use sunlight_ipc::{
    current_process_generation, debug_log, get_time_utc, ipc_call_timeout,
    launch_trace::{self, LaunchSource, LaunchTrace},
    monotonic_millis, nameserver_lookup, nameserver_lookup_timeout, notification_dnd_enabled,
    notification_kv_get_into, notification_kv_put, notification_set_dnd, process_is_alive,
    process_yield, query_display_metrics, shm_alloc, shm_free, shm_map, show_notification,
    CapabilityToken, DisplayMetrics, IpcMsg, MezzoMsg, NotificationKind, NotificationPriority,
    ProcessExit, SessionAction, SessionMsg, SgpMsg, TzMsg, NOTIFICATION_RECENT_KEY,
    SAFE_FALLBACK_H, SAFE_FALLBACK_W, SESSION_ENDPOINT, SESSION_PROTOCOL_VERSION, SHM_PAGE,
};
use sunlight_libc::{self as libc, sun_exec, sun_open, DirEntry, FT_DIR};
use sunlight_networkd::{
    DerivedConnectionState, NetworkClient, NetworkPanelSummary, SnapshotError,
};
use sunlight_reminders::{
    by_date_list_key as reminder_due_date_list_key, decode_task,
    parse_id_list as parse_task_id_list, reminder_date_list_key, task_key,
};
use sunlight_shell_appstate::{
    AppId as AppStateAppId, AppRunState, RunningAppRegistry, WindowSnapshot as AppStateWindow,
    APP_COUNT,
};
use sunlight_telemetry::{SystemSnapshot, Telemetry};
use sunlight_ui::{
    image::{
        decode_simg,
        icon_theme::{self, category as icon_category, name as icon_name},
        mime_icon, IconImage, RgbaImage,
    },
    set_client_cursor, App, Canvas, Color, CursorShape, Event, EventPollCounters, Point, Rect,
    Theme, Window, WindowConfig, MAX_DESKTOP_OVERLAYS,
};
mod wallpaper_buffer;
mod wallpaper_worker;
use wallpaper_buffer::Wallpaper;

use sunlight_wallpaper::{is_supported_wallpaper, load_desktop_config, DesktopConfig};

// ---------------------------------------------------------------------------
// Wallpaper asset
// ---------------------------------------------------------------------------

const FALLBACK_BG: u32 = 0x00121214;
const DESKTOP_CONFIG_PATH: &[u8] = b"/root/.config/sunlight/desktop.toml";

// ---------------------------------------------------------------------------
// Icon theme — embedded SunlightOS SVG sources, rasterized and cached at draw size.
// ---------------------------------------------------------------------------

// Desktop icons
static ICON_COMPUTER_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/devices/64/computer.svg");
static ICON_HOME_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/places/16/user-home.svg");

#[derive(Clone, Copy)]
struct SessionBinding {
    session_id: u64,
    generation: u64,
    component_id: u64,
    process_generation: u64,
}

static mut SESSION_BINDING: Option<SessionBinding> = None;

fn session_binding() -> Option<SessionBinding> {
    unsafe { SESSION_BINDING }
}

fn set_session_binding(binding: SessionBinding) {
    unsafe {
        SESSION_BINDING = Some(binding);
    }
}

fn session_component_hello() -> Option<SessionBinding> {
    let sessiond = nameserver_lookup(SESSION_ENDPOINT)?;
    let process_generation = current_process_generation();
    let reply = ipc_call_timeout(
        sessiond,
        IpcMsg::with_label(SessionMsg::SESSION_COMPONENT_HELLO)
            .word(0, SESSION_PROTOCOL_VERSION as u64)
            .word(1, process_generation),
        1_000,
    )
    .ok()?;
    (reply.label == SessionMsg::REPLY).then_some(SessionBinding {
        session_id: reply.words[0],
        generation: reply.words[1],
        component_id: reply.words[2],
        process_generation,
    })
}

fn session_component_ready(binding: SessionBinding) -> bool {
    let Some(sessiond) = nameserver_lookup(SESSION_ENDPOINT) else {
        return false;
    };
    ipc_call_timeout(
        sessiond,
        IpcMsg::with_label(SessionMsg::SESSION_COMPONENT_READY)
            .word(0, binding.session_id)
            .word(1, binding.generation)
            .word(2, binding.component_id)
            .word(3, binding.process_generation),
        1_000,
    )
    .is_ok_and(|reply| reply.label == SessionMsg::REPLY)
}

fn request_session_action(action: SessionAction) -> bool {
    let Some(binding) = session_binding() else {
        return false;
    };
    let Some(sessiond) = nameserver_lookup(SESSION_ENDPOINT) else {
        return false;
    };
    ipc_call_timeout(
        sessiond,
        IpcMsg::with_label(SessionMsg::SESSION_ACTION)
            .word(0, binding.session_id)
            .word(1, binding.generation)
            .word(2, action as u64),
        2_000,
    )
    .is_ok_and(|reply| reply.label == SessionMsg::REPLY)
}
/// Monochrome dock trash (empty) — tinted at draw time.
static ICON_TRASH_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/actions/scalable/xsi-user-trash-symbolic.svg");
/// Monochrome dock trash (full) — tinted at draw time.
static ICON_TRASH_FULL_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/places/symbolic/user-trash-full-symbolic.svg");
static ICON_FOLDER_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/places/16/folder.svg");
static ICON_INODE_DIRECTORY_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/mimetypes/32/inode-directory.svg");
static ICON_DRIVE_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/devices/64/drive-harddisk.svg");
static ICON_NETWORK_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/places/symbolic/network-workgroup-symbolic.svg");
static ICON_FILE_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/mimetypes/32/text-x-generic.svg");
static ICON_IMAGE_FILE_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/mimetypes/32/image-x-generic.svg");
static ICON_TEXT_PLAIN_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/mimetypes/32/text-plain.svg");
static ICON_TEXT_MARKDOWN_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/mimetypes/32/text-markdown.svg");
static ICON_TEXT_RUST_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/mimetypes/32/text-rust.svg");
static ICON_APPLICATION_JSON_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/mimetypes/32/application-json.svg");
static ICON_APPLICATION_EXECUTABLE_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/mimetypes/32/application-x-executable.svg");
static ICON_APPLICATION_OCTET_STREAM_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/mimetypes/32/application-octet-stream.svg");
static ICON_AUDIO_GENERIC_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/mimetypes/32/audio-x-generic.svg");
static ICON_VIDEO_GENERIC_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/mimetypes/32/video-x-generic.svg");
static ICON_UNKNOWN_FILE_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/mimetypes/32/unknown.svg");

// Dock icons
static ICON_TERMINAL_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/48/utilities-terminal.svg");
static ICON_CALC_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/48/accessories-calculator.svg");
static ICON_FILES_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/places/16/system-file-manager.svg");
static ICON_SETTINGS_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/48/preferences-system.svg");
static ICON_CALENDAR_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/48/org.kde.merkuro.calendar.svg");
static ICON_CLOCK_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/48/preferences-system-time.svg");
static ICON_RUNNER_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/48/system-run.svg");
static ICON_GENERIC_APP_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/48/applications-system.svg");
static ICON_API_LAB_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/48/apifox.svg");
static ICON_TASKS_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/48/ksysguard.svg");
static ICON_DEVICES_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/48/hwinfo.svg");
static ICON_ABOUT_SVG: &[u8] = include_bytes!("../../../docs/icons/SunlightOS/apps/48/about.svg");
static ICON_BENCH_SVG: &[u8] = include_bytes!("../../../docs/icons/SunlightOS/apps/48/cpu-x.svg");
static ICON_TEXT_EDITOR_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/48/kate.svg");
static ICON_WRITER_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/48/libreoffice-writer.svg");
static ICON_RABBIT_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/48/internet-web-browser.svg");
static ICON_EMPIRES_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/symbolic/empires-symbolic.svg");
static ICON_SILICON_ECHOES_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/symbolic/clock-app-symbolic.svg");
static ICON_VOICE_RECORDER_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/devices/16/audio-input-microphone.svg");
static ICON_DOCUMENT_VIEWER_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/apps/48/mupdf.svg");
static ICON_MELODY_MINA_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/mimetypes/32/audio-x-generic.svg");
static MENU_NEW_FOLDER_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/actions/16/folder-new.svg");
static MENU_NEW_TEXT_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/actions/16/document-new.svg");
static MENU_REFRESH_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/actions/16/view-refresh.svg");
static MENU_SORT_SVG: &[u8] =
    include_bytes!("../../../docs/icons/SunlightOS/actions/16/sort-name.svg");
static MENU_TERMINAL_SVG: &[u8] = include_bytes!(
    "../../../docs/icons/SunlightOS/actions/scalable/xsi-utilities-terminal-symbolic.svg"
);

// Material Symbols glyphs (rasterized at build time from assets/fonts/material-symbols/
// using the local font. Provides clean vector icons for panel/dock/search at small sizes.
static ICON_SYM_HOME_TGA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_home.tga"));
static ICON_SYM_SEARCH_TGA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_search.tga"));
static ICON_SYM_TERMINAL_TGA: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/icon_terminal.tga"));
static ICON_SYM_FOLDER_TGA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_folder.tga"));
static ICON_SYM_CALENDAR_TGA: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/icon_calendar_month.tga"));
static ICON_SYM_NOTIF_TGA: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/icon_notifications.tga"));
static ICON_SYM_LOGOUT_TGA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_logout.tga"));
// Reuse the bundled globe: the former "lan" asset was a rack-like glyph.
static ICON_SYM_LAN_TGA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_public.tga"));
static ICON_SYM_MENU_TGA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_menu.tga"));
static ICON_SYM_SETTINGS_TGA: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/icon_settings.tga"));
static ICON_SYM_EDIT_TGA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_edit.tga"));
static ICON_SYM_CALC_TGA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_calculate.tga"));
static ICON_SYM_PUBLIC_TGA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_public.tga"));
static ICON_SYM_CODE_TGA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_code.tga"));
static ICON_SYM_ARTICLE_TGA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_article.tga"));
static ICON_SYM_SUNNY_TGA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_sunny.tga"));
static ICON_SYM_START_TGA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_start_menu.tga"));
static ICON_SYM_CLOSE_TGA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon_close.tga"));
static ICON_SYM_DND_ON_TGA: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/icon_do_not_disturb_on.tga"));
static ICON_SYM_DND_OFF_TGA: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/icon_do_not_disturb_off.tga"));
static ICON_SYM_VOLUME_UP_TGA: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/icon_volume_up.tga"));
static ICON_SYM_VOLUME_DOWN_TGA: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/icon_volume_down.tga"));
static ICON_SYM_VOLUME_MUTE_TGA: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/icon_volume_mute.tga"));
static ICON_SYM_VOLUME_OFF_TGA: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/icon_volume_off.tga"));

/// Theme icons for desktop shortcuts. All fields are `Copy` (IconImage borrows `&'static [u8]`).
#[derive(Clone, Copy)]
struct DesktopTheme {
    computer: Option<IconImage>,
    home: Option<IconImage>,
    folder: Option<IconImage>,
    inode_directory: Option<IconImage>,
    drive: Option<IconImage>,
    network: Option<IconImage>,
    file: Option<IconImage>,
    image: Option<IconImage>,
    text_plain: Option<IconImage>,
    text_markdown: Option<IconImage>,
    text_rust: Option<IconImage>,
    application_json: Option<IconImage>,
    application_executable: Option<IconImage>,
    application_octet_stream: Option<IconImage>,
    audio_generic: Option<IconImage>,
    video_generic: Option<IconImage>,
    unknown: Option<IconImage>,
}

impl DesktopTheme {
    fn load() -> Self {
        Self {
            computer: IconImage::parse(ICON_COMPUTER_SVG).ok(),
            home: IconImage::parse(ICON_HOME_SVG).ok(),
            folder: IconImage::parse(ICON_FOLDER_SVG).ok(),
            inode_directory: IconImage::parse(ICON_INODE_DIRECTORY_SVG).ok(),
            drive: IconImage::parse(ICON_DRIVE_SVG).ok(),
            network: IconImage::parse(ICON_NETWORK_SVG).ok(),
            file: IconImage::parse(ICON_FILE_SVG).ok(),
            image: IconImage::parse(ICON_IMAGE_FILE_SVG).ok(),
            text_plain: IconImage::parse(ICON_TEXT_PLAIN_SVG).ok(),
            text_markdown: IconImage::parse(ICON_TEXT_MARKDOWN_SVG).ok(),
            text_rust: IconImage::parse(ICON_TEXT_RUST_SVG).ok(),
            application_json: IconImage::parse(ICON_APPLICATION_JSON_SVG).ok(),
            application_executable: IconImage::parse(ICON_APPLICATION_EXECUTABLE_SVG).ok(),
            application_octet_stream: IconImage::parse(ICON_APPLICATION_OCTET_STREAM_SVG).ok(),
            audio_generic: IconImage::parse(ICON_AUDIO_GENERIC_SVG).ok(),
            video_generic: IconImage::parse(ICON_VIDEO_GENERIC_SVG).ok(),
            unknown: IconImage::parse(ICON_UNKNOWN_FILE_SVG).ok(),
        }
    }

    fn icon_for(&self, kind: DesktopIconKind) -> Option<IconImage> {
        match kind {
            DesktopIconKind::Computer => self.computer,
            DesktopIconKind::Home => self.home,
            DesktopIconKind::Folder => self.folder,
            DesktopIconKind::Image => self.image,
            DesktopIconKind::File | DesktopIconKind::DesktopEntry => self.file,
            DesktopIconKind::Drive => self.drive,
            DesktopIconKind::Network => self.network,
        }
    }

    fn icon_for_entry(&self, kind: DesktopIconKind, name: &str) -> Option<IconImage> {
        if matches!(
            kind,
            DesktopIconKind::Computer
                | DesktopIconKind::Home
                | DesktopIconKind::Drive
                | DesktopIconKind::Network
        ) {
            return self.icon_for(kind);
        }
        if kind == DesktopIconKind::Folder {
            return self
                .folder
                .or(self.inode_directory)
                .or(self.application_octet_stream);
        }

        let mime = sunlight_libc::sun_open::mime_from_path(name.as_bytes());
        let mut exact_name = [0u8; mime_icon::MAX_MIME_ICON_NAME];
        let lookup = mime_icon::resolve_file_icon(mime, &mut exact_name);
        if let Some(icon_name) = lookup.exact {
            if let Some(icon) = self.icon_by_name(icon_name) {
                return Some(icon);
            }
        }
        if let Some(icon_name) = lookup.family {
            if let Some(icon) = self.icon_by_name(icon_name) {
                return Some(icon);
            }
        }
        self.icon_by_name(lookup.generic)
            .or(self.icon_by_name(mime_icon::UNKNOWN_ICON))
    }

    fn icon_by_name(&self, name: &str) -> Option<IconImage> {
        match name {
            "folder" => self.folder,
            "inode-directory" => self.inode_directory,
            "text-plain" => self.text_plain,
            "text-markdown" => self.text_markdown,
            "text-rust" => self.text_rust,
            "text-x-generic" => self.file,
            "image-x-generic" => self.image,
            "application-json" => self.application_json,
            "application-x-executable" => self.application_executable,
            "application-octet-stream" => self.application_octet_stream,
            "audio-x-generic" => self.audio_generic,
            "video-x-generic" => self.video_generic,
            "unknown" => self.unknown,
            _ => None,
        }
    }
}

/// Theme icons for the bottom dock (and settings pill).
#[derive(Clone, Copy)]
struct DockTheme {
    terminal: Option<IconImage>,
    calendar: Option<IconImage>,
    calc: Option<IconImage>,
    files: Option<IconImage>,
    settings: Option<IconImage>,
    editor: Option<IconImage>,
    writer: Option<IconImage>,
    rabbit: Option<IconImage>,
    /// Monochrome shelf trash (empty).
    trash: Option<IconImage>,
    /// Monochrome shelf trash (has items).
    trash_full: Option<IconImage>,
}

impl DockTheme {
    fn load() -> Self {
        Self {
            terminal: IconImage::parse(ICON_TERMINAL_SVG).ok(),
            calendar: IconImage::parse(ICON_CALENDAR_SVG).ok(),
            calc: IconImage::parse(ICON_CALC_SVG).ok(),
            files: IconImage::parse(ICON_FILES_SVG).ok(),
            settings: IconImage::parse(ICON_SETTINGS_SVG).ok(),
            editor: IconImage::parse(ICON_TEXT_EDITOR_SVG).ok(),
            writer: IconImage::parse(ICON_WRITER_SVG).ok(),
            rabbit: IconImage::parse(ICON_RABBIT_SVG).ok(),
            trash: IconImage::parse(ICON_TRASH_SVG).ok(),
            trash_full: IconImage::parse(ICON_TRASH_FULL_SVG).ok(),
        }
    }

    fn trash_icon(&self, full: bool) -> Option<IconImage> {
        if full {
            self.trash_full.or(self.trash)
        } else {
            self.trash.or(self.trash_full)
        }
    }

    fn icon_for_app(&self, app_id: AppId) -> Option<IconImage> {
        match app_id {
            AppId::Terminal | AppId::Chronos => self.terminal,
            AppId::Calculator => self.calc,
            AppId::Files => self.files,
            AppId::Settings => self.settings,
            AppId::Calendar => self.calendar,
            AppId::TextEditor => self.editor,
            AppId::Writer => self.writer,
            AppId::RappidRabbit => self.rabbit,
            // Start-Menu / running-strip only — no dedicated dock pin.
            AppId::Tasks
            | AppId::Bench
            | AppId::Devices
            | AppId::ApiLab
            | AppId::Mines
            | AppId::DosNavigator
            | AppId::Btop
            | AppId::Git
            | AppId::SiliconEchoes
            | AppId::Welcome
            | AppId::WiseOwl
            | AppId::MelodyMina
            | AppId::VoiceRecorder
            | AppId::Empires
            | AppId::Clock
            | AppId::DocumentViewer => None,
        }
    }
}

/// Small Material Symbols glyph set loaded from build-time rasters.
/// Orange accent applied at draw time for active/system items.
/// Centralized to avoid scattering raw glyph strings or per-site loads.
#[derive(Clone, Copy)]
struct SymbolTheme {
    home: Option<IconImage>,
    search: Option<IconImage>,
    terminal: Option<IconImage>,
    folder: Option<IconImage>,
    calendar: Option<IconImage>,
    notifications: Option<IconImage>,
    logout: Option<IconImage>,
    lan: Option<IconImage>,
    menu: Option<IconImage>,
    settings: Option<IconImage>,
    edit: Option<IconImage>,
    calc: Option<IconImage>,
    public: Option<IconImage>,
    code: Option<IconImage>,
    article: Option<IconImage>,
    sunny: Option<IconImage>,
    start: Option<IconImage>,
    close: Option<IconImage>,
    dnd_on: Option<IconImage>,
    dnd_off: Option<IconImage>,
    volume_up: Option<IconImage>,
    volume_down: Option<IconImage>,
    volume_mute: Option<IconImage>,
    volume_off: Option<IconImage>,
}

impl SymbolTheme {
    fn load() -> Self {
        Self {
            home: IconImage::parse(ICON_SYM_HOME_TGA).ok(),
            search: IconImage::parse(ICON_SYM_SEARCH_TGA).ok(),
            terminal: IconImage::parse(ICON_SYM_TERMINAL_TGA).ok(),
            folder: IconImage::parse(ICON_SYM_FOLDER_TGA).ok(),
            calendar: IconImage::parse(ICON_SYM_CALENDAR_TGA).ok(),
            notifications: IconImage::parse(ICON_SYM_NOTIF_TGA).ok(),
            logout: IconImage::parse(ICON_SYM_LOGOUT_TGA).ok(),
            lan: IconImage::parse(ICON_SYM_LAN_TGA).ok(),
            menu: IconImage::parse(ICON_SYM_MENU_TGA).ok(),
            settings: IconImage::parse(ICON_SYM_SETTINGS_TGA).ok(),
            edit: IconImage::parse(ICON_SYM_EDIT_TGA).ok(),
            calc: IconImage::parse(ICON_SYM_CALC_TGA).ok(),
            public: IconImage::parse(ICON_SYM_PUBLIC_TGA).ok(),
            code: IconImage::parse(ICON_SYM_CODE_TGA).ok(),
            article: IconImage::parse(ICON_SYM_ARTICLE_TGA).ok(),
            sunny: IconImage::parse(ICON_SYM_SUNNY_TGA).ok(),
            start: IconImage::parse(ICON_SYM_START_TGA).ok(),
            close: IconImage::parse(ICON_SYM_CLOSE_TGA).ok(),
            dnd_on: IconImage::parse(ICON_SYM_DND_ON_TGA).ok(),
            dnd_off: IconImage::parse(ICON_SYM_DND_OFF_TGA).ok(),
            volume_up: IconImage::parse(ICON_SYM_VOLUME_UP_TGA).ok(),
            volume_down: IconImage::parse(ICON_SYM_VOLUME_DOWN_TGA).ok(),
            volume_mute: IconImage::parse(ICON_SYM_VOLUME_MUTE_TGA).ok(),
            volume_off: IconImage::parse(ICON_SYM_VOLUME_OFF_TGA).ok(),
        }
    }

    fn get(&self, name: &str) -> Option<IconImage> {
        match name {
            "home" => self.home,
            "search" => self.search,
            "terminal" => self.terminal,
            "folder" => self.folder,
            "calendar_month" => self.calendar,
            "notifications" => self.notifications,
            "logout" => self.logout,
            "lan" => self.lan,
            "menu" => self.menu,
            "settings" => self.settings,
            "edit" => self.edit,
            "calculate" => self.calc,
            "public" => self.public,
            "code" => self.code,
            "article" => self.article,
            "sunny" => self.sunny,
            "start" => self.start.or(self.menu),
            "close" => self.close,
            "do_not_disturb_on" => self.dnd_on,
            "do_not_disturb_off" => self.dnd_off,
            "volume_up" => self.volume_up,
            "volume_down" => self.volume_down,
            "volume_mute" => self.volume_mute,
            "volume_off" => self.volume_off,
            _ => None,
        }
    }
}

/// Identifies a launchable SunlightOS app.
///
/// Pinned dock apps are listed in [`DOCK_PINNED`] (Files first, then Terminal,
/// Calendar, Calculator, Edit, Writer, Rappid Rabbit). Everything else is
/// Start-Menu / running-strip only but shares the same launch registry.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum AppId {
    Terminal,
    Chronos,
    Calculator,
    Files,
    Settings,
    Tasks,
    Bench,
    TextEditor,
    Writer,
    Calendar,
    Devices,
    RappidRabbit,
    ApiLab,
    Mines,
    SiliconEchoes,
    Welcome,
    WiseOwl,
    MelodyMina,
    VoiceRecorder,
    DocumentViewer,
    Empires,
    DosNavigator,
    Btop,
    Git,
    Clock,
}

/// Pinned bottom-dock apps, left → right after the Start Menu grid button.
const DOCK_PINNED: [AppId; 7] = [
    AppId::Files,
    AppId::Terminal,
    AppId::Calendar,
    AppId::Calculator,
    AppId::TextEditor,
    AppId::Writer,
    AppId::RappidRabbit,
];
const DOCK_PINNED_COUNT: usize = DOCK_PINNED.len();

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AppLaunchState {
    NotRunning,
    Launching,
    Running,
    Minimized,
    Closing,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DockZone {
    Placeholder,
    App(AppId),
}

#[derive(Clone, Copy)]
pub(crate) struct DockAppState {
    pub(crate) app_id: AppId,
    pub(crate) display_name: &'static str,
    icon: AppId,
    pub(crate) pid: Option<u64>,
    pub(crate) main_window_id: Option<u64>,
    pub(crate) state: AppLaunchState,
    last_launch_id: u64,
    last_launch_source: LaunchSource,
    last_launch_started_at: u64,
    last_click_at: u64,
    launch_error: [u8; 64],
    launch_error_len: usize,
    pub(crate) launch_attempts: u32,
    duplicate_blocks: u32,
}

impl DockAppState {
    const fn new(app_id: AppId, display_name: &'static str, icon: AppId) -> Self {
        Self {
            app_id,
            display_name,
            icon,
            pid: None,
            main_window_id: None,
            state: AppLaunchState::NotRunning,
            last_launch_id: 0,
            last_launch_source: LaunchSource::Unknown,
            last_launch_started_at: 0,
            last_click_at: 0,
            launch_error: [0; 64],
            launch_error_len: 0,
            launch_attempts: 0,
            duplicate_blocks: 0,
        }
    }

    fn clear_error(&mut self) {
        self.launch_error_len = 0;
    }

    fn set_error(&mut self, text: &str) {
        let bytes = text.as_bytes();
        let n = bytes.len().min(self.launch_error.len());
        self.launch_error[..n].copy_from_slice(&bytes[..n]);
        self.launch_error_len = n;
    }

    fn error_str(&self) -> &str {
        core::str::from_utf8(&self.launch_error[..self.launch_error_len]).unwrap_or("")
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum ShellWindowState {
    Normal = 0,
    Minimized = 1,
    Maximized = 2,
    Fullscreen = 3,
}

impl ShellWindowState {
    fn from_raw(raw: u64) -> Self {
        match raw as u8 {
            1 => Self::Minimized,
            2 => Self::Maximized,
            3 => Self::Fullscreen,
            _ => Self::Normal,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum ShellWindowType {
    Normal = 0,
    Dialog = 1,
    Desktop = 2,
    Widget = 3,
}

impl ShellWindowType {
    fn from_raw(raw: u64) -> Self {
        match raw as u8 {
            1 => Self::Dialog,
            2 => Self::Desktop,
            3 => Self::Widget,
            _ => Self::Normal,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PanelPresentation {
    Floating,
    MaximizedIntegrated,
}

impl PanelPresentation {
    fn integrated(self) -> bool {
        matches!(self, Self::MaximizedIntegrated)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NetworkIndicatorState {
    Connected,
    Configuring,
    Disconnected,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NetworkPopoverState {
    Connected,
    Configuring,
    CableDisconnected,
    Unavailable,
    ServiceUnavailable,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct NetworkShellState {
    summary: Option<NetworkPanelSummary>,
    last_error: Option<SnapshotError>,
    stale: bool,
    indicator: NetworkIndicatorState,
    popover_state: NetworkPopoverState,
}

impl NetworkShellState {
    const fn new() -> Self {
        Self {
            summary: None,
            last_error: None,
            stale: false,
            indicator: NetworkIndicatorState::Error,
            popover_state: NetworkPopoverState::ServiceUnavailable,
        }
    }

    fn update_from_summary(&mut self, summary: NetworkPanelSummary) {
        self.summary = Some(summary);
        self.last_error = None;
        self.stale = false;
        self.popover_state = match summary.state {
            DerivedConnectionState::Connected => NetworkPopoverState::Connected,
            DerivedConnectionState::Configuring => NetworkPopoverState::Configuring,
            DerivedConnectionState::CableDisconnected => NetworkPopoverState::CableDisconnected,
            DerivedConnectionState::Unavailable => NetworkPopoverState::Unavailable,
            DerivedConnectionState::Error => NetworkPopoverState::Error,
        };
        self.indicator = match self.popover_state {
            NetworkPopoverState::Connected => NetworkIndicatorState::Connected,
            NetworkPopoverState::Configuring => NetworkIndicatorState::Configuring,
            NetworkPopoverState::CableDisconnected | NetworkPopoverState::Unavailable => {
                NetworkIndicatorState::Disconnected
            }
            NetworkPopoverState::ServiceUnavailable | NetworkPopoverState::Error => {
                NetworkIndicatorState::Error
            }
        };
    }

    fn update_from_error(&mut self, error: SnapshotError) {
        self.last_error = Some(error);
        self.stale = self.summary.is_some();
        if self.summary.is_none() {
            self.popover_state = match error {
                SnapshotError::Malformed => NetworkPopoverState::Error,
                SnapshotError::ServiceUnavailable
                | SnapshotError::Timeout
                | SnapshotError::Transport
                | SnapshotError::Allocation => NetworkPopoverState::ServiceUnavailable,
            };
        }
        self.indicator = NetworkIndicatorState::Error;
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct AudioShellState {
    snapshot: Option<AudioSnapshot>,
    icon: VolumeIconKind,
    service_missing: bool,
}

impl AudioShellState {
    const fn new() -> Self {
        Self {
            snapshot: None,
            icon: VolumeIconKind::Unavailable,
            service_missing: true,
        }
    }

    fn update(&mut self, result: Result<AudioSnapshot, AudioClientError>) {
        match result {
            Ok(snap) => {
                self.icon = snap.icon();
                self.service_missing = false;
                self.snapshot = Some(snap);
            }
            Err(_) => {
                self.snapshot = None;
                self.icon = VolumeIconKind::Unavailable;
                self.service_missing = true;
            }
        }
    }

    fn volume(self) -> u8 {
        self.snapshot.map(|s| s.volume).unwrap_or(0)
    }

    fn muted(self) -> bool {
        self.snapshot.map(|s| s.muted).unwrap_or(false)
    }

    fn available(self) -> bool {
        self.snapshot.map(|s| s.available()).unwrap_or(false)
    }

    fn device_name(self) -> &'static str {
        self.snapshot
            .map(|s| s.device_name())
            .unwrap_or("Audio service unavailable")
    }
}

#[cfg(test)]
mod audio_widget_tests {
    use super::*;
    use sunlight_audio::{AudioDeviceState, OutputDeviceKind};

    #[test]
    fn icon_selection_matches_volume_contract() {
        let mut state = AudioShellState::new();
        let mut snap = AudioSnapshot {
            service_generation: 1,
            state: AudioDeviceState::Ready,
            volume: 80,
            muted: false,
            last_nonzero: 80,
            kind: OutputDeviceKind::QemuHdAudio,
            sample_rate_hz: 48_000,
            channels: 2,
            bits: 16,
            underruns: 0,
            frames_played: 0,
            vendor_id: 0x8086,
            device_id: 0x2668,
            system_sounds_enabled: true,
            system_sounds_volume: 60,
            system_sound_queue_len: 0,
        };
        state.update(Ok(snap));
        assert_eq!(state.icon, VolumeIconKind::High);
        snap.volume = 50;
        state.update(Ok(snap));
        assert_eq!(state.icon, VolumeIconKind::Medium);
        snap.volume = 10;
        state.update(Ok(snap));
        assert_eq!(state.icon, VolumeIconKind::Low);
        snap.muted = true;
        state.update(Ok(snap));
        assert_eq!(state.icon, VolumeIconKind::Off);
        state.update(Err(AudioClientError::ServiceUnavailable));
        assert_eq!(state.icon, VolumeIconKind::Unavailable);
    }

    #[test]
    fn sound_settings_deep_link_is_sound() {
        assert_eq!(sunlight_audiod::sound_settings_page_id(), b"sound");
    }
}

#[derive(Clone, Copy)]
pub(crate) struct WindowSnapshot {
    pub(crate) id: u64,
    pub(crate) owner_pid: u64,
    pub(crate) state: ShellWindowState,
    pub(crate) window_type: ShellWindowType,
    pub(crate) workspace_id: u64,
    pub(crate) hidden: bool,
    pub(crate) rolled_up: bool,
    pub(crate) title: [u8; 16],
}

impl WindowSnapshot {
    fn is_visible_on_workspace(&self, workspace_id: u8) -> bool {
        !self.hidden && self.workspace_id == workspace_id as u64
    }

    fn is_minimized(&self) -> bool {
        self.state == ShellWindowState::Minimized
    }

    fn drives_integrated_panel(&self, workspace_id: u8) -> bool {
        self.is_visible_on_workspace(workspace_id)
            && !self.rolled_up
            && self.window_type == ShellWindowType::Normal
            && self.state == ShellWindowState::Maximized
    }
}

#[derive(Clone)]
enum RunningIcon {
    Static(IconImage),
    Runtime(alloc::sync::Arc<RgbaImage>),
    Missing,
}

#[derive(Clone, PartialEq, Eq)]
struct IconOverride {
    app_key: String,
    icon_ref: String,
}

struct RunningAppEntry {
    win_id: u64,
    pid: u64,
    display_name: String,
    cell_w: u32,
    minimized: bool,
    icon_hint: String,
    icon: Option<RunningIcon>,
    last_click_at: u64,
}

#[derive(Clone)]
struct CalendarMiniEvent {
    title: String,
    time: String,
}

impl RunningAppEntry {
    /// Recompute the cell width. Running-app cells are icon-only (the full
    /// title is shown via the hover tooltip), so every cell is the same
    /// icon-only width regardless of minimized state.
    fn refresh_cell_width(&mut self) {
        self.cell_w = RUNNING_CELL_PAD as u32 * 2 + RUNNING_ICON;
    }
}

// ---------------------------------------------------------------------------
// Window geometry
// ---------------------------------------------------------------------------

// Desktop-layer config flags (see app.rs WindowConfig docs).
// bits[1:0]=2 Desktop, bits[3:2]=3 Fullscreen, bit[4]=1 NoChrome → 0x1E
const DESKTOP_LAYER_FLAGS: u64 = 0x1E;

// ---------------------------------------------------------------------------
// Panel geometry constants
// ---------------------------------------------------------------------------

const RADIUS: u32 = 7;
pub(crate) const TOP_H: u32 = 36; // top bar height
pub(crate) const TOP_Y: i32 = 6; // top bar Y offset from screen top
pub(crate) const TOP_PAD: i32 = 8; // horizontal margin from screen edge

pub(crate) const BOT_H: u32 = 44; // bottom cluster height
pub(crate) const BOT_Y_OFF: i32 = 8; // distance from screen bottom to bottom of cluster
const ICON_BTN: u32 = 36; // square size for icon buttons in clusters
/// Pixel-art shell glyphs are authored on a 16×16 grid. Render them at 2× in
/// the dock so their visual weight matches the TGA application icons.
const DOCK_ICON_SCALE: u32 = 2;
/// The workspace overview is the shell's main workspace discovery affordance.
/// Give it a slightly roomier target than neighboring utility controls.
const OVERVIEW_BTN: u32 = 40;
const CLUSTER_PAD: i32 = 6; // inner horizontal padding inside clusters
const ICON_GAP: i32 = 4; // gap between icon buttons
                         // Top-right status cluster spacing. Kept as constants so the balance of the
                         // [lan][notif][logout] on the right; workspace indicator (semantic icons) on the
                         // left after the SunlightOS brand. All tunable in one place.
const TOP_ICON_BTN: u32 = 24; // compact shell hit target for top-panel icon items
const TOP_ICON_SIZE: u32 = 16; // icon size inside a top-panel button
const TOP_ICON_GAP: i32 = 6; // gap between top-bar status icons
const TOP_RIGHT_PAD: i32 = 6; // right margin of the top-right cluster
const TOP_WS_LEFT_GAP: i32 = 14; // gap between brand and workspace indicator
const WS_INDICATOR_COUNT: usize = 4; // workspaces 1..=4
const WS_BTN_W: u32 = 22; // workspace indicator button width
const WS_BTN_H: u32 = 22; // workspace indicator button height
const WS_ICON_SIZE: u32 = 14; // glyph drawn inside a workspace button
const WS_BTN_GAP: i32 = 6; // gap between workspace indicator buttons
const TOP_BRAND_ICON_SIZE: u32 = 18;
const TOP_BRAND_PAD_X: i32 = 8;
const TOP_BRAND_GAP: i32 = 6;
const TOP_ITEM_RADIUS: u32 = 6;
const TOP_PANEL_ITEM_COUNT: usize = 1 + WS_INDICATOR_COUNT + 5;
const TOP_ITEM_BRAND: usize = 0;
const TOP_ITEM_WS_FIRST: usize = 1;
const TOP_ITEM_DATETIME: usize = TOP_ITEM_WS_FIRST + WS_INDICATOR_COUNT;
const TOP_ITEM_NETWORK: usize = TOP_ITEM_DATETIME + 1;
const TOP_ITEM_SOUND: usize = TOP_ITEM_NETWORK + 1;
const TOP_ITEM_NOTIFICATIONS: usize = TOP_ITEM_SOUND + 1;
const TOP_ITEM_LOGOUT: usize = TOP_ITEM_NOTIFICATIONS + 1;
const AUDIO_STATUS_POLL_MS: u64 = 2_000;
const AUDIO_POPOVER_POLL_MS: u64 = 250;
const SYSTEM_MENU_W: u32 = 268;
const SYSTEM_MENU_HEADER_H: u32 = 34;
const SYSTEM_MENU_ROW_H: u32 = 40;
const SYSTEM_MENU_PAD: i32 = 6;
const SYSTEM_MENU_GAP_Y: i32 = 6;
const KEY_TAB: u8 = 0x0F;
const KEY_ENTER: u8 = 0x1C;
const KEY_SPACE: u8 = 0x39;
const RUNNING_ICON: u32 = 24; // icon size inside running-app cells
const RUNNING_CELL_PAD: i32 = 6; // inner padding inside running-app cells
const RUNNING_NAME_BUF: usize = 64;
const RUNNING_MINIMIZED_DOT: u32 = 6;
/// How long the pointer must rest on a running-app cell before its title
/// tooltip appears (ms). Keeps the bar calm while sweeping across items.
const RUNNING_TOOLTIP_DELAY_MS: u64 = 300;
const MAX_RUNNING_TRACKED: usize = 32;
const MAX_WINDOW_SNAPSHOTS: usize = 256;
/// Number of apps tracked in `apps[]` / `RunningAppRegistry::apps[]`. Mirrors
/// `sunlight_shell_appstate::APP_COUNT`. Kept here as a tuple-array width.
/// Must stay equal to `apps: [DockAppState; N]` and `AppId` variant count.
const APP_REGISTRY_LEN: usize = APP_COUNT;
const ENABLE_RUNNING_TASKBAR: bool = true;

/// Search is an icon button that opens the centered palette; typing belongs
/// exclusively to the palette's real input control.
const SEARCH_BTN: u32 = 36;
const MAX_RECENT_APPS: usize = 12; // Start Menu "Recent" section cap
const STATUS_POLL_MS: u64 = 1000;
const NETWORK_STATUS_POLL_MS: u64 = 5_000;
const NETWORK_POPOVER_POLL_MS: u64 = 2_000;
const TIME_IPC_TIMEOUT_MS: u64 = 250;
const DISPLAY_IPC_TIMEOUT_MS: u64 = 50;
// LIST_WINDOWS can take longer right after SESSION_ACTIVATE while the
// compositor is doing a full-desktop present (1856×1065 ≈ 7.9 MiB).
const WINDOW_SNAPSHOT_IPC_TIMEOUT_MS: u64 = 1_000;
const KV_LOOKUP_TIMEOUT_MS: u64 = 250;
const KV_IPC_TIMEOUT_MS: u64 = 250;
const KV_VALUE: u64 = 0x4B05;
const KV_ERROR: u64 = 0x4BEE;
const KV_GET_SHM2: u64 = 0x4B09;
const CAL_EVENT_PREFIX: &str = "app.calendar.events/";
const CAL_INDEX_BY_DATE_PREFIX: &str = "app.calendar.index/by-date/";
const CAL_EVENT_TITLE_MAX: usize = 48;
const CAL_POPUP_DAYS: usize = 42;
const CAL_POPUP_EVENTS: usize = 8;
const CAL_POPUP_TASKS: usize = 4;
const CAL_POPUP_REMINDERS: usize = 4;
const APP_STATE_POLL_MS: u64 = 250;
const APP_LAUNCH_TIMEOUT_MS: u64 = 30_000;
const APP_PRESS_MS: u64 = 140;
const DESKTOP_CELL_W: u32 = 92;
const DESKTOP_CELL_H: u32 = 88;
const DESKTOP_ICON_SCALE: u32 = 2;
const DESKTOP_LABEL_CHARS: usize = 12;
const MAX_DIR_ENTRIES: usize = 48;
const MENU_W: u32 = 156;
const MENU_ITEM_H: u32 = 22;
const NOTIF_CENTER_W: u32 = 320;
const NOTIF_CENTER_RECENT_LIMIT: usize = 32;
const NOTIF_DISMISS_ZONES_MAX: usize = 32;

static mut KV_CAP_CACHE: CapabilityToken = CapabilityToken::INVALID;

// ---------------------------------------------------------------------------
// Native reclaiming heap telemetry
// ---------------------------------------------------------------------------

/// Cap for desktop wallpaper file reads (SIMG v2 compressed). Peak decode RAM
/// is separate (~decoded ARGB); shell heap is 16 MiB for that path.
const WALLPAPER_MAX_BYTES: usize = 8 * 1024 * 1024;

const SHELL_DIAGNOSTIC_INTERVAL_MS: u64 = 30_000;

// ---------------------------------------------------------------------------
// Pixel-art icon bitmaps (1 bit per pixel, u16 rows, MSB = leftmost pixel)
// Width is the number of significant bits; stored in the MSBs of each u16.
// All icons are 16×16 pixel fields scaled to fit an ICON_BTN×ICON_BTN cell.
// ---------------------------------------------------------------------------

/// Sun icon — filled circle + 4 cardinal rays (N/S/E/W).
const SUN_ROWS: [u16; 16] = [
    0b0000000000000000,
    0b0000000000000000,
    0b0000000100000000, // N ray
    0b0000000000000000,
    0b0000011111000000, // circle top (cols 5-9)
    0b0000111111100000, // circle (cols 4-10)
    0b0000111111100000,
    0b0100111111100100, // W ray + circle + E ray
    0b0000111111100000,
    0b0000111111100000,
    0b0000011111000000, // circle bottom (cols 5-9)
    0b0000000000000000,
    0b0000000100000000, // S ray
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
];

/// Overview: overlapping window frames and title bars, distinct from Apps.
const OVERVIEW_ROWS: [u16; 16] = [
    0x0000, 0x3ff0, 0x2010, 0x3ff0, 0x2010, 0x27fc, 0x2404, 0x27fc, 0x2404, 0x2404, 0x3c04, 0x0404,
    0x0404, 0x07fc, 0x0000, 0x0000,
];

/// Network settings fallback: connected nodes, never a storage enclosure.
const NETWORK_SETTINGS_ROWS: [u16; 16] = [
    0x0000, 0x03c0, 0x0240, 0x0240, 0x03c0, 0x0080, 0x0080, 0x1ff8, 0x1008, 0x1008, 0x3c3c, 0x2424,
    0x2424, 0x3c3c, 0x0000, 0x0000,
];

/// Sidebar icon — vertical bar on left + content area.
const SIDEBAR_ROWS: [u16; 16] = [
    0b1111111111111100,
    0b1001000000000100,
    0b1001000000000100,
    0b1001000000000100,
    0b1001000000000100,
    0b1001000000000100,
    0b1001000000000100,
    0b1001000000000100,
    0b1001000000000100,
    0b1001000000000100,
    0b1001000000000100,
    0b1001000000000100,
    0b1001000000000100,
    0b1001000000000100,
    0b1001000000000100,
    0b1111111111111100,
];

/// Settings icon — gear / cogwheel approximation.
const SETTINGS_ROWS: [u16; 16] = [
    0b0000011000000000,
    0b0001011010000000,
    0b0001111110000000,
    0b0011100011100000,
    0b0110100010110000,
    0b1101111111011000,
    0b1100111110011000,
    0b1100111110011000,
    0b1101111111011000,
    0b0110100010110000,
    0b0011100011100000,
    0b0001111110000000,
    0b0001011010000000,
    0b0000011000000000,
    0b0000000000000000,
    0b0000000000000000,
];

/// Launcher grid icon — 3×3 dots.
const GRID_ROWS: [u16; 16] = [
    0b0000000000000000,
    0b0110001100011000,
    0b0110001100011000,
    0b0000000000000000,
    0b0000000000000000,
    0b0110001100011000,
    0b0110001100011000,
    0b0000000000000000,
    0b0000000000000000,
    0b0110001100011000,
    0b0110001100011000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
];

/// Terminal icon — ">_" prompt shape.
const TERMINAL_ROWS: [u16; 16] = [
    0b0000000000000000,
    0b0000000000000000,
    0b1100000000000000,
    0b0110000000000000,
    0b0011000000000000,
    0b0110000000000000,
    0b1100000000000000,
    0b0000000000000000,
    0b0000111111100000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
];

/// Calendar icon — simple page with date squares.
const CALENDAR_ROWS: [u16; 16] = [
    0b0011111111110000,
    0b0010101010100000,
    0b0011111111110000,
    0b0011000000110000,
    0b0011011000110000,
    0b0011000000110000,
    0b0011000000110000,
    0b0011011000110000,
    0b0011000000110000,
    0b0011000000110000,
    0b0011011000110000,
    0b0011000000110000,
    0b0011111111110000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
];

/// Calculator icon — display + keypad grid.
const CALC_ROWS: [u16; 16] = [
    0b0111111111100000,
    0b0100000000100000,
    0b0100000000100000,
    0b0111111111100000,
    0b0000000000000000,
    0b0110011001100000,
    0b0110011001100000,
    0b0000000000000000,
    0b0110011001100000,
    0b0110011001100000,
    0b0000000000000000,
    0b0110011001100000,
    0b0110011001100000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
];

/// Power icon — circle with vertical bar (⏻ style).
const POWER_ROWS: [u16; 16] = [
    0b0000011000000000,
    0b0001100110000000,
    0b0011000011000000,
    0b0010000001000000,
    0b0110000001100000,
    0b0100000000100000,
    0b0100011000100000,
    0b0100011000100000,
    0b0100000000100000,
    0b0100000000100000,
    0b0100000000100000,
    0b0010000001000000,
    0b0011000011000000,
    0b0001100110000000,
    0b0000011000000000,
    0b0000000000000000,
];

/// Network connected — simplified jack/plug with signal.
const NET_ON_ROWS: [u16; 16] = [
    0b0000000000000000,
    0b0000001111000000,
    0b0000011111100000,
    0b0000110000110000,
    0b0001100000011000,
    0b0001000000001000,
    0b0011000000001100,
    0b0010011111100100,
    0b0010011111100100,
    0b0011000000001100,
    0b0001000000001000,
    0b0001100000011000,
    0b0000110000110000,
    0b0000011111100000,
    0b0000001111000000,
    0b0000000000000000,
];

/// Network disconnected — same shape with X overlay.
const NET_OFF_ROWS: [u16; 16] = [
    0b0000000000000000,
    0b1000001111000001,
    0b0100011111100010,
    0b0010110000110100,
    0b0001100000011000,
    0b1001000000001001,
    0b0111000000001100,
    0b0010011111100100,
    0b0010011111100100,
    0b0111000000001100,
    0b1001000000001001,
    0b0001100000011000,
    0b0010110000110100,
    0b0100011111100010,
    0b1000001111000001,
    0b0000000000000000,
];

/// Battery placeholder — body + terminal nub (static, not live).
const BAT_ROWS: [u16; 16] = [
    0b0000000000000000,
    0b0000000000000000,
    0b0011111111110000,
    0b0010000000010000,
    0b0010111011010000,
    0b0010111011010000,
    0b0010111011010000,
    0b0010000000010000,
    0b0011111111110000,
    0b0000011000000000,
    0b0000011000000000,
    0b0000011000000000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
];

/// Folder icon.
const FOLDER_ROWS: [u16; 16] = [
    0b0000000000000000,
    0b0001111000000000,
    0b0011000111110000,
    0b0110000000011000,
    0b0111111111111000,
    0b0111111111111000,
    0b0111111111111000,
    0b0111111111111000,
    0b0111111111111000,
    0b0111111111111000,
    0b0111111111111000,
    0b0111111111111000,
    0b0111111111111000,
    0b0111111111111000,
    0b0000000000000000,
    0b0000000000000000,
];

/// Generic document icon.
const FILE_ROWS: [u16; 16] = [
    0b0001111111000000,
    0b0001000001100000,
    0b0001000000110000,
    0b0001001111110000,
    0b0001001000010000,
    0b0001001111110000,
    0b0001001000010000,
    0b0001001111110000,
    0b0001001000010000,
    0b0001001111110000,
    0b0001000000010000,
    0b0001000000010000,
    0b0001000000010000,
    0b0001111111110000,
    0b0000000000000000,
    0b0000000000000000,
];

/// Computer icon.
const COMPUTER_ROWS: [u16; 16] = [
    0b0000000000000000,
    0b0011111111110000,
    0b0010000000010000,
    0b0010111111010000,
    0b0010100001010000,
    0b0010100001010000,
    0b0010100001010000,
    0b0010111111010000,
    0b0010000000010000,
    0b0011111111110000,
    0b0000011111000000,
    0b0000001110000000,
    0b0000011111000000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
];

/// Home icon.
const HOME_ROWS: [u16; 16] = [
    0b0000001100000000,
    0b0000011110000000,
    0b0000110011000000,
    0b0001100001100000,
    0b0011111111110000,
    0b0011000000110000,
    0b0011000000110000,
    0b0011001100110000,
    0b0011001100110000,
    0b0011000000110000,
    0b0011000000110000,
    0b0011000000110000,
    0b0011111111110000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
];

/// Trash icon.
const TRASH_ROWS: [u16; 16] = [
    0b0000011111000000,
    0b0001111111110000,
    0b0000011111000000,
    0b0000111111100000,
    0b0000110001100000,
    0b0000110001100000,
    0b0000110001100000,
    0b0000110001100000,
    0b0000110001100000,
    0b0000110001100000,
    0b0000110001100000,
    0b0000111111100000,
    0b0000111111100000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
];

/// Drive icon.
const DRIVE_ROWS: [u16; 16] = [
    0b0000000000000000,
    0b0011111111110000,
    0b0110000000011000,
    0b0110000000011000,
    0b0110000000011000,
    0b0110000000011000,
    0b0110000000011000,
    0b0111111111111000,
    0b0110000000011000,
    0b0110000000011000,
    0b0110000110011000,
    0b0110000110011000,
    0b0111111111111000,
    0b0000000000000000,
    0b0000000000000000,
    0b0000000000000000,
];

// Width of the 16-pixel icon bitmap (used in draw_icon16).
const ICON16_W: u32 = 16;

// ---------------------------------------------------------------------------
// Click zone bookkeeping
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum DesktopIconKind {
    Computer,
    Home,
    Network,
    Drive,
    Folder,
    Image,
    File,
    DesktopEntry,
}

struct DesktopIcon {
    name: String,
    label: String,
    _tooltip: String,
    _action: String,
    kind: DesktopIconKind,
    rect: Rect,
}

const DESKTOP_DOUBLE_CLICK_MS: u64 = 400;

struct DesktopPaths {
    _username: String,
    home_dir: String,
    desktop_dir: String,
    trash_dir: String,
    hostname: String,
}

#[derive(Clone, Copy)]
enum ContextMenuAction {
    Open,
    Copy,
    Cut,
    CopyPath,
    Paste,
    NewFolder,
    NewTextFile,
    Refresh,
    SortByName,
    OpenTerminalHere,
    WallpaperSettings,
}

#[derive(Clone, Copy)]
struct MenuItem {
    action: ContextMenuAction,
    label: &'static str,
    rect: Rect,
    icon: Option<IconImage>,
}

struct ContextMenuState {
    rect: Rect,
    items: Vec<MenuItem>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SystemMenuAction {
    AboutComputer,
    AboutOs,
    Devices,
    Tasks,
    ControlPanel,
}

const SYSTEM_MENU_ITEMS: [(&str, SystemMenuAction); 5] = [
    ("About This Computer", SystemMenuAction::AboutComputer),
    ("About SunlightOS", SystemMenuAction::AboutOs),
    ("Sunlight Devices", SystemMenuAction::Devices),
    ("Task Monitor", SystemMenuAction::Tasks),
    ("Control Panel", SystemMenuAction::ControlPanel),
];

const MENU_LABELS: [(&str, ContextMenuAction); 7] = [
    ("Paste", ContextMenuAction::Paste),
    ("New Folder", ContextMenuAction::NewFolder),
    ("New Text File", ContextMenuAction::NewTextFile),
    ("Refresh", ContextMenuAction::Refresh),
    ("Sort By Name", ContextMenuAction::SortByName),
    ("Open Terminal", ContextMenuAction::OpenTerminalHere),
    ("Wallpaper Settings", ContextMenuAction::WallpaperSettings),
];

// ---------------------------------------------------------------------------
// Desktop marquee-selection state machine
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum DesktopSelectState {
    Idle,
    /// Mouse button is down on empty desktop but hasn't moved past threshold yet.
    Armed {
        anchor: Point,
    },
    /// Past the 4-pixel threshold — rubber-band rectangle is visible.
    Dragging {
        anchor: Point,
        current: Point,
    },
}

// ---------------------------------------------------------------------------
// Shell application state
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PanelCivilTime {
    year: u16,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
    weekday_iso: u8,
}

impl PanelCivilTime {
    fn new(
        year: u16,
        month: u8,
        day: u8,
        hour: u8,
        minute: u8,
        second: u8,
        weekday_iso: u8,
    ) -> Option<Self> {
        sunlight_tz::is_valid_civil_time(year, month, day, hour, minute, second, weekday_iso)
            .then_some(Self {
                year,
                month,
                day,
                hour,
                minute,
                second,
                weekday_iso,
            })
    }
}

struct VortexShell {
    wallpaper: Option<Wallpaper>,
    wallpaper_config: DesktopConfig,
    wallpaper_error: bool,
    display_ep: CapabilityToken,
    desktop_paths: DesktopPaths,
    desktop_icons: Vec<DesktopIcon>,
    screen_w: u32,
    screen_h: u32,
    /// Bounds of each clickable pinned dock button (local coords), plus action.
    dock_zones: [(Rect, DockZone); DOCK_PINNED_COUNT],
    selected_icons: Vec<usize>,
    last_desktop_click_idx: Option<usize>,
    last_desktop_click_at: u64,
    context_menu: Option<ContextMenuState>,
    selection_state: DesktopSelectState,
    suppress_next_click: bool,
    /// Tracks whether mouse is hovering over a pinned dock icon (0..N).
    hover: Option<usize>,
    /// Tracks hover on the settings button in the left cluster.
    settings_hover: bool,
    /// Tracks hover on the enlarged workspace overview control.
    overview_hover: bool,
    /// Tracks hover on the search-palette trigger button.
    search_hover: bool,
    /// True between press and release while the pointer is held on Search.
    search_pressed: bool,
    /// Tracks hover on the bottom-shelf Trash control.
    trash_hover: bool,
    /// True when Trash contains items (drives empty vs full monochrome glyph).
    trash_full: bool,
    /// Last complete, validated local-civil snapshot from `timezone_service`.
    /// `None` is the typed unavailable state used before the first valid reply.
    status_time: Option<PanelCivilTime>,
    // TZ id bytes for tooltip (from /etc/localtime or GET_ZONE best effort)
    tz_id: [u8; 48],
    tz_id_len: usize,
    // Effective locale for formatting (LC_TIME or LANG from /etc/locale.conf)
    locale: [u8; 48],
    locale_len: usize,
    locale_needs_refresh: bool,
    /// Cached bounded summary of the primary Ethernet state.
    network: NetworkShellState,
    audio: AudioShellState,
    /// Next monotonic deadline for best-effort status polling.
    next_status_poll_ms: u64,
    /// Next monotonic deadline for network summary refresh.
    next_network_poll_ms: u64,
    next_audio_poll_ms: u64,
    /// Bounds of the power button for future click handling.
    power_zone: Rect,
    /// Bounds of the brand cell on the top-left.
    brand_zone: Rect,
    /// Bounds of the settings button in the left cluster.
    settings_zone: Rect,
    /// Bounds of the Sidebar button in the left cluster.
    sidebar_zone: Rect,
    /// Bounds of the Overview / Workspace Switcher button in the left cluster.
    overview_zone: Rect,
    /// Bounds of the dock's grid icon — toggles the Start Menu.
    launcher_zone: Rect,
    launcher_hover: bool,
    /// Bounds of the bottom-right Search control — toggles the Search Palette.
    search_zone: Rect,
    /// Bounds of the bottom-right Trash control (next to Search).
    trash_zone: Rect,
    /// TGA icon theme for desktop shortcuts.
    desktop_theme: DesktopTheme,
    /// TGA icon theme for the bottom dock.
    dock_theme: DockTheme,
    /// Material Symbols glyphs (panel, dock controls, search). Accent color at draw.
    symbols: SymbolTheme,
    /// App registry used for launch/focus/restore behavior. Pinned dock apps
    /// are those in [`DOCK_PINNED`]; remaining entries are Start-Menu /
    /// running-strip only but share the same launch/state-sync machinery.
    apps: [DockAppState; APP_REGISTRY_LEN],
    /// Single source of truth for running-application *indicators* (dock
    /// underline, Start Menu tile underline, All Apps underline, future search).
    /// [`Self::sync_app_registry`] updates the registry on each poll, then
    /// projects the resulting [`AppSnapshot`]s back into `apps[]` so the dock
    /// and Start Menu view code paths keep their existing `DockAppState` API.
    /// See `docs/GUI/START_MENU.md` and the `sunlight-shell-appstate` crate.
    app_registry: RunningAppRegistry,
    /// Dynamic dock entries for visible non-pinned windows.
    running_apps: Vec<RunningAppEntry>,
    /// User-provided icon overrides loaded from `desktop.toml`.
    icon_overrides: Vec<IconOverride>,
    /// Reused scratch buffer for LIST_WINDOWS snapshots.
    window_snapshots: Vec<WindowSnapshot>,
    /// Clickable bounds for the dynamic running-app strip.
    running_zones: Vec<(Rect, u64)>,
    /// Hovered running-app index, if any.
    running_hover: Option<usize>,
    /// Monotonic timestamp (ms) when the current running-app hover began.
    /// Drives the tooltip open delay (see RUNNING_TOOLTIP_DELAY_MS).
    running_hover_since: Option<u64>,

    // Top panel interactive zones (updated during draw_top_bar for hit testing)
    datetime_zone: Rect,
    net_zone: Rect,
    notif_zone: Rect,
    logout_zone: Rect,
    /// Active workspace (1..=4), mirrored from the display server via snapshot
    /// refresh. Kept runtime-only — never persisted.
    current_workspace: u8,
    /// Bounds of the whole [1][2][3][4] cluster, for hit-testing clicks.
    workspace_zone: Rect,
    /// Per-button click targets inside the workspace indicator.
    workspace_btn_zones: [Rect; WS_INDICATOR_COUNT],
    /// Top-panel focus/hover zones in left-to-right traversal order.
    top_panel_item_zones: [Rect; TOP_PANEL_ITEM_COUNT],
    /// Hovered top-panel item, if any.
    top_panel_hover: Option<usize>,
    /// Keyboard-focused top-panel item, if any.
    top_panel_focus: Option<usize>,
    /// Current presentation mode for the top panel.
    top_panel_presentation: PanelPresentation,

    // Popover / dialog / tooltip state (conservative, no overengineer)
    show_datetime_tooltip: bool,
    show_calendar_popover: bool,
    cal_popup_open_btn: Rect,
    cal_view_month: u8, // 1-12 current view (adjusted by offset)
    cal_view_year: u16,
    cal_selected_day: u8,
    cal_event_days: [bool; CAL_POPUP_DAYS],
    cal_scan_day: u8,
    cal_hover_day: Option<u8>,
    cal_selected_events: Vec<CalendarMiniEvent>,
    cal_selected_tasks: Vec<SelectedDayTaskPreview>,
    cal_selected_reminders: Vec<SelectedDayReminderPreview>,
    cal_last_loaded_key: [u8; 10],
    cal_last_loaded_key_len: usize,
    show_network_popover: bool,
    network_settings_btn: Rect,
    network_settings_focused: bool,
    show_sound_popover: bool,
    sound_settings_btn: Rect,
    sound_settings_focused: bool,
    sound_slider: sunlight_ui::widgets::Slider,
    sound_zone: Rect,
    last_sound_volume_sent: Option<u8>,
    last_sound_drag_ms: u64,
    show_notif_panel: bool,
    notif_dnd_toggle_r: Rect,
    notif_mark_seen_r: Rect,
    notif_dismiss_r: Rect,
    notif_dismiss_zones: Vec<(Rect, String)>,
    show_logout_confirm: bool,

    // Stash for logout dialog button rects (simple, recomputed often)
    logout_cancel_r: Rect,
    logout_confirm_r: Rect,
    /// Optional telemetry snapshot source for process-name fallback.
    telemetry: Option<Telemetry>,
    /// System Sidebar overlay. It is rendered inside the desktop shell window,
    /// so it is never a normal application window or task-list entry.
    sidebar: sidebar::SidebarState,
    /// Compact Workspace Switcher overlay (four existing workspaces).
    /// In-shell system overlay: no dock entry, no Alt+Tab, no Solar Focus Glow.
    workspace_switcher: workspace_switcher::WorkspaceSwitcherState,
    /// Centered Search Palette — keyboard-first application launcher.
    search_palette: search_palette::SearchPaletteState,
    /// Retry cadence if telemetry was unavailable during shell startup.
    next_sidebar_telemetry_retry_ms: u64,
    /// Next monotonic deadline for app/window registry polling.
    next_app_poll_ms: u64,
    /// Bounded cadence for non-allocating liveness telemetry.
    next_diagnostic_ms: u64,
    event_loop_iterations: u64,
    last_successful_event_ms: u64,
    input_events: u64,
    tick_events: u64,
    other_events: u64,
    events_dropped: u64,
    ipc_timeouts: u64,
    last_wrong_window_replies: u64,
    last_display_polls: u64,
    last_events_available: u64,
    last_events_dequeued: u64,
    last_local_ticks: u64,
    last_interleaved_polls: u64,
    /// Next launch trace id assigned by this shell process.
    next_launch_id: u64,
    /// Dark Start Menu overlay — search, pinned/all-apps/recent sections,
    /// power actions. See `start_menu.rs` and `docs/GUI/START_MENU.md`.
    start_menu: start_menu::StartMenuState,
    /// Compact Apple-style system menu anchored below the SunlightOS brand.
    show_system_menu: bool,
    system_menu_hover: Option<usize>,
    /// Session-only most-recently-used app list (newest first, capped),
    /// shown in the Start Menu's "Recent" section. Not persisted across
    /// restarts — falls back to a static "Suggested" set when empty.
    recent_apps: Vec<AppId>,
    #[cfg(feature = "stress")]
    stress_cycles: u64,
    #[cfg(feature = "stress")]
    stress_recovery_failures: u64,
}

impl VortexShell {
    fn new(display_ep: CapabilityToken) -> Self {
        let wallpaper_config = load_desktop_config();
        let wallpaper_worker_started = wallpaper_worker::start();
        let (wallpaper, wallpaper_error) = if wallpaper_worker_started {
            (None, false)
        } else {
            // Startup-only fallback if a native thread cannot be created.
            let (decoded, error) = load_wallpaper_from_config(&wallpaper_config);
            let wallpaper = decoded.and_then(|image| {
                Wallpaper::prepare(
                    &image.pixels,
                    image.width,
                    image.height,
                    image.width,
                    image.height,
                    None,
                )
            });
            (wallpaper, error)
        };
        let icon_overrides = load_desktop_icon_overrides();
        let desktop_paths = resolve_desktop_paths();
        ensure_directory(&desktop_paths.desktop_dir);
        if wallpaper_worker_started {
            debug_log("[VORTEX] wallpaper preparation scheduled\n");
        } else if wallpaper.is_some() {
            debug_log("[VORTEX] wallpaper loaded\n");
        } else if wallpaper_config.wallpaper.is_empty() {
            debug_log("[VORTEX] solid desktop color (no wallpaper image)\n");
        } else {
            debug_log("[VORTEX] wallpaper unavailable — using solid fallback\n");
        }
        let desktop_theme = DesktopTheme::load();
        let dock_theme = DockTheme::load();
        let symbols = SymbolTheme::load();
        let telemetry = if ENABLE_RUNNING_TASKBAR {
            match Telemetry::init() {
                Ok(t) => Some(t),
                Err(reason) => {
                    debug_log("[VORTEX] telemetry unavailable for running-app names: ");
                    debug_log(reason);
                    debug_log("\n");
                    None
                }
            }
        } else {
            debug_log("[VORTEX] running taskbar disabled for perf test\n");
            None
        };
        let mut shell = Self {
            wallpaper,
            wallpaper_config,
            wallpaper_error,
            display_ep,
            desktop_paths,
            desktop_icons: Vec::new(),
            screen_w: SAFE_FALLBACK_W,
            screen_h: SAFE_FALLBACK_H,
            dock_zones: [(Rect::new(0, 0, 0, 0), DockZone::Placeholder); DOCK_PINNED_COUNT],
            selected_icons: Vec::new(),
            last_desktop_click_idx: None,
            last_desktop_click_at: 0,
            context_menu: None,
            selection_state: DesktopSelectState::Idle,
            suppress_next_click: false,
            hover: None,
            settings_hover: false,
            overview_hover: false,
            search_hover: false,
            search_pressed: false,
            trash_hover: false,
            trash_full: false,
            status_time: None,
            tz_id: [
                b'U', b'T', b'C', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
            tz_id_len: 3,
            locale: [
                b'C', b'.', b'U', b'T', b'F', b'-', b'8', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            ],
            locale_len: 7,
            locale_needs_refresh: true,
            network: NetworkShellState::new(),
            audio: AudioShellState::new(),
            next_status_poll_ms: 0,
            next_network_poll_ms: 0,
            next_audio_poll_ms: 0,
            power_zone: Rect::new(0, 0, 0, 0),
            brand_zone: Rect::new(0, 0, 0, 0),
            settings_zone: Rect::new(0, 0, 0, 0),
            sidebar_zone: Rect::new(0, 0, 0, 0),
            overview_zone: Rect::new(0, 0, 0, 0),
            launcher_zone: Rect::new(0, 0, 0, 0),
            launcher_hover: false,
            search_zone: Rect::new(0, 0, 0, 0),
            trash_zone: Rect::new(0, 0, 0, 0),
            desktop_theme,
            dock_theme,
            symbols,
            datetime_zone: Rect::new(0, 0, 0, 0),
            net_zone: Rect::new(0, 0, 0, 0),
            notif_zone: Rect::new(0, 0, 0, 0),
            logout_zone: Rect::new(0, 0, 0, 0),
            current_workspace: 1,
            workspace_zone: Rect::new(0, 0, 0, 0),
            workspace_btn_zones: [Rect::new(0, 0, 0, 0); WS_INDICATOR_COUNT],
            top_panel_item_zones: [Rect::new(0, 0, 0, 0); TOP_PANEL_ITEM_COUNT],
            top_panel_hover: None,
            top_panel_focus: None,
            top_panel_presentation: PanelPresentation::Floating,
            show_datetime_tooltip: false,
            show_calendar_popover: false,
            cal_popup_open_btn: Rect::new(0, 0, 0, 0),
            cal_view_month: 1,
            cal_view_year: 1970,
            cal_selected_day: 1,
            cal_event_days: [false; CAL_POPUP_DAYS],
            cal_scan_day: 0,
            cal_hover_day: None,
            cal_selected_events: Vec::new(),
            cal_selected_tasks: Vec::new(),
            cal_selected_reminders: Vec::new(),
            cal_last_loaded_key: [0; 10],
            cal_last_loaded_key_len: 0,
            show_network_popover: false,
            network_settings_btn: Rect::new(0, 0, 0, 0),
            network_settings_focused: false,
            show_sound_popover: false,
            sound_settings_btn: Rect::new(0, 0, 0, 0),
            sound_settings_focused: false,
            sound_slider: sunlight_ui::widgets::Slider::horizontal(Rect::default())
                .with_range(0, 100)
                .with_value(65),
            sound_zone: Rect::new(0, 0, 0, 0),
            last_sound_volume_sent: None,
            last_sound_drag_ms: 0,
            show_notif_panel: false,
            notif_dnd_toggle_r: Rect::new(0, 0, 0, 0),
            notif_mark_seen_r: Rect::new(0, 0, 0, 0),
            notif_dismiss_r: Rect::new(0, 0, 0, 0),
            notif_dismiss_zones: Vec::new(),
            show_logout_confirm: false,
            logout_cancel_r: Rect::new(0, 0, 0, 0),
            logout_confirm_r: Rect::new(0, 0, 0, 0),
            apps: [
                DockAppState::new(AppId::Terminal, "Sunlight Terminal", AppId::Terminal),
                DockAppState::new(AppId::Chronos, "Sunlight DOS Terminal", AppId::Chronos),
                DockAppState::new(AppId::Calculator, "Sunlight Calculator", AppId::Calculator),
                DockAppState::new(AppId::Files, "Sunlight Files", AppId::Files),
                DockAppState::new(AppId::Settings, "System Preferences", AppId::Settings),
                // Start-Menu / running-strip only (not in DOCK_PINNED).
                DockAppState::new(AppId::Tasks, "Task Manager", AppId::Tasks),
                DockAppState::new(AppId::Bench, "Sunlight Bench", AppId::Bench),
                DockAppState::new(AppId::TextEditor, "Sunlight Edit", AppId::TextEditor),
                DockAppState::new(AppId::Writer, "Sunlight Writer", AppId::Writer),
                DockAppState::new(AppId::Calendar, "Sunlight Calendar", AppId::Calendar),
                DockAppState::new(AppId::Devices, "Sunlight Devices", AppId::Devices),
                DockAppState::new(AppId::RappidRabbit, "Rappid Rabbit", AppId::RappidRabbit),
                DockAppState::new(AppId::ApiLab, "Sunlight API Lab", AppId::ApiLab),
                // Start-Menu only graphical DOS game (Chronos bundle)
                DockAppState::new(AppId::Mines, "Sunlight Mines", AppId::Mines),
                DockAppState::new(
                    AppId::SiliconEchoes,
                    "Silicon Echoes: 1993",
                    AppId::SiliconEchoes,
                ),
                DockAppState::new(AppId::Welcome, "Welcome to SunlightOS", AppId::Welcome),
                DockAppState::new(AppId::WiseOwl, "Wise Owl", AppId::WiseOwl),
                DockAppState::new(AppId::MelodyMina, "Melody Mina", AppId::MelodyMina),
                DockAppState::new(
                    AppId::VoiceRecorder,
                    "Sunlight Voice Recorder",
                    AppId::VoiceRecorder,
                ),
                DockAppState::new(
                    AppId::DocumentViewer,
                    "Document Viewer",
                    AppId::DocumentViewer,
                ),
                DockAppState::new(AppId::Empires, "Sunlight Empires", AppId::Empires),
                DockAppState::new(
                    AppId::DosNavigator,
                    "DOS Navigator 1.51",
                    AppId::DosNavigator,
                ),
                DockAppState::new(AppId::Btop, "Btop", AppId::Btop),
                DockAppState::new(AppId::Git, "Git", AppId::Git),
                DockAppState::new(AppId::Clock, "Sunlight Clock", AppId::Clock),
            ],
            app_registry: RunningAppRegistry::new(),
            running_apps: Vec::new(),
            icon_overrides,
            window_snapshots: Vec::new(),
            running_zones: Vec::new(),
            running_hover: None,
            running_hover_since: None,
            telemetry,
            sidebar: sidebar::SidebarState::new(),
            workspace_switcher: workspace_switcher::WorkspaceSwitcherState::new(),
            search_palette: search_palette::SearchPaletteState::new(),
            next_sidebar_telemetry_retry_ms: 0,
            next_app_poll_ms: 0,
            next_diagnostic_ms: 0,
            event_loop_iterations: 0,
            last_successful_event_ms: 0,
            input_events: 0,
            tick_events: 0,
            other_events: 0,
            events_dropped: 0,
            ipc_timeouts: 0,
            last_wrong_window_replies: 0,
            last_display_polls: 0,
            last_events_available: 0,
            last_events_dequeued: 0,
            last_local_ticks: 0,
            last_interleaved_polls: 0,
            next_launch_id: 1,
            start_menu: start_menu::StartMenuState::new(),
            show_system_menu: false,
            system_menu_hover: None,
            recent_apps: Vec::new(),
            #[cfg(feature = "stress")]
            stress_cycles: 0,
            #[cfg(feature = "stress")]
            stress_recovery_failures: 0,
        };
        shell.reload_desktop_icons();
        shell
    }

    fn maybe_reload_wallpaper(&mut self, _now: u64, width: u32, height: u32) {
        if let Some(mut prepared) = wallpaper_worker::take(width, height) {
            let started = monotonic_millis();
            core::mem::swap(&mut self.wallpaper, &mut prepared.image);
            core::mem::swap(&mut self.wallpaper_config, &mut prepared.config);
            self.wallpaper_error = prepared.error;
            if self.icon_overrides != prepared.overrides {
                core::mem::swap(&mut self.icon_overrides, &mut prepared.overrides);
                for entry in &mut self.running_apps {
                    entry.icon = None;
                }
            }
            wallpaper_worker::retire(prepared);
            if option_env!("SUNLIGHT_UI_AUDIO_DIAGNOSTICS").is_some() {
                debug_log(&alloc::format!(
                    "[WALLPAPER] swap_ms={}\n",
                    monotonic_millis() - started
                ));
            }
        }
    }

    fn refresh_status(&mut self) -> bool {
        let mut dirty = false;
        let mut clock_changed = false;
        let mut first_valid_snapshot = false;

        let mut tmp_tz = [0u8; 48];
        let mut tmp_tz_l = 0usize;
        if let Some((y, mon, d, h, mi, s, weekday_iso)) =
            query_local_full(&mut tmp_tz, &mut tmp_tz_l)
        {
            // The shared wire decoder validates first; keep this presentation
            // boundary defensive so no invalid or partial civil state is cached.
            if let Some(next) = PanelCivilTime::new(y, mon, d, h, mi, s, weekday_iso) {
                if self.status_time != Some(next) {
                    first_valid_snapshot = self.status_time.is_none();
                    self.status_time = Some(next);
                    clock_changed = true;
                    if tmp_tz_l > 0 && tmp_tz_l <= 48 {
                        self.tz_id[..tmp_tz_l].copy_from_slice(&tmp_tz[..tmp_tz_l]);
                        self.tz_id_len = tmp_tz_l;
                    }
                    dirty = true;
                }
            }
        }

        // Load initially and then only once per five-minute boundary.
        let five_minute_boundary = self
            .status_time
            .is_some_and(|time| clock_changed && time.minute % 5 == 0);
        if self.locale_needs_refresh || five_minute_boundary {
            self.locale_needs_refresh = false;
            if let Some(loc) = read_locale_effective() {
                let b = loc.as_bytes();
                let n = b.len().min(47);
                self.locale[..n].copy_from_slice(&b[..n]);
                self.locale[n] = 0;
                self.locale_len = n;
                dirty = true;
            }
        }

        if first_valid_snapshot {
            if let Some(time) = self.status_time {
                let locale =
                    core::str::from_utf8(&self.locale[..self.locale_len]).unwrap_or("C.UTF-8");
                let formatted = format_center_datetime(
                    time.year,
                    time.month,
                    time.day,
                    time.hour,
                    time.minute,
                    time.weekday_iso,
                    locale,
                );
                debug_log(&alloc::format!(
                    "[VORTEX][time] source=timezone_service local={:04}-{:02}-{:02}T{:02}:{:02}:{:02} weekday_iso={} formatted=\"{}\"\n",
                    time.year,
                    time.month,
                    time.day,
                    time.hour,
                    time.minute,
                    time.second,
                    time.weekday_iso,
                    formatted
                ));
            }
        }

        dirty
    }

    fn refresh_network_state(&mut self) -> bool {
        let previous = self.network;
        match NetworkClient::new().panel_summary() {
            Ok(summary) => self.network.update_from_summary(summary),
            Err(error) => self.network.update_from_error(error),
        }
        self.network != previous
    }

    fn refresh_network_state_if_due(&mut self, now: u64) -> bool {
        if now < self.next_network_poll_ms {
            return false;
        }
        self.next_network_poll_ms = now.saturating_add(if self.show_network_popover {
            NETWORK_POPOVER_POLL_MS
        } else {
            NETWORK_STATUS_POLL_MS
        });
        self.refresh_network_state()
    }

    fn refresh_audio_state(&mut self) -> bool {
        let previous = self.audio;
        self.audio.update(AudioClient::new().snapshot());
        if !self.sound_slider.dragging {
            if let Some(snap) = self.audio.snapshot {
                self.sound_slider.set_value(snap.volume as u32);
            }
        }
        self.audio != previous
    }

    fn refresh_audio_state_if_due(&mut self, now: u64) -> bool {
        if now < self.next_audio_poll_ms {
            return false;
        }
        self.next_audio_poll_ms = now.saturating_add(if self.show_sound_popover {
            AUDIO_POPOVER_POLL_MS
        } else {
            AUDIO_STATUS_POLL_MS
        });
        self.refresh_audio_state()
    }

    fn reset_calendar_view_to_today(&mut self) {
        let today = self.status_time;
        self.cal_view_month = today.map_or(1, |time| time.month);
        self.cal_view_year = today.map_or(1970, |time| time.year);
        self.cal_selected_day = today.map_or(1, |time| time.day);
        self.cal_event_days = [false; CAL_POPUP_DAYS];
        self.cal_scan_day = 1;
        self.cal_hover_day = None;
        self.invalidate_calendar_selection();
    }

    fn invalidate_calendar_selection(&mut self) {
        self.cal_last_loaded_key_len = 0;
        self.cal_selected_events.clear();
        self.cal_selected_tasks.clear();
        self.cal_selected_reminders.clear();
    }

    /// One bounded storage step per input-poll opportunity, never during paint.
    fn advance_calendar_load(&mut self) -> bool {
        if !self.show_calendar_popover {
            return false;
        }
        if self.cal_last_loaded_key_len == 0 {
            self.refresh_calendar_popover_data();
            return true;
        }
        let day = self.cal_scan_day;
        if day == 0 {
            return false;
        }
        let idx = cal_weekday_sun0(self.cal_view_year, self.cal_view_month, 1) + day as usize - 1;
        self.cal_event_days[idx] =
            calendar_day_has_items(self.cal_view_year, self.cal_view_month, day);
        self.cal_scan_day = if day < cal_days_in_month(self.cal_view_year, self.cal_view_month) {
            day + 1
        } else {
            0
        };
        self.cal_event_days[idx]
    }

    fn refresh_calendar_popover_data(&mut self) {
        let key = format_cal_date(
            self.cal_view_year,
            self.cal_view_month,
            self.cal_selected_day,
        );
        let kb = key.as_bytes();
        if kb.len() == self.cal_last_loaded_key_len
            && self.cal_last_loaded_key[..self.cal_last_loaded_key_len] == *kb
        {
            return;
        }
        self.cal_selected_events = load_calendar_events_for_day(
            self.cal_view_year,
            self.cal_view_month,
            self.cal_selected_day,
        );
        let (tasks, reminders) = load_tasks_and_reminders_for_day(
            self.cal_view_year,
            self.cal_view_month,
            self.cal_selected_day,
        );
        self.cal_selected_tasks = tasks;
        self.cal_selected_reminders = reminders;
        self.cal_last_loaded_key_len = kb.len().min(self.cal_last_loaded_key.len());
        self.cal_last_loaded_key[..self.cal_last_loaded_key_len]
            .copy_from_slice(&kb[..self.cal_last_loaded_key_len]);
    }

    fn reload_desktop_icons(&mut self) {
        self.context_menu = None;
        self.desktop_icons = load_desktop_icons(&self.desktop_paths);
        self.trash_full = trash_has_items(&self.desktop_paths.trash_dir);
        self.selected_icons.clear();
        self.last_desktop_click_idx = None;
        self.last_desktop_click_at = 0;
        if self.selected_icons.is_empty() {
            self.selection_state = DesktopSelectState::Idle;
        }
    }

    fn app(&self, app_id: AppId) -> &DockAppState {
        self.apps
            .iter()
            .find(|app| app.app_id == app_id)
            .expect("app registry entry missing")
    }

    fn app_mut(&mut self, app_id: AppId) -> &mut DockAppState {
        self.apps
            .iter_mut()
            .find(|app| app.app_id == app_id)
            .expect("app registry entry missing")
    }

    fn app_state_name(state: AppLaunchState) -> &'static str {
        match state {
            AppLaunchState::NotRunning => "NotRunning",
            AppLaunchState::Launching => "Launching",
            AppLaunchState::Running => "Running",
            AppLaunchState::Minimized => "Minimized",
            AppLaunchState::Closing => "Closing",
            AppLaunchState::Failed => "Failed",
        }
    }

    /// Maps the shell's [`AppId`] to the registry crate's [`AppStateAppId`].
    /// The two enums are deliberately declared in identical variant order so a
    /// plain match is exhaustive without a fall-through; any new app added to
    /// one must be added to the other.
    fn to_app_state_id(app_id: AppId) -> AppStateAppId {
        match app_id {
            AppId::Terminal => AppStateAppId::Terminal,
            AppId::Chronos => AppStateAppId::Chronos,
            AppId::Calculator => AppStateAppId::Calculator,
            AppId::Files => AppStateAppId::Files,
            AppId::Settings => AppStateAppId::Settings,
            AppId::Tasks => AppStateAppId::Tasks,
            AppId::Bench => AppStateAppId::Bench,
            AppId::TextEditor => AppStateAppId::TextEditor,
            AppId::Writer => AppStateAppId::Writer,
            AppId::Calendar => AppStateAppId::Calendar,
            AppId::Clock => AppStateAppId::Clock,
            AppId::Devices => AppStateAppId::Devices,
            AppId::RappidRabbit => AppStateAppId::RappidRabbit,
            AppId::ApiLab => AppStateAppId::ApiLab,
            AppId::Mines => AppStateAppId::Mines,
            AppId::DosNavigator => AppStateAppId::DosNavigator,
            AppId::Btop => AppStateAppId::Btop,
            AppId::Git => AppStateAppId::Git,
            AppId::SiliconEchoes => AppStateAppId::SiliconEchoes,
            AppId::Empires => AppStateAppId::Empires,
            AppId::Welcome => AppStateAppId::Welcome,
            AppId::WiseOwl => AppStateAppId::WiseOwl,
            AppId::MelodyMina => AppStateAppId::MelodyMina,
            AppId::VoiceRecorder => AppStateAppId::VoiceRecorder,
            AppId::DocumentViewer => AppStateAppId::DocumentViewer,
        }
    }

    /// Maps the registry crate's [`AppRunState`] back to the shell's
    /// [`AppLaunchState`] for view projection. `ClosingAwaitExit` collapses to
    /// the existing `Closing` value so the dock and Start Menu views continue
    /// to recognise the brief close-in-flight state by the same name.
    fn from_app_run_state(state: AppRunState) -> AppLaunchState {
        match state {
            AppRunState::Idle => AppLaunchState::NotRunning,
            AppRunState::Launching => AppLaunchState::Launching,
            AppRunState::Running => AppLaunchState::Running,
            AppRunState::Minimized => AppLaunchState::Minimized,
            AppRunState::ClosingAwaitExit => AppLaunchState::Closing,
            AppRunState::Failed => AppLaunchState::Failed,
        }
    }

    fn app_launch_path(app_id: AppId) -> &'static str {
        match app_id {
            AppId::Terminal => "/bin/sunlight-terminal",
            AppId::Chronos => "/Applications/ChronosDosShell.sunapp",
            AppId::Calculator => "/bin/calculator",
            AppId::Files => "/bin/sunlight-files",
            AppId::Settings => "/bin/control-panel",
            AppId::Tasks => "/bin/sunlight-tasks",
            AppId::Bench => "/bin/sunbench",
            AppId::TextEditor => "/bin/sunlight-edit",
            AppId::Writer => "/bin/sunlight-writer",
            AppId::Calendar => "/bin/sunlight-calendar",
            AppId::Clock => "/bin/sunlight-clock",
            AppId::Devices => "/bin/sunlight-devices",
            AppId::RappidRabbit => "/bin/rappid-rabbit",
            AppId::ApiLab => "/bin/sunlight-api-lab",
            AppId::Mines => "/Applications/SunlightMines.sunapp",
            AppId::DosNavigator => "/Applications/DosNavigator.sunapp",
            AppId::Btop => "/Applications/Btop.sunapp",
            AppId::Git => "/Applications/Git.sunapp",
            AppId::SiliconEchoes => "/bin/silicon-echoes",
            AppId::Empires => "/bin/sunlight-empires",
            AppId::Welcome => "/bin/welcome",
            AppId::WiseOwl => "/bin/wiseowl",
            AppId::MelodyMina => "/bin/melody-mina",
            AppId::VoiceRecorder => "/bin/voice-recorder",
            AppId::DocumentViewer => "/bin/sunlight-docview",
        }
    }

    fn app_launch_command(app_id: AppId) -> &'static [u8] {
        match app_id {
            AppId::Terminal => b"terminal",
            AppId::Chronos => b"sunlight-dos-terminal",
            AppId::Calculator => b"calculator",
            AppId::Files => b"files",
            AppId::Settings => b"settings",
            AppId::Tasks => b"tasks",
            AppId::Bench => b"bench",
            AppId::TextEditor => b"sunlight-edit",
            AppId::Writer => b"sunlight-writer",
            AppId::Calendar => b"calendar",
            AppId::Clock => b"clock",
            AppId::Devices => b"sunlight-devices",
            AppId::RappidRabbit => b"rappid-rabbit",
            AppId::ApiLab => b"sunlight-api-lab",
            AppId::Mines => b"sunlight-mines",
            AppId::DosNavigator => b"dos-navigator",
            AppId::Btop => b"btop",
            AppId::Git => b"git",
            AppId::SiliconEchoes => b"silicon-echoes",
            AppId::Empires => b"/bin/sunlight-empires",
            AppId::Welcome => b"welcome",
            AppId::WiseOwl => b"wiseowl",
            // Use the stable native path for dock launches. This remains
            // compatible with images whose linked sun_exec registry predates
            // Melody Mina while the canonical ID and aliases continue to be
            // available to search, runners, and command-line launches.
            AppId::MelodyMina => b"/bin/melody-mina",
            AppId::VoiceRecorder => b"/bin/voice-recorder",
            AppId::DocumentViewer => b"/bin/sunlight-docview",
        }
    }

    fn app_trace_subject(app_id: AppId) -> &'static str {
        match app_id {
            AppId::Terminal => "app=terminal",
            AppId::Chronos => "app=chronos",
            AppId::Calculator => "app=calculator",
            AppId::Files => "app=files",
            AppId::Settings => "app=control-panel",
            AppId::Tasks => "app=tasks",
            AppId::Bench => "app=bench",
            AppId::TextEditor => "app=sunlight-edit",
            AppId::Writer => "app=sunlight-writer",
            AppId::Calendar => "app=sunlight-calendar",
            AppId::Clock => "app=sunlight-clock",
            AppId::Devices => "app=sunlight-devices",
            AppId::RappidRabbit => "app=rappid-rabbit",
            AppId::ApiLab => "app=sunlight-api-lab",
            AppId::Mines => "app=sunlight-mines",
            AppId::DosNavigator => "app=dos-navigator",
            AppId::Btop => "app=btop",
            AppId::Git => "app=git",
            AppId::SiliconEchoes => "app=silicon-echoes",
            AppId::Empires => "app=sunlight-empires",
            AppId::Welcome => "app=welcome",
            AppId::WiseOwl => "app=wiseowl",
            AppId::MelodyMina => "app=melody-mina",
            AppId::VoiceRecorder => "app=voice-recorder",
            AppId::DocumentViewer => "app=sunlight-docview",
        }
    }

    fn app_allows_multiple_instances(app_id: AppId) -> bool {
        matches!(
            app_id,
            AppId::Calendar | AppId::Chronos | AppId::Mines | AppId::SiliconEchoes | AppId::Empires
        )
    }

    fn open_file_via_resolver(&mut self, path: &str, source: LaunchSource) -> bool {
        let trace = self.next_launch_trace(source);
        match sun_open::open_path(trace, source, path.as_bytes()) {
            Ok(result) => {
                debug_log("[VORTEX] open_path ok path=\"");
                debug_log(path);
                debug_log("\" pid=");
                debug_log_u32(result.pid as u32);
                debug_log("\n");
                true
            }
            Err(err) => {
                let (title, body) = open_error_notification(err, path);
                debug_log("[VORTEX] open_path failed path=\"");
                debug_log(path);
                debug_log("\" error=");
                debug_log(body);
                debug_log("\n");
                let _ = show_notification(NotificationKind::Error, title, body, 5000);
                false
            }
        }
    }

    fn selected_file_paths(&self) -> Result<Vec<String>, &'static str> {
        let mut paths = Vec::new();
        for index in &self.selected_icons {
            let icon = self
                .desktop_icons
                .get(*index)
                .ok_or("Selection is no longer available")?;
            if !matches!(
                icon.kind,
                DesktopIconKind::File
                    | DesktopIconKind::Image
                    | DesktopIconKind::DesktopEntry
                    | DesktopIconKind::Folder
            ) {
                return Err(
                    "Select desktop files or folders; system shortcuts cannot be transferred",
                );
            }
            paths.push(icon._action.clone());
        }
        if paths.is_empty() {
            return Err("No desktop files selected");
        }
        Ok(paths)
    }

    fn desktop_file_error(message: &str) {
        let _ = show_notification(NotificationKind::Error, "Desktop files", message, 6000);
    }

    fn copy_desktop_files(&mut self, cut: bool, path_text: bool) -> bool {
        let result = self.selected_file_paths().and_then(|paths| {
            if path_text {
                sunlight_ui::clipboard::set_text_from(b"sunlight-vortex-shell", &paths.join("\n"))
            } else {
                sunlight_ui::clipboard::set_files(b"sunlight-vortex-shell", &paths, cut)
            }
            .map_err(|error| error.message())
        });
        match result {
            Ok(()) => {
                let _ = show_notification(
                    NotificationKind::Info,
                    "Desktop files",
                    if path_text {
                        "Paths copied"
                    } else if cut {
                        "Cut selection; paste to move"
                    } else {
                        "Selection copied"
                    },
                    2500,
                );
            }
            Err(message) => Self::desktop_file_error(message),
        }
        true
    }

    fn paste_desktop_files(&mut self) -> bool {
        let item = match sunlight_ui::clipboard::get_files() {
            Ok(item) => item,
            Err(error) => {
                Self::desktop_file_error(
                    if error == sunlight_ui::clipboard::ClipboardError::Unsupported {
                        "Clipboard does not contain files"
                    } else {
                        error.message()
                    },
                );
                return true;
            }
        };
        let result =
            libc::file_ops::transfer(&item.paths, &self.desktop_paths.desktop_dir, item.cut);
        let completed = match &result {
            Ok(count) => *count,
            Err(error) => error.completed,
        };
        let consumed =
            sunlight_ui::clipboard::finish_cut(&item, completed, b"sunlight-vortex-shell");
        self.reload_desktop_icons();
        match result {
            Ok(_) => {
                let _ = show_notification(
                    NotificationKind::Info,
                    "Desktop files",
                    if item.cut {
                        "Selection moved to Desktop"
                    } else {
                        "Selection copied to Desktop"
                    },
                    3000,
                );
            }
            Err(error) => Self::desktop_file_error(&alloc::format!(
                "{} completed. {}",
                completed,
                error.message
            )),
        }
        if consumed.is_err() {
            Self::desktop_file_error(
                "Move completed, but clipboard update failed; copy the remaining items again",
            );
        }
        true
    }

    fn create_desktop_item(&mut self, folder: bool) -> bool {
        if let Err(message) = libc::file_ops::create_item(&self.desktop_paths.desktop_dir, folder) {
            Self::desktop_file_error(message);
        }
        self.reload_desktop_icons();
        true
    }

    fn select_only_desktop_icon(&mut self, idx: usize) {
        self.selected_icons.clear();
        self.selected_icons.push(idx);
    }

    fn clear_desktop_selection(&mut self) {
        self.selected_icons.clear();
        self.last_desktop_click_idx = None;
        self.last_desktop_click_at = 0;
    }

    fn select_desktop_icons_in_rect(&mut self, rect: Rect) {
        self.selected_icons.clear();
        for (idx, icon) in self.desktop_icons.iter().enumerate() {
            if icon.rect.w == 0 || icon.rect.h == 0 {
                continue;
            }
            if icon.rect.intersect(rect).is_some() {
                self.selected_icons.push(idx);
            }
        }
    }

    fn desktop_selection_rect(&self) -> Option<Rect> {
        let (anchor, current) = match self.selection_state {
            DesktopSelectState::Dragging { anchor, current } => (anchor, current),
            _ => return None,
        };
        let x = anchor.x.min(current.x);
        let y = anchor.y.min(current.y);
        let w = (anchor.x - current.x).unsigned_abs().max(1);
        let h = (anchor.y - current.y).unsigned_abs().max(1);
        Some(Rect::new(x, y, w, h))
    }

    fn launch_desktop_icon(&mut self, idx: usize, now: u64) -> bool {
        let (kind, path) = {
            let Some(icon) = self.desktop_icons.get(idx) else {
                return false;
            };
            (icon.kind, icon._action.clone())
        };
        self.select_only_desktop_icon(idx);
        match kind {
            DesktopIconKind::File | DesktopIconKind::Image | DesktopIconKind::DesktopEntry => {
                self.open_file_via_resolver(&path, LaunchSource::Shortcut)
            }
            DesktopIconKind::Network => {
                self.open_app_from_ui(AppId::Settings, now, LaunchSource::Shortcut)
            }
            DesktopIconKind::Folder | DesktopIconKind::Home | DesktopIconKind::Drive => {
                let trace = self.next_launch_trace(LaunchSource::Shortcut);
                match sun_exec::launch(sun_exec::LaunchRequest {
                    trace,
                    source: LaunchSource::Shortcut,
                    command: b"files",
                    args: &[path.as_bytes()],
                    require_display: true,
                }) {
                    Ok(_) => true,
                    Err(_) => {
                        Self::desktop_file_error("Cannot open folder in Files");
                        false
                    }
                }
            }
            DesktopIconKind::Computer => {
                self.open_app_from_ui(AppId::Files, now, LaunchSource::Shortcut)
            }
        }
    }

    fn handle_desktop_icon_click(&mut self, idx: usize, now: u64) -> bool {
        let is_double_click = self.last_desktop_click_idx == Some(idx)
            && now.saturating_sub(self.last_desktop_click_at) <= DESKTOP_DOUBLE_CLICK_MS;
        self.select_only_desktop_icon(idx);
        self.last_desktop_click_idx = Some(idx);
        self.last_desktop_click_at = now;
        if is_double_click {
            let launched = self.launch_desktop_icon(idx, now);
            self.last_desktop_click_idx = None;
            self.last_desktop_click_at = 0;
            launched
        } else {
            true
        }
    }

    fn arm_desktop_marquee(&mut self, anchor: Point) {
        trace_selection("[DESKTOP] selection armed");
        self.selection_state = DesktopSelectState::Armed { anchor };
        self.suppress_next_click = false;
        self.clear_desktop_selection();
    }

    fn update_desktop_marquee(&mut self, point: Point) {
        const DRAG_THRESHOLD: i32 = 4;
        match self.selection_state {
            DesktopSelectState::Armed { anchor } => {
                let dx = (point.x - anchor.x).abs();
                let dy = (point.y - anchor.y).abs();
                if dx >= DRAG_THRESHOLD || dy >= DRAG_THRESHOLD {
                    trace_selection("[DESKTOP] selection active");
                    self.selection_state = DesktopSelectState::Dragging {
                        anchor,
                        current: point,
                    };
                    if let Some(rect) = self.desktop_selection_rect() {
                        self.select_desktop_icons_in_rect(rect);
                    }
                }
            }
            DesktopSelectState::Dragging { anchor, .. } => {
                self.selection_state = DesktopSelectState::Dragging {
                    anchor,
                    current: point,
                };
                if let Some(rect) = self.desktop_selection_rect() {
                    self.select_desktop_icons_in_rect(rect);
                }
            }
            DesktopSelectState::Idle => {}
        }
    }

    fn end_selection_gesture(&mut self) {
        if !matches!(self.selection_state, DesktopSelectState::Idle) {
            trace_selection("[DESKTOP] selection released");
        }
        self.selection_state = DesktopSelectState::Idle;
    }

    fn next_launch_trace(&mut self, source: LaunchSource) -> LaunchTrace {
        let trace = LaunchTrace::new(self.next_launch_id, source, monotonic_millis());
        self.next_launch_id = self.next_launch_id.saturating_add(1);
        trace
    }

    fn register_launch_trace(&self, trace: LaunchTrace, pid: u64, app_id: AppId) {
        let reply = ipc_call_timeout(
            self.display_ep,
            IpcMsg::with_label(SgpMsg::LAUNCH_TRACE)
                .word(0, trace.launch_id)
                .word(1, trace.source as u64)
                .word(2, pid)
                .word(3, trace.requested_at_ms),
            DISPLAY_IPC_TIMEOUT_MS,
        );
        if reply.is_err() {
            debug_log("[VORTEX] launch_trace_register_failed(");
            debug_log(Self::app_trace_subject(app_id));
            debug_log(", pid=");
            debug_log_u32(pid as u32);
            debug_log(")\n");
        }
    }

    fn log_launch_trace(
        trace: LaunchTrace,
        app_id: AppId,
        phase: &str,
        pid: Option<u64>,
        now: u64,
    ) {
        launch_trace::log_phase(trace, Self::app_trace_subject(app_id), phase, pid, now);
    }

    fn dock_zone_app(slot: usize) -> DockZone {
        DOCK_PINNED
            .get(slot)
            .copied()
            .map(DockZone::App)
            .unwrap_or(DockZone::Placeholder)
    }

    /// True only for apps that already have a dedicated dock pin. Those are
    /// excluded from the dynamic running-apps strip to avoid showing the same
    /// app twice. Start-Menu-only apps have no pin, so they *are* shown in the
    /// running strip when open — otherwise they'd be invisible in the taskbar.
    fn app_pid_has_dock_icon(&self, pid: u64) -> bool {
        self.apps
            .iter()
            .any(|app| app.pid == Some(pid) && DOCK_PINNED.iter().any(|id| *id == app.app_id))
    }

    fn process_name_hint<'a>(
        window: &WindowSnapshot,
        telem: Option<&'a SystemSnapshot>,
    ) -> Option<&'a str> {
        telem.and_then(|snap| Self::process_name_for_pid(window.owner_pid, snap))
    }

    fn process_name_for_pid<'a>(pid: u64, snap: &'a SystemSnapshot) -> Option<&'a str> {
        snap.procs
            .iter()
            .take(snap.proc_count)
            .find(|proc| proc.pid as u64 == pid)
            .map(|proc| proc.name_str())
    }

    fn running_display_name<'a>(
        &self,
        window: &WindowSnapshot,
        telem: Option<&SystemSnapshot>,
        buf: &'a mut [u8; RUNNING_NAME_BUF],
    ) -> &'a str {
        let title_len = copy_sanitized_ascii(&window.title, buf);
        if title_len > 0 {
            return core::str::from_utf8(&buf[..title_len]).unwrap_or("App");
        }

        if let Some(name) = Self::process_name_hint(window, telem) {
            let name_len = copy_sanitized_ascii(name.as_bytes(), buf);
            if name_len > 0 {
                return core::str::from_utf8(&buf[..name_len]).unwrap_or("App");
            }
        }

        let len = write_fallback_app_name(window.owner_pid, buf);
        core::str::from_utf8(&buf[..len]).unwrap_or("App")
    }

    fn is_rtl_locale(&self) -> bool {
        let locale = core::str::from_utf8(&self.locale[..self.locale_len]).unwrap_or("");
        locale.starts_with("fa") || locale.starts_with("ar") || locale.starts_with("he")
    }

    fn log_app_click(&self, app_id: AppId) {
        let app = self.app(app_id);
        debug_log("[VORTEX] dock_app_click(");
        debug_log(app.display_name);
        debug_log(", ");
        debug_log(Self::app_state_name(app.state));
        if app.state == AppLaunchState::Failed {
            let error = app.error_str();
            if !error.is_empty() {
                debug_log(", ");
                debug_log(error);
            }
        }
        debug_log(", attempts=");
        debug_log_u32(app.launch_attempts);
        debug_log(", blocked=");
        debug_log_u32(app.duplicate_blocks);
        debug_log(")\n");
    }

    fn top_panel_item_at_point(&self, point: Point) -> Option<usize> {
        let mut i = 0usize;
        while i < self.top_panel_item_zones.len() {
            if self.top_panel_item_zones[i].contains(point) {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    fn top_panel_focus_step(&mut self, reverse: bool) -> bool {
        let next = match self.top_panel_focus {
            Some(idx) if reverse => {
                if idx == 0 {
                    TOP_PANEL_ITEM_COUNT - 1
                } else {
                    idx - 1
                }
            }
            Some(idx) => (idx + 1) % TOP_PANEL_ITEM_COUNT,
            None if reverse => TOP_PANEL_ITEM_COUNT - 1,
            None => 0,
        };
        let changed = self.top_panel_focus != Some(next);
        self.top_panel_focus = Some(next);
        self.show_datetime_tooltip = false;
        changed
    }

    fn set_top_panel_focus(&mut self, item: Option<usize>) -> bool {
        if self.top_panel_focus == item {
            return false;
        }
        self.top_panel_focus = item;
        if item != Some(TOP_ITEM_DATETIME) {
            self.show_datetime_tooltip = false;
        }
        true
    }

    fn switch_workspace(&mut self, ws: u8) -> bool {
        if !(1..=WS_INDICATOR_COUNT as u8).contains(&ws) {
            return false;
        }
        self.current_workspace = ws;
        let _ = ipc_call_timeout(
            self.display_ep,
            IpcMsg::with_label(SgpMsg::SET_WORKSPACE).word(0, ws as u64),
            DISPLAY_IPC_TIMEOUT_MS,
        );
        true
    }

    fn toggle_system_menu_from_panel(&mut self) -> bool {
        self.show_calendar_popover = false;
        self.show_network_popover = false;
        self.network_settings_focused = false;
        self.show_sound_popover = false;
        self.sound_settings_focused = false;
        self.show_notif_panel = false;
        self.show_logout_confirm = false;
        self.show_datetime_tooltip = false;
        self.context_menu = None;
        if self.start_menu.is_open() {
            self.start_menu.close();
        }
        let _ = self.workspace_switcher.close();
        let _ = self.search_palette.close();
        self.show_system_menu = !self.show_system_menu;
        self.system_menu_hover = None;
        true
    }

    fn toggle_network_popover(&mut self) -> bool {
        self.show_calendar_popover = false;
        self.show_notif_panel = false;
        self.show_logout_confirm = false;
        self.show_datetime_tooltip = false;
        self.show_sound_popover = false;
        self.sound_settings_focused = false;
        self.network_settings_focused = false;
        self.show_network_popover = !self.show_network_popover;
        if self.show_network_popover {
            self.next_network_poll_ms = 0;
            let _ = self.refresh_network_state();
            self.next_network_poll_ms = monotonic_millis().saturating_add(NETWORK_POPOVER_POLL_MS);
        }
        true
    }

    fn launch_control_panel_page(&mut self, page: &'static [u8], source: LaunchSource) -> bool {
        self.note_recent_app(AppId::Settings);
        let trace = self.next_launch_trace(source);
        let request = sun_exec::LaunchRequest {
            trace,
            source,
            command: b"settings",
            args: &[b"--page", page],
            require_display: true,
        };
        sun_exec::launch(request).is_ok()
    }

    fn open_network_settings(&mut self) -> bool {
        self.show_network_popover = false;
        self.network_settings_focused = false;
        self.launch_control_panel_page(b"network", LaunchSource::Shell)
    }

    fn toggle_sound_popover(&mut self) -> bool {
        self.show_calendar_popover = false;
        self.show_notif_panel = false;
        self.show_logout_confirm = false;
        self.show_datetime_tooltip = false;
        self.show_network_popover = false;
        self.network_settings_focused = false;
        self.sound_settings_focused = false;
        self.show_sound_popover = !self.show_sound_popover;
        if self.show_sound_popover {
            self.next_audio_poll_ms = 0;
            let _ = self.refresh_audio_state();
            self.next_audio_poll_ms = monotonic_millis().saturating_add(AUDIO_POPOVER_POLL_MS);
        }
        true
    }

    fn open_sound_settings(&mut self) -> bool {
        self.show_sound_popover = false;
        self.sound_settings_focused = false;
        self.launch_control_panel_page(b"sound", LaunchSource::Shell)
    }

    fn handle_sound_slider(&mut self, event: Event) -> bool {
        if !self.audio.available() {
            return false;
        }
        let was_dragging = self.sound_slider.dragging;
        if !self.sound_slider.update(event) {
            return false;
        }
        let value = self.sound_slider.value as u8;
        let now = monotonic_millis();
        let changed = self.last_sound_volume_sent != Some(value);
        let due = changed
            && (!self.sound_slider.dragging || now.saturating_sub(self.last_sound_drag_ms) >= 30);
        if due {
            if AudioClient::new().set_volume(value).is_ok() {
                self.last_sound_volume_sent = Some(value);
                self.last_sound_drag_ms = now;
                if let Some(snap) = self.audio.snapshot.as_mut() {
                    snap.volume = value;
                }
                self.audio.icon =
                    sunlight_audio::volume_icon(value, self.audio.muted(), self.audio.available());
            }
        }
        let drag_finished = was_dragging && !self.sound_slider.dragging;
        if drag_finished || (changed && !self.sound_slider.dragging) {
            if self.audio.available() && !self.audio.muted() && value > 0 {
                let _ = AudioClient::new().play_volume_preview();
            }
        }
        true
    }

    fn network_popover_keyboard_toggle(&mut self) -> bool {
        if !self.show_network_popover || self.top_panel_focus != Some(TOP_ITEM_NETWORK) {
            return false;
        }
        self.network_settings_focused = !self.network_settings_focused;
        true
    }

    fn sound_popover_keyboard_toggle(&mut self) -> bool {
        if !self.show_sound_popover || self.top_panel_focus != Some(TOP_ITEM_SOUND) {
            return false;
        }
        self.sound_settings_focused = !self.sound_settings_focused;
        true
    }

    fn activate_top_panel_item(&mut self, item: usize, secondary: bool) -> bool {
        self.top_panel_focus = Some(item);
        if item != TOP_ITEM_BRAND {
            self.show_system_menu = false;
            self.system_menu_hover = None;
        }
        match item {
            TOP_ITEM_BRAND => self.toggle_system_menu_from_panel(),
            idx if (TOP_ITEM_WS_FIRST..TOP_ITEM_WS_FIRST + WS_INDICATOR_COUNT).contains(&idx) => {
                self.show_calendar_popover = false;
                self.show_network_popover = false;
                self.network_settings_focused = false;
                self.show_sound_popover = false;
                self.sound_settings_focused = false;
                self.show_notif_panel = false;
                self.show_logout_confirm = false;
                self.switch_workspace((idx - TOP_ITEM_WS_FIRST + 1) as u8)
            }
            TOP_ITEM_DATETIME => {
                self.show_datetime_tooltip = false;
                self.show_network_popover = false;
                self.network_settings_focused = false;
                self.show_sound_popover = false;
                self.sound_settings_focused = false;
                self.show_notif_panel = false;
                self.show_logout_confirm = false;
                self.show_calendar_popover = !self.show_calendar_popover;
                if self.show_calendar_popover {
                    self.reset_calendar_view_to_today();
                }
                true
            }
            TOP_ITEM_NETWORK => self.toggle_network_popover(),
            TOP_ITEM_SOUND => self.toggle_sound_popover(),
            TOP_ITEM_NOTIFICATIONS => {
                self.show_calendar_popover = false;
                self.show_network_popover = false;
                self.network_settings_focused = false;
                self.show_sound_popover = false;
                self.sound_settings_focused = false;
                self.show_logout_confirm = false;
                if secondary {
                    let next = !notification_dnd_enabled();
                    let _ = notification_set_dnd(next);
                    true
                } else {
                    self.show_notif_panel = !self.show_notif_panel;
                    true
                }
            }
            TOP_ITEM_LOGOUT => {
                self.show_calendar_popover = false;
                self.show_network_popover = false;
                self.network_settings_focused = false;
                self.show_notif_panel = false;
                self.show_logout_confirm = true;
                true
            }
            _ => false,
        }
    }

    fn detect_top_panel_presentation(&self, windows: &[WindowSnapshot]) -> PanelPresentation {
        if windows
            .iter()
            .any(|window| window.drives_integrated_panel(self.current_workspace))
        {
            PanelPresentation::MaximizedIntegrated
        } else {
            PanelPresentation::Floating
        }
    }

    fn refresh_window_snapshots(&mut self) -> Option<()> {
        self.window_snapshots.clear();
        let mut idx = 0u64;
        loop {
            if self.window_snapshots.len() >= MAX_WINDOW_SNAPSHOTS {
                self.events_dropped = self.events_dropped.saturating_add(1);
                break;
            }
            let reply = match ipc_call_timeout(
                self.display_ep,
                IpcMsg::with_label(SgpMsg::LIST_WINDOWS).word(0, idx),
                WINDOW_SNAPSHOT_IPC_TIMEOUT_MS,
            ) {
                Ok(reply) => reply,
                Err(_) => {
                    self.ipc_timeouts = self.ipc_timeouts.saturating_add(1);
                    return None;
                }
            };
            if reply.label != SgpMsg::REPLY {
                return None;
            }
            if reply.words[0] == 0 {
                break;
            }
            let metadata = reply.words[3];
            // The display server packs the active workspace id into bits 16..23
            // of words[3]. Mirror it so the shell's indicator + taskbar filter
            // follow both Super+1..4 (handled in the compositor) and the
            // clickable indicator (which sends SET_WORKSPACE).
            let active_ws = ((metadata & SgpMsg::LIST_ACTIVE_WORKSPACE_MASK)
                >> SgpMsg::LIST_ACTIVE_WORKSPACE_SHIFT) as u8;
            if (1..=4).contains(&active_ws) {
                self.current_workspace = active_ws;
            }
            let mut title = [0u8; 16];
            for i in 0..8usize {
                title[i] = ((reply.words[6] >> (i * 8)) & 0xFF) as u8;
                title[8 + i] = ((reply.words[7] >> (i * 8)) & 0xFF) as u8;
            }
            self.window_snapshots.push(WindowSnapshot {
                id: reply.words[0],
                owner_pid: reply.words[1],
                state: ShellWindowState::from_raw(reply.words[2]),
                window_type: ShellWindowType::from_raw(metadata & 0xFF),
                workspace_id: (metadata & SgpMsg::LIST_WINDOW_WORKSPACE_MASK)
                    >> SgpMsg::LIST_WINDOW_WORKSPACE_SHIFT,
                hidden: metadata & SgpMsg::LIST_WINDOW_HIDDEN != 0,
                rolled_up: metadata & SgpMsg::LIST_WINDOW_ROLLED_UP != 0,
                title,
            });
            idx = idx.saturating_add(1);
        }
        Some(())
    }

    fn note_event_progress(&mut self, event: Event) {
        self.event_loop_iterations = self.event_loop_iterations.saturating_add(1);
        self.last_successful_event_ms = monotonic_millis();
        match event {
            Event::Tick => self.tick_events = self.tick_events.saturating_add(1),
            Event::Click { .. }
            | Event::MouseDown { .. }
            | Event::MouseUp { .. }
            | Event::MouseMove { .. }
            | Event::Key(_)
            | Event::KeyPress { .. }
            | Event::FocusChanged { .. } => self.input_events = self.input_events.saturating_add(1),
            _ => self.other_events = self.other_events.saturating_add(1),
        }
    }

    fn log_diagnostics_if_due(&mut self, now: u64) {
        if now < self.next_diagnostic_ms {
            return;
        }
        self.next_diagnostic_ms = now.saturating_add(SHELL_DIAGNOSTIC_INTERVAL_MS);

        let heap = libc::alloc::heap_stats();
        debug_log("[VORTEX][diag] iter=");
        debug_log_u64(self.event_loop_iterations);
        debug_log(" last_ms=");
        debug_log_u64(self.last_successful_event_ms);
        debug_log(" event(in/tick/other/drop)=");
        debug_log_u64(self.input_events);
        debug_log("/");
        debug_log_u64(self.tick_events);
        debug_log("/");
        debug_log_u64(self.other_events);
        debug_log("/");
        debug_log_u64(self.events_dropped);
        debug_log(" ipc_timeout=");
        debug_log_u64(self.ipc_timeouts);
        debug_log(" route(poll/available/dequeued/local/interleaved)=");
        debug_log_u64(self.last_display_polls);
        debug_log("/");
        debug_log_u64(self.last_events_available);
        debug_log("/");
        debug_log_u64(self.last_events_dequeued);
        debug_log("/");
        debug_log_u64(self.last_local_ticks);
        debug_log("/");
        debug_log_u64(self.last_interleaved_polls);
        debug_log(" heap(cap/backing/request/free/largest)=");
        debug_log_u64(heap.heap_capacity as u64);
        debug_log("/");
        debug_log_u64(heap.allocated_backing_bytes as u64);
        debug_log("/");
        debug_log_u64(heap.requested_user_bytes as u64);
        debug_log("/");
        debug_log_u64(heap.free_bytes as u64);
        debug_log("/");
        debug_log_u64(heap.largest_free_block as u64);
        debug_log(" heap(a/f/r/fail/live/high/blocks)=");
        debug_log_u64(heap.allocation_count);
        debug_log("/");
        debug_log_u64(heap.free_count);
        debug_log("/");
        debug_log_u64(heap.realloc_count);
        debug_log("/");
        debug_log_u64(heap.failed_allocation_count);
        debug_log("/");
        debug_log_u64(heap.live_allocation_count);
        debug_log("/");
        debug_log_u64(heap.high_water_allocated_bytes as u64);
        debug_log("/");
        debug_log_u64(heap.free_list_block_count as u64);
        debug_log(" state(win/bg/timer/watch/fd/shm)=");
        debug_log_u64(self.window_snapshots.len() as u64);
        debug_log("/");
        debug_log_u64(
            self.apps
                .iter()
                .filter(|app| {
                    matches!(
                        app.state,
                        AppLaunchState::Launching
                            | AppLaunchState::Running
                            | AppLaunchState::Minimized
                            | AppLaunchState::Closing
                    )
                })
                .count() as u64,
        );
        debug_log("/0/0/0/");
        debug_log_u64(1 + u64::from(unsafe { KV_CAP_CACHE } != CapabilityToken::INVALID));
        debug_log("\n");
    }

    #[cfg(feature = "stress")]
    fn run_stress_cycle(&mut self) {
        const STRESS_CYCLES_PER_TICK: usize = 64;
        const STRESS_TEMP_ENTRIES: usize = 24;
        // Fill the bounded MRU vector before the measurement.  The workload
        // below then exercises only transient allocation/reallocation paths,
        // rather than reporting its intentional one-time MRU growth as a leak.
        for app_id in DOCK_PINNED {
            self.note_recent_app(app_id);
        }
        let baseline = libc::alloc::heap_stats();

        for _ in 0..STRESS_CYCLES_PER_TICK {
            let mut temporary = Vec::with_capacity(STRESS_TEMP_ENTRIES);
            let mut transient_windows = Vec::with_capacity(STRESS_TEMP_ENTRIES);
            let mut calendar_events = Vec::with_capacity(STRESS_TEMP_ENTRIES);
            let mut notifications = Vec::with_capacity(NOTIF_CENTER_RECENT_LIMIT);
            let mut process_snapshot = Vec::with_capacity(STRESS_TEMP_ENTRIES);
            let mut timers = Vec::with_capacity(STRESS_TEMP_ENTRIES);

            for index in 0..STRESS_TEMP_ENTRIES {
                let mut text = String::with_capacity(192 + index * 7);
                text.push_str("vortex-stress-temporary-state-");
                append_u64(&mut text, self.stress_cycles);
                text.push('-');
                append_u64(&mut text, index as u64);
                temporary.push(text);

                transient_windows.push(RunningAppEntry {
                    win_id: self
                        .stress_cycles
                        .saturating_mul(100)
                        .saturating_add(index as u64),
                    pid: index as u64,
                    display_name: temporary[index].clone(),
                    cell_w: 0,
                    minimized: index % 2 == 0,
                    icon_hint: String::new(),
                    icon: None,
                    last_click_at: 0,
                });
                calendar_events.push(CalendarMiniEvent {
                    title: temporary[index].clone(),
                    time: String::from("12:00"),
                });
                notifications.push(temporary[index].clone());
                process_snapshot.push(temporary[index].clone());
                timers.push(
                    self.stress_cycles
                        .saturating_add(index as u64)
                        .saturating_mul(10),
                );
            }

            for entry in &mut transient_windows {
                entry.refresh_cell_width();
                entry.minimized = !entry.minimized;
            }
            let mut dispatched = 0usize;
            for event_kind in 0..STRESS_TEMP_ENTRIES {
                dispatched = dispatched.saturating_add(match event_kind % 4 {
                    0 => transient_windows.len(),
                    1 => calendar_events.len(),
                    2 => notifications.len(),
                    _ => timers.len(),
                });
            }
            if dispatched == 0 {
                self.events_dropped = self.events_dropped.saturating_add(1);
            }

            // Replacement/expiration paths: vectors drop their contained
            // Strings before the next synthetic lifecycle cycle.
            transient_windows.clear();
            calendar_events.clear();
            notifications.truncate(NOTIF_CENTER_RECENT_LIMIT / 2);
            notifications.clear();
            process_snapshot.clear();
            timers.clear();
            temporary.clear();

            self.note_recent_app(DOCK_PINNED[(self.stress_cycles as usize) % DOCK_PINNED_COUNT]);
            self.stress_cycles = self.stress_cycles.saturating_add(1);
        }
        let recovered = libc::alloc::heap_stats();
        if recovered.requested_user_bytes != baseline.requested_user_bytes
            || recovered.live_allocation_count != baseline.live_allocation_count
            || recovered.allocated_backing_bytes != baseline.allocated_backing_bytes
        {
            self.stress_recovery_failures = self.stress_recovery_failures.saturating_add(1);
            debug_log("[VORTEX][stress] transient allocation recovery mismatch\n");
        }
        if self.stress_cycles % (STRESS_CYCLES_PER_TICK as u64 * 4) == 0 {
            debug_log("[VORTEX][stress] completed cycles=");
            debug_log_u64(self.stress_cycles);
            debug_log(" recovery_failures=");
            debug_log_u64(self.stress_recovery_failures);
            debug_log("\n");
        }
    }

    fn sync_app_registry(&mut self, now: u64, force: bool) -> bool {
        if !force && now < self.next_app_poll_ms {
            return false;
        }
        self.next_app_poll_ms = now.saturating_add(APP_STATE_POLL_MS);

        let prev_ws = self.current_workspace;
        let Some(()) = self.refresh_window_snapshots() else {
            return false;
        };
        let mut windows = core::mem::take(&mut self.window_snapshots);
        let prev_top_panel_presentation = self.top_panel_presentation;
        self.top_panel_presentation = self.detect_top_panel_presentation(&windows);
        if self.top_panel_presentation != prev_top_panel_presentation {
            debug_log("[VORTEX] top_panel mode=");
            debug_log(if self.top_panel_presentation.integrated() {
                "maximized-integrated"
            } else {
                "floating"
            });
            debug_log(" workspace=");
            debug_log_u32(self.current_workspace as u32);
            debug_log("\n");
        }

        // A workspace switch (via Super+1..4 in the compositor) changes no app
        // state, so it wouldn't otherwise mark dirty — but the indicator + taskbar
        // filter must redraw to reflect the new active workspace.
        let mut dirty = self.current_workspace != prev_ws
            || self.top_panel_presentation != prev_top_panel_presentation;
        if self.workspace_switcher.is_open() {
            dirty |= self.workspace_switcher.remove_closed(&windows);
            dirty |= self.workspace_switcher.observe_summaries(
                workspace_switcher::build_workspace_summaries(&windows, &self.apps),
            );
        }

        // The single source of truth for dock-pin / Start-Menu running
        // indicators is `RunningAppRegistry` (see `sunlight-shell-appstate`).
        // We feed it the full per-workspace LIST_WINDOWS set (no workspace
        // filtering — indicators stay visible across workspace switches per
        // spec) and `process_is_alive`. The current display/process
        // inventories do not expose trusted manifest identity for a
        // terminal-launched app, so the registry intentionally declines to
        // claim those windows instead of guessing from executable paths,
        // labels, titles, or icons.
        let mut appstate_wins: Vec<AppStateWindow> = Vec::with_capacity(windows.len());
        for win in windows.iter() {
            appstate_wins.push(AppStateWindow {
                id: win.id,
                owner_pid: win.owner_pid,
                process_generation: 0,
                generation: 0,
                minimized: win.is_minimized() || win.rolled_up,
                visible: !win.is_minimized() && !win.rolled_up && !win.hidden,
                normal: win.window_type == ShellWindowType::Normal,
            });
        }

        let telem_snapshot = self.telemetry.as_mut().map(|telemetry| {
            let _ = telemetry.poll();
            *telemetry.snapshot()
        });
        let telem_for_strip = telem_snapshot;

        // Capture the prev projection so we can emit the existing transition
        // logs ("app_launch_window_attached", "app_restore_minimized", ...).
        let mut prev_states = [AppLaunchState::NotRunning; APP_REGISTRY_LEN];
        let mut prev_windows = [None; APP_REGISTRY_LEN];
        let mut prev_pids = [None; APP_REGISTRY_LEN];
        for app in self.apps.iter() {
            let idx = app.app_id as usize;
            prev_states[idx] = app.state;
            prev_windows[idx] = app.main_window_id;
            prev_pids[idx] = app.pid;
        }

        let reg_dirty =
            self.app_registry
                .reconcile(&appstate_wins, |pid| process_is_alive(pid), |_| None, now);
        if reg_dirty {
            dirty = true;
        }

        // Project the registry snapshots back into `apps[]` so the existing
        // dock / Start Menu view code paths keep working off `DockAppState`.
        for app in self.apps.iter_mut() {
            let app_id = app.app_id;
            let idx = app_id as usize;
            let snap = self.app_registry.snapshot(Self::to_app_state_id(app_id));
            let new_state = Self::from_app_run_state(snap.state);

            if app.state != new_state {
                // Preserve the existing transition-log UX (matches the prior
                // inline state-machine's diagnostic lines byte-for-byte where
                // possible; window attach / minimize-restore / awaiting-exit).
                if prev_states[idx] == AppLaunchState::Launching
                    && matches!(
                        new_state,
                        AppLaunchState::Running | AppLaunchState::Minimized
                    )
                {
                    debug_log("[VORTEX] app_launch_window_attached(");
                    debug_log(app.display_name);
                    if let Some(wid) = snap.main_window_id {
                        debug_log(", ");
                        debug_log_u32(wid as u32);
                    }
                    debug_log(")\n");
                    Self::log_launch_trace(
                        LaunchTrace::new(
                            app.last_launch_id,
                            app.last_launch_source,
                            app.last_launch_started_at,
                        ),
                        app.app_id,
                        "dock_state_running",
                        snap.main_pid,
                        now,
                    );
                } else if prev_states[idx] == AppLaunchState::Minimized
                    && new_state == AppLaunchState::Running
                {
                    debug_log("[VORTEX] app_restore_minimized(");
                    debug_log(app.display_name);
                    debug_log(")\n");
                } else if new_state == AppLaunchState::Closing
                    && prev_states[idx] != AppLaunchState::Closing
                {
                    debug_log("[VORTEX] app_closing_awaiting_exit(");
                    debug_log(app.display_name);
                    debug_log(")\n");
                } else if new_state == AppLaunchState::NotRunning
                    && prev_states[idx] != AppLaunchState::NotRunning
                {
                    if matches!(
                        prev_states[idx],
                        AppLaunchState::Running
                            | AppLaunchState::Minimized
                            | AppLaunchState::Closing
                    ) {
                        debug_log("[VORTEX] app_window_closed(");
                        debug_log(app.display_name);
                        debug_log(")\n");
                    }
                }
                app.state = new_state;
                dirty = true;
            }
            if app.main_window_id != snap.main_window_id {
                app.main_window_id = snap.main_window_id;
                dirty = true;
            }
            if app.pid != snap.main_pid {
                app.pid = snap.main_pid;
                dirty = true;
            }
            if app.last_launch_started_at != snap.last_launch_started_at {
                app.last_launch_started_at = snap.last_launch_started_at;
            }
            let err_str = snap.launch_error_str();
            if app.error_str() != err_str {
                if err_str.is_empty() {
                    app.clear_error();
                } else {
                    app.set_error(err_str);
                }
                dirty = true;
            }
        }

        if ENABLE_RUNNING_TASKBAR {
            if self.sync_running_apps(&windows, telem_for_strip.as_ref()) {
                dirty = true;
            }
        }

        // Keep Workspace Switcher cards live while open (counts/icons update as
        // windows appear and disappear). No polling timer of its own — driven
        // by the existing app-state refresh cadence.
        if self.workspace_switcher.is_open() {
            let summaries = workspace_switcher::build_workspace_summaries(&windows, &self.apps);
            if self.workspace_switcher.observe_summaries(summaries) {
                dirty = true;
            }
        }

        windows.clear();
        self.window_snapshots = windows;

        dirty
    }

    fn sync_running_apps(
        &mut self,
        windows: &[WindowSnapshot],
        telem: Option<&SystemSnapshot>,
    ) -> bool {
        let mut dirty = false;
        let mut seen = [0u64; MAX_RUNNING_TRACKED];
        let mut seen_len = 0usize;

        for window in windows {
            if window.hidden
                || window.workspace_id != self.current_workspace as u64
                || matches!(
                    window.window_type,
                    ShellWindowType::Desktop | ShellWindowType::Widget
                )
            {
                continue;
            }
            if self.app_pid_has_dock_icon(window.owner_pid) {
                continue;
            }

            if seen_len < seen.len() {
                seen[seen_len] = window.id;
                seen_len += 1;
            }
            let minimized = window.is_minimized() || window.rolled_up;
            let mut name_buf = [0u8; RUNNING_NAME_BUF];
            let display_name = self.running_display_name(window, telem, &mut name_buf);
            let proc_name = Self::process_name_hint(window, telem);

            if let Some(entry) = self
                .running_apps
                .iter_mut()
                .find(|entry| entry.win_id == window.id)
            {
                let pid_changed = entry.pid != window.owner_pid;
                if pid_changed {
                    entry.pid = window.owner_pid;
                    dirty = true;
                }
                if entry.minimized != minimized {
                    entry.minimized = minimized;
                    dirty = true;
                }
                if entry.display_name.as_str() != display_name {
                    entry.display_name.clear();
                    entry.display_name.push_str(display_name);
                    dirty = true;
                }
                let next_icon_hint =
                    build_icon_resolution_key(proc_name, entry.display_name.as_str());
                if pid_changed || entry.icon_hint != next_icon_hint || entry.icon.is_none() {
                    entry.icon_hint = next_icon_hint;
                    entry.icon = resolve_running_icon(
                        proc_name,
                        entry.display_name.as_str(),
                        &self.icon_overrides,
                    );
                }
                continue;
            }

            if self.running_apps.len() >= MAX_RUNNING_TRACKED {
                continue;
            }

            let mut entry = RunningAppEntry {
                win_id: window.id,
                pid: window.owner_pid,
                display_name: String::from(display_name),
                cell_w: 0,
                minimized,
                icon_hint: build_icon_resolution_key(proc_name, display_name),
                icon: resolve_running_icon(proc_name, display_name, &self.icon_overrides),
                last_click_at: 0,
            };
            entry.refresh_cell_width();
            self.running_apps.push(entry);
            dirty = true;
        }

        let before = self.running_apps.len();
        self.running_apps.retain(|entry| {
            let mut i = 0usize;
            while i < seen_len {
                if seen[i] == entry.win_id {
                    return true;
                }
                i += 1;
            }
            false
        });
        if self.running_apps.len() != before {
            dirty = true;
        }

        if self
            .running_hover
            .map_or(false, |idx| idx >= self.running_apps.len())
        {
            self.running_hover = None;
        }
        dirty
    }

    fn launch_app(&mut self, app_id: AppId, now: u64, source: LaunchSource) -> bool {
        self.launch_app_with_args(app_id, now, source, &[])
    }

    /// The central launcher path with bounded argv support for applications
    /// that explicitly accept an initial document or URL.
    fn launch_app_with_args(
        &mut self,
        app_id: AppId,
        now: u64,
        source: LaunchSource,
        args: &[&[u8]],
    ) -> bool {
        let trace = self.next_launch_trace(source);
        Self::log_launch_trace(trace, app_id, "launch_request_received", None, now);

        {
            let app = self.app_mut(app_id);
            app.last_click_at = now;
            app.launch_attempts = app.launch_attempts.saturating_add(1);
            app.last_launch_id = trace.launch_id;
            app.last_launch_source = source;
        }

        let mut clear_stale_pid = false;
        let mut stale_pid_to_drop: Option<u64> = None;
        let duplicate_blocked = {
            let app = self.app(app_id);
            if Self::app_allows_multiple_instances(app_id) {
                false
            } else if let Some(pid) = app.pid {
                if process_is_alive(pid) {
                    true
                } else {
                    clear_stale_pid = true;
                    stale_pid_to_drop = Some(pid);
                    false
                }
            } else if matches!(
                app.state,
                AppLaunchState::Launching | AppLaunchState::Running | AppLaunchState::Minimized
            ) {
                true
            } else if app.state == AppLaunchState::Failed {
                app.pid.map(process_is_alive).unwrap_or(false)
            } else {
                false
            }
        };
        Self::log_launch_trace(trace, app_id, "duplicate_launch_check_done", None, now);
        if duplicate_blocked {
            let app = self.app_mut(app_id);
            app.duplicate_blocks = app.duplicate_blocks.saturating_add(1);
            debug_log("[VORTEX] app_launch_blocked_duplicate(");
            debug_log(app.display_name);
            debug_log(")\n");
            return false;
        }
        if clear_stale_pid {
            // Drop the stale pid both from the projection (`apps[]`) and from
            // the registry's pseudo-generation slot so the next reconcile
            // won't re-attribute the recycled numeric pid to this app.
            if let Some(pid) = stale_pid_to_drop {
                self.app_registry.note_process_died(pid);
            }
            let app = self.app_mut(app_id);
            app.pid = None;
            app.main_window_id = None;
            if matches!(
                app.state,
                AppLaunchState::Running
                    | AppLaunchState::Minimized
                    | AppLaunchState::Launching
                    | AppLaunchState::Closing
            ) {
                app.state = AppLaunchState::NotRunning;
                app.clear_error();
            }
        }

        let reg_launch_id = self
            .app_registry
            .note_launch_requested(Self::to_app_state_id(app_id), now);
        {
            let app = self.app_mut(app_id);
            // Mirror back from the registry so launch-trace logs that read
            // these fields during the next poll still have values available
            // before the next reconcile projects them. The registry is the
            // single state authority.
            app.state = AppLaunchState::Launching;
            app.main_window_id = None;
            app.last_launch_started_at = now;
            app.clear_error();
            Self::log_launch_trace(trace, app_id, "dock_state_launching", None, now);
        }
        let _ = reg_launch_id;

        Self::log_launch_trace(trace, app_id, "spawn_start", None, now);
        // Manual Welcome Center launches pass --manual so auto onboarding
        // completion policy is not confused with launcher relaunch.
        let welcome_manual: &[&[u8]] = &[b"--manual"];
        let effective_args: &[&[u8]] = if app_id == AppId::Welcome && args.is_empty() {
            welcome_manual
        } else {
            args
        };
        match sun_exec::launch(sun_exec::LaunchRequest {
            trace,
            source,
            command: Self::app_launch_command(app_id),
            args: effective_args,
            require_display: true,
        }) {
            Ok(result) => {
                Self::log_launch_trace(
                    trace,
                    app_id,
                    "spawn_returned",
                    Some(result.pid),
                    monotonic_millis(),
                );
                self.register_launch_trace(trace, result.pid, app_id);
                self.app_registry.note_spawn_succeeded(
                    Self::to_app_state_id(app_id),
                    result.pid,
                    reg_launch_id,
                );
                let app = self.app_mut(app_id);
                app.pid = Some(result.pid);
                Self::log_launch_trace(
                    trace,
                    app_id,
                    "process_created",
                    Some(result.pid),
                    monotonic_millis(),
                );
                debug_log("[VORTEX] app_launch_started(");
                debug_log(app.display_name);
                debug_log(", pid=");
                debug_log_u32(result.pid as u32);
                debug_log(")\n");
                true
            }
            Err(err) => {
                Self::log_launch_trace(trace, app_id, "spawn_failed", None, monotonic_millis());
                self.app_registry
                    .note_launch_failed(Self::to_app_state_id(app_id), launch_error_text(err));
                let app = self.app_mut(app_id);
                app.state = AppLaunchState::Failed;
                app.set_error(launch_error_text(err));
                debug_log("[VORTEX] app_launch_failed(");
                debug_log(app.display_name);
                debug_log(", error=");
                debug_log(launch_error_text(err));
                debug_log(")\n");
                let mut body = String::from("Could not start ");
                body.push_str(Self::app_launch_path(app_id));
                body.push_str(": ");
                body.push_str(launch_error_text(err));
                let _ = show_notification(NotificationKind::Error, "Launch failed", &body, 30_000);
                false
            }
        }
    }

    fn activate_app_window(&mut self, app_id: AppId, now: u64) -> bool {
        let window_id = {
            let app = self.app(app_id);
            app.main_window_id
        };
        let Some(win_id) = window_id else {
            return false;
        };

        let reply = ipc_call_timeout(
            self.display_ep,
            IpcMsg::with_label(SgpMsg::ACTIVATE_WINDOW).word(0, win_id),
            DISPLAY_IPC_TIMEOUT_MS,
        );
        if reply.is_err() {
            return false;
        }

        let app = self.app_mut(app_id);
        if app.state == AppLaunchState::Minimized {
            debug_log("[VORTEX] app_restore_minimized(");
            debug_log(app.display_name);
            debug_log(", ");
            debug_log_u32(win_id as u32);
            debug_log(")\n");
        } else {
            debug_log("[VORTEX] app_focus_existing(");
            debug_log(app.display_name);
            debug_log(", ");
            debug_log_u32(win_id as u32);
            debug_log(")\n");
        }
        app.state = AppLaunchState::Running;
        app.last_click_at = now;
        true
    }

    fn activate_running_window(&mut self, win_id: u64, now: u64) -> bool {
        let reply = ipc_call_timeout(
            self.display_ep,
            IpcMsg::with_label(SgpMsg::ACTIVATE_WINDOW).word(0, win_id),
            DISPLAY_IPC_TIMEOUT_MS,
        );
        if reply.is_err() {
            return false;
        }

        if let Some(entry) = self
            .running_apps
            .iter_mut()
            .find(|entry| entry.win_id == win_id)
        {
            entry.minimized = false;
            entry.last_click_at = now;
        }
        true
    }

    fn handle_app_click(&mut self, app_id: AppId, now: u64, source: LaunchSource) -> bool {
        self.sync_app_registry(now, true);
        self.log_app_click(app_id);
        let state = self.app(app_id).state;
        if Self::app_allows_multiple_instances(app_id) {
            return self.launch_app(app_id, now, source);
        }
        match state {
            AppLaunchState::NotRunning | AppLaunchState::Failed | AppLaunchState::Closing => {
                self.launch_app(app_id, now, source)
            }
            AppLaunchState::Launching => {
                let app = self.app_mut(app_id);
                app.duplicate_blocks = app.duplicate_blocks.saturating_add(1);
                debug_log("[VORTEX] app_launch_blocked_duplicate(");
                debug_log(app.display_name);
                debug_log(")\n");
                false
            }
            AppLaunchState::Running | AppLaunchState::Minimized => {
                self.activate_app_window(app_id, now)
            }
        }
    }

    /// Shared entry for every user-facing app open (Start Menu tile, dock pin,
    /// desktop shortcut, context menu). Keeps launch/focus/duplicate policy
    /// and the Recent list identical regardless of which chrome icon was used.
    ///
    /// `source` is only for launch-trace tags (`dock` / `shell` / `shortcut`);
    /// it does not change the spawn path or argv.
    fn open_app_from_ui(&mut self, app_id: AppId, now: u64, source: LaunchSource) -> bool {
        self.note_recent_app(app_id);
        self.handle_app_click(app_id, now, source)
    }

    fn toggle_sidebar(&mut self, now: u64) -> bool {
        if self.sidebar.is_open() {
            return self.sidebar.close();
        }
        self.start_menu.close();
        let _ = self.workspace_switcher.close();
        let _ = self.search_palette.close();
        self.show_system_menu = false;
        self.system_menu_hover = None;
        self.show_calendar_popover = false;
        self.show_network_popover = false;
        self.network_settings_focused = false;
        self.show_notif_panel = false;
        self.show_datetime_tooltip = false;
        self.sidebar.open();
        self.next_sidebar_telemetry_retry_ms = now;
        // Sample immediately so the first paint is not stuck on
        // "Telemetry unavailable" until the next Event::Tick.
        let _ = self.refresh_sidebar_telemetry(now);
        true
    }

    /// Toggle the compact Workspace Switcher from the bottom-left Overview button.
    fn toggle_workspace_switcher(&mut self) -> bool {
        if self.workspace_switcher.is_open() {
            return self.workspace_switcher.close();
        }
        self.start_menu.close();
        let _ = self.sidebar.close();
        let _ = self.search_palette.close();
        self.show_system_menu = false;
        self.system_menu_hover = None;
        self.show_calendar_popover = false;
        self.show_network_popover = false;
        self.network_settings_focused = false;
        self.show_notif_panel = false;
        self.show_datetime_tooltip = false;
        self.context_menu = None;
        self.refresh_workspace_switcher_cards();
        self.workspace_switcher.open(self.current_workspace);
        self.workspace_switcher
            .capture(self.display_ep, &self.window_snapshots, &self.apps);
        true
    }

    /// Shared desktop action for the shelf button and forwarded shortcuts.
    ///
    /// This is deliberately open/focus rather than a toggle: a second trigger
    /// must never make the active launcher disappear or create another palette.
    fn open_search_palette(&mut self) -> bool {
        if !self.search_palette.is_open() {
            self.start_menu.close();
            let _ = self.sidebar.close();
            let _ = self.workspace_switcher.close();
            self.show_system_menu = false;
            self.system_menu_hover = None;
            self.show_calendar_popover = false;
            self.show_network_popover = false;
            self.network_settings_focused = false;
            self.show_notif_panel = false;
            self.show_datetime_tooltip = false;
            self.context_menu = None;
        }
        // Preserve the query while restoring the existing field's active
        // state, cursor, and result selection policy.
        self.search_palette.open();
        true
    }

    fn apply_search_palette_action(
        &mut self,
        action: search_palette::SearchPaletteAction,
        now: u64,
    ) -> bool {
        use search_palette::SearchPaletteAction;
        match action {
            SearchPaletteAction::None => false,
            SearchPaletteAction::Close => self.search_palette.close(),
            SearchPaletteAction::Launch(app_id) => {
                let _ = self.search_palette.close();
                self.open_app_from_ui(app_id, now, LaunchSource::Shell)
            }
            SearchPaletteAction::LaunchPreferences(page) => {
                let _ = self.search_palette.close();
                if page == "root" || page.is_empty() {
                    let _ = self.open_app_from_ui(AppId::Settings, now, LaunchSource::Shell);
                } else {
                    let _ = self.launch_control_panel_page(page.as_bytes(), LaunchSource::Shell);
                }
                true
            }
        }
    }

    /// Rebuild the four workspace card summaries from the latest window list.
    fn refresh_workspace_switcher_cards(&mut self) -> bool {
        // Always take a fresh LIST_WINDOWS snapshot so open reflects current
        // ownership; closed windows must not linger as stale icons/counts.
        let _ = self.refresh_window_snapshots();
        let summaries =
            workspace_switcher::build_workspace_summaries(&self.window_snapshots, &self.apps);
        self.workspace_switcher.observe_summaries(summaries)
    }

    fn apply_workspace_switcher_action(
        &mut self,
        action: workspace_switcher::WorkspaceSwitcherAction,
    ) -> bool {
        use workspace_switcher::WorkspaceSwitcherAction;
        match action {
            WorkspaceSwitcherAction::None => false,
            WorkspaceSwitcherAction::Close => self.workspace_switcher.close(),
            WorkspaceSwitcherAction::ActivateWindow(id) => {
                let reply = ipc_call_timeout(
                    self.display_ep,
                    IpcMsg::with_label(SgpMsg::ACTIVATE_WINDOW)
                        .word(0, id)
                        .word(1, SgpMsg::ACTIVATE_FROM_OVERVIEW),
                    DISPLAY_IPC_TIMEOUT_MS,
                );
                if reply.is_ok_and(|reply| reply.label == SgpMsg::REPLY && reply.words[0] == 1) {
                    let _ = self.workspace_switcher.close();
                    let _ = self.sync_app_registry(monotonic_millis(), true);
                } else {
                    self.workspace_switcher.set_status("Window unavailable");
                }
                true
            }
        }
    }

    /// Resolve bounded icon images for the four switcher cards (no unbounded cache).
    fn workspace_switcher_icon_images(&self) -> [[Option<IconImage>; 3]; 4] {
        use workspace_switcher::WorkspaceAppIcon;
        let mut out = [[None; 3]; 4];
        for (ci, summary) in self.workspace_switcher.cards().iter().enumerate() {
            for si in 0..summary.icon_len as usize {
                if si >= 3 {
                    break;
                }
                out[ci][si] = match summary.icons[si] {
                    Some(WorkspaceAppIcon::App(app_id)) => self.icon_tga_for_app(app_id),
                    Some(WorkspaceAppIcon::Generic) | None => {
                        IconImage::parse(ICON_GENERIC_APP_SVG).ok()
                    }
                };
            }
        }
        out
    }

    fn icon_tga_for_app(&self, app_id: AppId) -> Option<IconImage> {
        if let Some(img) = self.dock_theme.icon_for_app(app_id) {
            return Some(img);
        }
        Self::static_icon_for_app(app_id)
    }

    fn static_icon_for_app(app_id: AppId) -> Option<IconImage> {
        let bytes: Option<&[u8]> = match app_id {
            AppId::Terminal | AppId::Chronos => Some(ICON_TERMINAL_SVG),
            AppId::Calculator => Some(ICON_CALC_SVG),
            AppId::Files => Some(ICON_FILES_SVG),
            AppId::Settings => Some(ICON_SETTINGS_SVG),
            AppId::Tasks => Some(ICON_TASKS_SVG),
            AppId::Bench => Some(ICON_BENCH_SVG),
            AppId::TextEditor => Some(ICON_TEXT_EDITOR_SVG),
            AppId::Writer => Some(ICON_WRITER_SVG),
            AppId::Calendar => Some(ICON_CALENDAR_SVG),
            AppId::Clock => Some(ICON_CLOCK_SVG),
            AppId::Devices => Some(ICON_DEVICES_SVG),
            AppId::RappidRabbit => Some(ICON_RABBIT_SVG),
            AppId::ApiLab => Some(ICON_API_LAB_SVG),
            AppId::Mines => Some(ICON_GENERIC_APP_SVG),
            AppId::DosNavigator => Some(include_bytes!(
                "../../../DosNavigator.sunapp/Resources/icon.svg"
            )),
            AppId::Btop => Some(include_bytes!("../../../Btop.sunapp/Resources/icon.svg")),
            AppId::Git => Some(include_bytes!("../../../Git.sunapp/Resources/icon.svg")),
            AppId::SiliconEchoes => Some(ICON_SILICON_ECHOES_SVG),
            AppId::Empires => Some(ICON_EMPIRES_SVG),
            AppId::Welcome => Some(ICON_GENERIC_APP_SVG),
            AppId::WiseOwl => Some(ICON_GENERIC_APP_SVG),
            AppId::MelodyMina => Some(ICON_MELODY_MINA_SVG),
            AppId::VoiceRecorder => Some(ICON_VOICE_RECORDER_SVG),
            AppId::DocumentViewer => Some(ICON_DOCUMENT_VIEWER_SVG),
        };
        bytes.and_then(|b| IconImage::parse(b).ok())
    }

    fn sidebar_telemetry_view(&self) -> Option<sidebar::SystemMonitorViewData> {
        let telemetry = self.telemetry.as_ref()?;
        let snapshot = telemetry.snapshot();
        if snapshot.sequence == 0 {
            return None;
        }
        sidebar::SystemMonitorViewData::from_values(
            snapshot.cpu_used_bp,
            snapshot.used_ram_kb,
            snapshot.total_ram_kb,
            snapshot.proc_count,
            snapshot.zram_orig_kb,
            snapshot.zram_comp_kb,
        )
    }

    fn refresh_sidebar_telemetry(&mut self, now: u64) -> bool {
        if !self.sidebar.is_open() {
            return false;
        }
        if self.telemetry.is_none() && now >= self.next_sidebar_telemetry_retry_ms {
            self.next_sidebar_telemetry_retry_ms = now.saturating_add(STATUS_POLL_MS);
            match Telemetry::init() {
                Ok(t) => {
                    debug_log("[VORTEX] telemetry mapped for sidebar\n");
                    self.telemetry = Some(t);
                }
                Err(reason) => {
                    debug_log("[VORTEX] sidebar telemetry init failed: ");
                    debug_log(reason);
                    debug_log("\n");
                }
            }
        }
        // Always poll while the Sidebar is open. Do not depend on
        // `sync_app_registry` having run first — that path can skip poll
        // when the window-list refresh fails or the app-state cadence has
        // not elapsed, which left the System Monitor card permanently on
        // "Telemetry unavailable".
        if let Some(telemetry) = self.telemetry.as_mut() {
            let _ = telemetry.poll();
        }
        self.sidebar
            .observe_telemetry(self.sidebar_telemetry_view())
    }

    fn open_sidebar_url(&mut self, url: &'static str, now: u64) -> bool {
        self.sidebar.close();
        self.sync_app_registry(now, true);
        self.note_recent_app(AppId::RappidRabbit);
        match self.app(AppId::RappidRabbit).state {
            AppLaunchState::Running | AppLaunchState::Minimized => {
                let focused = self.activate_app_window(AppId::RappidRabbit, now);
                if focused {
                    let _ = show_notification(
                        NotificationKind::Info,
                        "Rappid Rabbit is already open",
                        "URL handoff is available when launching a new browser window.",
                        3500,
                    );
                }
                focused
            }
            AppLaunchState::Launching => {
                let _ = show_notification(
                    NotificationKind::Info,
                    "Rappid Rabbit is launching",
                    "Please try the article again once the browser is ready.",
                    3500,
                );
                false
            }
            AppLaunchState::NotRunning | AppLaunchState::Failed | AppLaunchState::Closing => self
                .launch_app_with_args(
                    AppId::RappidRabbit,
                    now,
                    LaunchSource::Shell,
                    &[url.as_bytes()],
                ),
        }
    }

    fn apply_sidebar_action(&mut self, action: sidebar::SidebarAction, now: u64) -> bool {
        match action {
            sidebar::SidebarAction::None | sidebar::SidebarAction::Close => true,
            sidebar::SidebarAction::OpenUrl(url) => self.open_sidebar_url(url, now),
        }
    }

    /// Record `app_id` as the most-recently-used app for the Start Menu's
    /// "Recent" section (session-only, not persisted — see
    /// `docs/GUI/START_MENU.md`).
    fn note_recent_app(&mut self, app_id: AppId) {
        self.recent_apps.retain(|id| *id != app_id);
        self.recent_apps.insert(0, app_id);
        self.recent_apps.truncate(MAX_RECENT_APPS);
    }

    /// Interpret what the Start Menu asked for. This is the *only* place
    /// that turns a Start Menu action into IPC/launch/power side effects —
    /// `start_menu.rs` itself stays UI-only.
    fn apply_start_menu_action(&mut self, action: start_menu::StartMenuAction, now: u64) {
        use start_menu::{PowerAction, StartMenuAction};
        match action {
            StartMenuAction::None | StartMenuAction::DismissedOutside => {}
            StartMenuAction::UserSettings => {
                let _ = self.launch_control_panel_page(b"users-groups", LaunchSource::Shell);
            }
            StartMenuAction::Launch(app_id) => {
                let _ = self.open_app_from_ui(app_id, now, LaunchSource::Shell);
            }
            StartMenuAction::Unavailable(name) => {
                let mut body = String::new();
                body.push_str(name);
                body.push_str(" isn't available yet.");
                show_notification(NotificationKind::Info, "Coming soon", &body, 3500);
            }
            StartMenuAction::Power(PowerAction::Lock) => {
                debug_log("[VORTEX] start menu: lock requested\n");
                if request_session_action(SessionAction::Lock) {
                    debug_log("[VORTEX] lock action accepted by sessiond\n");
                } else {
                    debug_log("[VORTEX] lock action failed\n");
                    show_notification(
                        NotificationKind::Warning,
                        "Lock",
                        "Session lock request failed.",
                        4000,
                    );
                }
            }
            StartMenuAction::Power(PowerAction::Sleep) => {
                show_notification(
                    NotificationKind::Info,
                    "Sleep",
                    "Sleep isn't supported on this hardware yet.",
                    3500,
                );
            }
            StartMenuAction::Power(PowerAction::Restart) => {
                debug_log("[VORTEX] start menu: reboot requested\n");
                libc::power::reboot();
            }
            StartMenuAction::Power(PowerAction::Shutdown) => {
                debug_log("[VORTEX] start menu: shutdown requested\n");
                libc::power::shutdown();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Drawing helpers
// ---------------------------------------------------------------------------

/// Draw a 16×16 pixel-art icon scaled 1:1 centred inside `cell`.
fn draw_icon16(canvas: &mut Canvas, cell: Rect, rows: &[u16; 16], color: Color) {
    let ox = cell.x + (cell.w as i32 - ICON16_W as i32) / 2;
    let oy = cell.y + (cell.h as i32 - 16i32) / 2;
    for (row_idx, &row_bits) in rows.iter().enumerate() {
        for col in 0..ICON16_W as usize {
            let bit = (row_bits >> (ICON16_W as usize - 1 - col)) & 1;
            if bit != 0 {
                canvas.put_pixel(ox + col as i32, oy + row_idx as i32, color);
            }
        }
    }
}

/// Draw a 16×16 pixel-art icon scaled up inside `cell`.
fn draw_icon16_scaled(canvas: &mut Canvas, cell: Rect, rows: &[u16; 16], color: Color, scale: u32) {
    let icon_w = ICON16_W * scale;
    let icon_h = 16 * scale;
    let ox = cell.x + (cell.w as i32 - icon_w as i32) / 2;
    let oy = cell.y + (cell.h as i32 - icon_h as i32) / 2;
    for (row_idx, &row_bits) in rows.iter().enumerate() {
        for col in 0..ICON16_W as usize {
            let bit = (row_bits >> (ICON16_W as usize - 1 - col)) & 1;
            if bit != 0 {
                canvas.fill_rect(
                    Rect::new(
                        ox + col as i32 * scale as i32,
                        oy + row_idx as i32 * scale as i32,
                        scale,
                        scale,
                    ),
                    color,
                );
            }
        }
    }
}

fn top_bar_rect(screen_w: u32, presentation: PanelPresentation) -> Rect {
    if presentation.integrated() {
        Rect::new(0, 0, screen_w, TOP_H)
    } else {
        Rect::new(
            TOP_PAD,
            TOP_Y,
            screen_w.saturating_sub((TOP_PAD * 2) as u32),
            TOP_H,
        )
    }
}

/// Dock / bottom cluster chrome using the reusable dock material.
fn draw_dock_surface(canvas: &mut Canvas, theme: &Theme, rect: Rect, radius: u32) {
    canvas.fill_material(
        rect,
        sunlight_ui::Material::for_role(sunlight_ui::SurfaceRole::Dock, theme).with_radius(radius),
    );
}

fn draw_top_panel_container(
    canvas: &mut Canvas,
    theme: &Theme,
    rect: Rect,
    presentation: PanelPresentation,
) {
    let radius = if presentation.integrated() { 0 } else { RADIUS };
    // High-opacity panel material (~94%) shared via sunlight-ui.
    let mut mat =
        sunlight_ui::Material::for_role(sunlight_ui::SurfaceRole::Panel, theme).with_radius(radius);
    if presentation.integrated() {
        mat.border = None;
        mat.radius = 0;
    }
    canvas.fill_material(rect, mat);
}

fn draw_top_panel_item_bg(
    canvas: &mut Canvas,
    rect: Rect,
    theme: &Theme,
    hovered: bool,
    focused: bool,
    selected: bool,
) {
    let mut fill = theme.panel;
    let mut border = theme.border;

    if selected {
        fill = theme.accent.darken(34);
        border = theme.accent;
    } else if hovered {
        fill = theme.panel_alt;
        border = theme.border.lighten(18);
    }

    if focused {
        fill = if selected {
            theme.accent.darken(28)
        } else {
            theme.accent.darken(78)
        };
        border = theme.accent_hover;
    }

    canvas.fill_rounded_rect(rect, TOP_ITEM_RADIUS, fill);
    canvas.stroke_rounded_rect(rect, TOP_ITEM_RADIUS, 1, border);
}

/// Draw a dock icon button cell. `highlight` draws it with the accent tint.
fn draw_icon_btn(
    canvas: &mut Canvas,
    cell: Rect,
    rows: &[u16; 16],
    theme: &Theme,
    highlight: bool,
    hover: bool,
) {
    if hover {
        canvas.fill_rounded_rect(cell, 5, theme.panel_alt);
    }
    let icon_color = if highlight {
        theme.accent
    } else if hover {
        theme.text
    } else {
        theme.text_dim
    };
    draw_icon16_scaled(canvas, cell, rows, icon_color, DOCK_ICON_SCALE);
}

fn draw_app_button(
    canvas: &mut Canvas,
    cell: Rect,
    theme: &Theme,
    dock: &DockTheme,
    rows: &[u16; 16],
    app: &DockAppState,
    hovered: bool,
    now: u64,
) {
    let pressed = now.saturating_sub(app.last_click_at) < APP_PRESS_MS;
    let pulse = ((now / 220) & 1) == 0;

    let mut fill = theme.panel;
    let mut border = theme.border;
    let mut icon_color = theme.text_dim;
    let mut bottom_marker = false;

    match app.state {
        AppLaunchState::NotRunning => {
            if hovered {
                fill = theme.accent.darken(78);
                border = theme.accent_hover.darken(24);
                icon_color = theme.text;
            }
        }
        AppLaunchState::Launching => {
            fill = if pulse {
                theme.accent.darken(56)
            } else {
                theme.panel
            };
            border = theme.accent;
            icon_color = if pulse {
                theme.accent_hover
            } else {
                theme.text
            };
        }
        AppLaunchState::Running => {
            fill = theme.accent.darken(68);
            border = theme.accent;
            icon_color = theme.text;
            if hovered {
                fill = theme.accent.darken(58);
            }
        }
        AppLaunchState::Minimized => {
            fill = theme.panel;
            border = theme.border;
            icon_color = theme.text;
            bottom_marker = true;
            if hovered {
                fill = theme.panel_alt;
            }
        }
        AppLaunchState::Closing => {
            fill = if pulse { theme.panel_alt } else { theme.panel };
            border = theme.border;
            icon_color = if pulse { theme.text_dim } else { theme.text };
            if hovered {
                fill = theme.accent.darken(78);
                border = theme.accent_hover.darken(24);
                icon_color = theme.text;
            }
        }
        AppLaunchState::Failed => {
            fill = theme.panel_alt;
            border = theme.warn;
            icon_color = theme.warn;
            if hovered {
                fill = theme.warn.darken(72);
            }
        }
    }

    if pressed {
        fill = theme.accent_hover.darken(35);
        border = theme.accent_hover;
        icon_color = theme.text;
    }

    canvas.fill_rounded_rect(cell, 5, fill);
    canvas.stroke_rounded_rect(cell, 5, 1, border);
    if bottom_marker {
        draw_taskbar_dot(canvas, cell, theme.accent);
    }

    if let Some(tga) = dock.icon_for_app(app.icon) {
        canvas.draw_icon(&tga, cell.inset(2));
    } else {
        draw_icon16(canvas, cell, rows, icon_color);
    }
}

/// Tint a white+alpha icon to the given color using its alpha mask.
/// Used for Material Symbols so they pick up orange accent at small panel size.
fn draw_icon_tinted_orange(canvas: &mut Canvas, img: &IconImage, dst: Rect, tint: Color) {
    canvas.draw_icon_tinted(img, dst, tint);
}

fn decode_runtime_icon(bytes: Vec<u8>) -> Option<RunningIcon> {
    let image = sunlight_ui::image::decode_svg(&bytes, 64, 64)
        .ok()
        .or_else(|| decode_simg(&bytes).ok())?;
    Some(RunningIcon::Runtime(alloc::sync::Arc::new(image)))
}

fn draw_generic_app_icon(canvas: &mut Canvas, rect: Rect, fill: Color, border: Color) {
    let body = rect.inset(2);
    canvas.fill_rounded_rect(body, 3, fill);
    canvas.stroke_rounded_rect(body, 3, 1, border);
    let title = Rect::new(body.x + 3, body.y + 3, body.w.saturating_sub(6), 4);
    canvas.fill_rect(title, border);
    let line_color = fill.darken(18);
    for i in 0..3i32 {
        let line_y = body.y + 10 + i * 4;
        canvas.fill_rect(
            Rect::new(body.x + 4, line_y, body.w.saturating_sub(8), 1),
            line_color,
        );
    }
}

fn draw_taskbar_dot(canvas: &mut Canvas, cell: Rect, color: Color) {
    let dot_w = RUNNING_MINIMIZED_DOT;
    let dot_x = cell.x + (cell.w as i32 - dot_w as i32) / 2;
    let dot_y = cell.bottom() - dot_w as i32 - 2;
    canvas.fill_rect(Rect::new(dot_x, dot_y, dot_w, dot_w), color);
}

fn draw_running_app_button(
    canvas: &mut Canvas,
    cell: Rect,
    theme: &Theme,
    entry: &RunningAppEntry,
    hovered: bool,
    now: u64,
) {
    let pressed = now.saturating_sub(entry.last_click_at) < APP_PRESS_MS;
    let mut fill;
    let mut border;
    let mut icon_color = theme.text;

    if entry.minimized {
        fill = theme.panel;
        border = theme.border;
    } else {
        fill = theme.accent.darken(68);
        border = theme.accent;
    }

    if hovered {
        fill = if entry.minimized {
            theme.panel_alt
        } else {
            theme.accent.darken(58)
        };
    }
    if pressed {
        fill = theme.accent_hover.darken(35);
        border = theme.accent_hover;
        icon_color = theme.text;
    }

    canvas.fill_rounded_rect(cell, 5, fill);
    canvas.stroke_rounded_rect(cell, 5, 1, border);
    // Marker invariant: active (non-minimized) entries get a full-width accent
    // bar along the bottom here; minimized entries instead get the accent dot,
    // drawn after the icon near the end of this function.
    if !entry.minimized {
        canvas.fill_rect(
            Rect::new(cell.x + 4, cell.bottom() - 3, cell.w.saturating_sub(8), 2),
            theme.accent,
        );
    }

    // Cells are icon-only; the full title is shown via the hover tooltip.
    let icon_rect = Rect::new(
        cell.x + (cell.w as i32 - RUNNING_ICON as i32) / 2,
        cell.y + (cell.h as i32 - RUNNING_ICON as i32) / 2,
        RUNNING_ICON,
        RUNNING_ICON,
    );
    match &entry.icon {
        Some(RunningIcon::Static(img)) => canvas.draw_icon(img, icon_rect),
        Some(RunningIcon::Runtime(image)) => canvas.draw_rgba_image(image, icon_rect),
        Some(RunningIcon::Missing) | None => {
            draw_generic_app_icon(canvas, icon_rect, icon_color.darken(72), border)
        }
    }

    if entry.minimized {
        draw_taskbar_dot(canvas, cell, theme.accent);
    }
}

// ---------------------------------------------------------------------------
// Status cluster: clock (tz), network (networkd), battery (placeholder), power
// ---------------------------------------------------------------------------

/// Query "tz" for full local time + service-derived ISO weekday.
/// Also fills a small tz id buffer from reply or fallback.
pub(crate) fn query_local_full(
    out_tz: &mut [u8; 48],
    out_tz_len: &mut usize,
) -> Option<(u16, u8, u8, u8, u8, u8, u8)> {
    static LOOKUP_FAILURE_LOGGED: AtomicBool = AtomicBool::new(false);
    static CALL_FAILURE_LOGGED: AtomicBool = AtomicBool::new(false);
    static REPLY_FAILURE_LOGGED: AtomicBool = AtomicBool::new(false);
    static DECODE_FAILURE_LOGGED: AtomicBool = AtomicBool::new(false);

    let Some(tz) = nameserver_lookup("tz") else {
        if !LOOKUP_FAILURE_LOGGED.swap(true, Ordering::Relaxed) {
            debug_log("[VORTEX][time] timezone_service lookup unavailable\n");
        }
        return None;
    };
    let Ok(reply) = ipc_call_timeout(
        tz,
        IpcMsg::with_label(TzMsg::GET_LOCAL_TIME),
        TIME_IPC_TIMEOUT_MS,
    ) else {
        if !CALL_FAILURE_LOGGED.swap(true, Ordering::Relaxed) {
            debug_log("[VORTEX][time] timezone_service call failed\n");
        }
        return None;
    };
    if reply.label != TzMsg::REPLY {
        if !REPLY_FAILURE_LOGGED.swap(true, Ordering::Relaxed) {
            debug_log(&alloc::format!(
                "[VORTEX][time] timezone_service unexpected reply label={:#x}\n",
                reply.label
            ));
        }
        return None;
    }
    let local = match sunlight_tz::decode_local_time(&reply.words) {
        Some(local) => local,
        None => {
            if !DECODE_FAILURE_LOGGED.swap(true, Ordering::Relaxed) {
                debug_log(&alloc::format!(
                    "[VORTEX][time] rejected local civil wire word0={:#x} weekday={}\n",
                    reply.words[0],
                    reply.words[4]
                ));
            }
            return None;
        }
    };

    // Try GET_ZONE for id (best effort, non fatal)
    *out_tz_len = 3;
    out_tz[..3].copy_from_slice(b"UTC");
    if let Ok(zr) = ipc_call_timeout(tz, IpcMsg::with_label(TzMsg::GET_ZONE), TIME_IPC_TIMEOUT_MS) {
        if zr.label == TzMsg::REPLY {
            // id packed starting word 2
            let mut tmp = [0u8; 48];
            let mut l = 0usize;
            for wi in 2..6 {
                let wd = zr.words[wi];
                for bi in 0..8 {
                    let b = (wd >> (bi * 8)) as u8;
                    if b == 0 {
                        break;
                    }
                    if l < 47 {
                        tmp[l] = b;
                        l += 1;
                    }
                }
            }
            if l > 0 {
                out_tz[..l].copy_from_slice(&tmp[..l]);
                *out_tz_len = l;
            }
        }
    }
    Some((
        local.year,
        local.month,
        local.day,
        local.hour,
        local.minute,
        local.second,
        local.weekday_iso,
    ))
}

/// Format hour/min (0-23,0-59) into compact "H:MM AM" style in a stack buffer.
/// Returns the length written.
fn format_time_12h(h: u8, m: u8, out: &mut [u8; 8]) -> usize {
    if h > 23 || m > 59 {
        // fallback
        out[..5].copy_from_slice(b"??:??");
        return 5;
    }
    let mut hh = h % 12;
    if hh == 0 {
        hh = 12;
    }
    let am = h < 12;
    // write hour (1 or 2 digits)
    let mut pos = 0usize;
    if hh >= 10 {
        out[pos] = b'0' + (hh / 10);
        pos += 1;
    }
    out[pos] = b'0' + (hh % 10);
    pos += 1;
    out[pos] = b':';
    pos += 1;
    out[pos] = b'0' + (m / 10);
    pos += 1;
    out[pos] = b'0' + (m % 10);
    pos += 1;
    out[pos] = b' ';
    pos += 1;
    if am {
        out[pos] = b'A';
        pos += 1;
        out[pos] = b'M';
        pos += 1;
    } else {
        out[pos] = b'P';
        pos += 1;
        out[pos] = b'M';
        pos += 1;
    }
    pos
}

/// Draw the top-right status cluster. Returns the leftmost x used (for zone calc).
fn draw_status_cluster(
    canvas: &mut Canvas,
    theme: &Theme,
    bar: Rect,
    net_up: bool,
    h: u8,
    m: u8,
) -> i32 {
    // We draw right-to-left: clock | battery | net | power
    let mut x = bar.right() - 12; // right padding inside bar

    // Clock text first (rightmost)
    let mut tbuf = [0u8; 8];
    let tlen = format_time_12h(h, m, &mut tbuf);
    let ts = core::str::from_utf8(&tbuf[..tlen]).unwrap_or("??:??");
    let tw = measure_text(ts, FontRole::UiSmall).w;
    let clock_x = x - tw as i32;
    draw_text_vcenter(
        canvas,
        ts,
        clock_x,
        bar.y,
        bar.h,
        &TextStyle::new(FontRole::UiSmall, theme.text),
    );
    x = clock_x - 8;

    // Battery icon (static placeholder)
    // TODO(battery): replace with live data from powerd/ACPI when available.
    // For now this is a synthetic icon; no driver queries.
    let bat_cell = Rect::new(
        x - ICON_BTN as i32,
        bar.y + (TOP_H as i32 - ICON_BTN as i32) / 2,
        ICON_BTN,
        ICON_BTN,
    );
    draw_icon16(canvas, bat_cell, &BAT_ROWS, theme.text_dim);
    x = bat_cell.x - 4;

    // Network icon
    let net_rows = if net_up { &NET_ON_ROWS } else { &NET_OFF_ROWS };
    let net_cell = Rect::new(
        x - ICON_BTN as i32,
        bar.y + (TOP_H as i32 - ICON_BTN as i32) / 2,
        ICON_BTN,
        ICON_BTN,
    );
    draw_icon16(
        canvas,
        net_cell,
        net_rows,
        if net_up { theme.ok } else { theme.text_dim },
    );
    x = net_cell.x - 4;

    // Power icon (leftmost of cluster; acts as a button zone)
    let pwr_cell = Rect::new(
        x - ICON_BTN as i32,
        bar.y + (TOP_H as i32 - ICON_BTN as i32) / 2,
        ICON_BTN,
        ICON_BTN,
    );
    draw_icon16(canvas, pwr_cell, &POWER_ROWS, theme.warn);

    // Return left edge of power cell for click zone
    pwr_cell.x
}

// ---------------------------------------------------------------------------
// Top bar layout
// ---------------------------------------------------------------------------

fn draw_top_bar(canvas: &mut Canvas, theme: &Theme, screen_w: u32, shell: &mut VortexShell) {
    let presentation = shell.top_panel_presentation;
    let bar = top_bar_rect(screen_w, presentation);
    draw_top_panel_container(canvas, theme, bar, presentation);

    let sym = shell.symbols;
    let notif_dnd_on = notification_dnd_enabled();

    let mut x = bar.x + 8;

    // ── Left zone: Sunlight brand, now rendered in a square icon box so the
    // logo keeps its aspect ratio instead of stretching vertically. ──────────
    let brand = "SunlightOS";
    let brand_w = measure_text(brand, FontRole::UiSmall).w as i32;
    let brand_h = TOP_ICON_BTN;
    let brand_y = bar.y + (TOP_H as i32 - brand_h as i32) / 2;
    let brand_w_total =
        (TOP_BRAND_PAD_X * 2 + TOP_BRAND_ICON_SIZE as i32 + TOP_BRAND_GAP + brand_w) as u32;
    let brand_zone = Rect::new(x, brand_y, brand_w_total, brand_h);
    let brand_hover = shell.top_panel_hover == Some(TOP_ITEM_BRAND);
    let brand_focus = shell.top_panel_focus == Some(TOP_ITEM_BRAND);
    let brand_active = shell.show_system_menu;
    draw_top_panel_item_bg(
        canvas,
        brand_zone,
        theme,
        brand_hover,
        brand_focus,
        brand_active,
    );

    let sun_cell = Rect::new(
        brand_zone.x + TOP_BRAND_PAD_X,
        brand_zone.y + (brand_zone.h as i32 - TOP_BRAND_ICON_SIZE as i32) / 2,
        TOP_BRAND_ICON_SIZE,
        TOP_BRAND_ICON_SIZE,
    );
    if let Some(tga) = sym.sunny {
        canvas.draw_icon_tinted(&tga, sun_cell, theme.accent);
    } else {
        draw_icon16(canvas, sun_cell, &SUN_ROWS, theme.accent);
    }
    let brand_text_x = sun_cell.right() + TOP_BRAND_GAP;
    draw_text_vcenter(
        canvas,
        brand,
        brand_text_x,
        brand_zone.y,
        brand_zone.h,
        &TextStyle::new(
            FontRole::UiSmall,
            if brand_active || brand_hover || brand_focus {
                theme.text
            } else {
                theme.text_muted
            },
        ),
    );
    shell.brand_zone = brand_zone;
    shell.top_panel_item_zones[TOP_ITEM_BRAND] = brand_zone;
    x = brand_zone.right() + TOP_WS_LEFT_GAP;

    // Workspace indicator (semantic glyphs) — sits on the left right after the
    // brand, replacing the old static shortcut icons. Each button maps to a
    // workspace: home(1) · browser/public(2) · code(3) · office/article(4).
    // Glyphs come from the build-time Material Symbols rasteriser (see build.rs).
    let ws_glyphs = [sym.home, sym.public, sym.code, sym.article];
    let ws_btn_y = bar.y + (TOP_H - WS_BTN_H) as i32 / 2;
    let mut bx = x;
    for i in 0..WS_INDICATOR_COUNT {
        let cell = Rect::new(bx, ws_btn_y, WS_BTN_W, WS_BTN_H);
        let active = (i as u8) + 1 == shell.current_workspace;
        let item_idx = TOP_ITEM_WS_FIRST + i;
        let hovered = shell.top_panel_hover == Some(item_idx);
        let focused = shell.top_panel_focus == Some(item_idx);
        draw_top_panel_item_bg(canvas, cell, theme, hovered, focused, active);
        if let Some(tga) = ws_glyphs[i] {
            let ic_cell = Rect::new(
                bx + (WS_BTN_W as i32 - WS_ICON_SIZE as i32) / 2,
                ws_btn_y + (WS_BTN_H as i32 - WS_ICON_SIZE as i32) / 2,
                WS_ICON_SIZE,
                WS_ICON_SIZE,
            );
            let tint = if active {
                theme.text_on_accent
            } else if hovered || focused {
                theme.text
            } else {
                theme.text_dim
            };
            canvas.draw_icon_tinted(&tga, ic_cell, tint);
        }
        shell.workspace_btn_zones[i] = cell;
        shell.top_panel_item_zones[item_idx] = cell;
        bx += WS_BTN_W as i32 + WS_BTN_GAP;
    }
    let ws_cluster_w = (WS_INDICATOR_COUNT as i32) * (WS_BTN_W as i32)
        + ((WS_INDICATOR_COUNT as i32) - 1) * WS_BTN_GAP;
    shell.workspace_zone = Rect::new(x, ws_btn_y, ws_cluster_w as u32, WS_BTN_H);

    // ── Center: localized date/time (clickable, hoverable) ───────────────────
    // Use cached full time + locale. Format per spec. Updates on minute change only.
    let center_text = match shell.status_time {
        Some(time) => format_center_datetime(
            time.year,
            time.month,
            time.day,
            time.hour,
            time.minute,
            time.weekday_iso,
            core::str::from_utf8(&shell.locale[..shell.locale_len]).unwrap_or("C.UTF-8"),
        ),
        None => String::from("Date/time unavailable"),
    };
    let tw = measure_text(&center_text, FontRole::UiMedium).w as i32;
    let cx = bar.x + (bar.w as i32 - tw) / 2;
    let cy = bar.y;
    let pad = 8;
    let datetime_zone = Rect::new(cx - pad, cy + 3, (tw + pad * 2) as u32, TOP_H - 6);
    let datetime_hover = shell.top_panel_hover == Some(TOP_ITEM_DATETIME);
    let datetime_focus = shell.top_panel_focus == Some(TOP_ITEM_DATETIME);
    draw_top_panel_item_bg(
        canvas,
        datetime_zone,
        theme,
        datetime_hover,
        datetime_focus,
        false,
    );
    draw_text_vcenter(
        canvas,
        &center_text,
        cx,
        datetime_zone.y,
        datetime_zone.h,
        &TextStyle::new(FontRole::UiMedium, theme.text),
    );
    shell.datetime_zone = datetime_zone;
    shell.top_panel_item_zones[TOP_ITEM_DATETIME] = datetime_zone;

    // ── Right: meaningful indicators (no duplicate time) ─────────────────────
    // [lan] [notif] [logout]   (workspace indicator lives on the left now)
    // Spacing is driven by small constants so the cluster stays balanced.
    let mut rx = bar.right() - TOP_RIGHT_PAD;
    let item_h = TOP_ICON_BTN;
    let ic = TOP_ICON_SIZE;
    let item_y = bar.y + (TOP_H as i32 - item_h as i32) / 2;

    // Logout
    rx -= item_h as i32;
    let logout_cell = Rect::new(rx, item_y, item_h, item_h);
    let logout_hover = shell.top_panel_hover == Some(TOP_ITEM_LOGOUT);
    let logout_focus = shell.top_panel_focus == Some(TOP_ITEM_LOGOUT);
    draw_top_panel_item_bg(
        canvas,
        logout_cell,
        theme,
        logout_hover,
        logout_focus,
        false,
    );
    if let Some(tga) = sym.logout {
        let icon_rect = Rect::new(
            logout_cell.x + (logout_cell.w as i32 - ic as i32) / 2,
            logout_cell.y + (logout_cell.h as i32 - ic as i32) / 2,
            ic,
            ic,
        );
        canvas.draw_icon_tinted(
            &tga,
            icon_rect,
            if logout_hover || logout_focus {
                theme.text
            } else {
                theme.text_dim
            },
        );
    }
    shell.logout_zone = logout_cell;
    shell.top_panel_item_zones[TOP_ITEM_LOGOUT] = logout_cell;
    rx -= TOP_ICON_GAP;

    // Notifications
    rx -= item_h as i32;
    let notif_cell = Rect::new(rx, item_y, item_h, item_h);
    let notif_hover = shell.top_panel_hover == Some(TOP_ITEM_NOTIFICATIONS);
    let notif_focus = shell.top_panel_focus == Some(TOP_ITEM_NOTIFICATIONS);
    let notif_active = shell.show_notif_panel || notif_dnd_on;
    draw_top_panel_item_bg(
        canvas,
        notif_cell,
        theme,
        notif_hover,
        notif_focus,
        notif_active,
    );
    if let Some(tga) = if notif_dnd_on {
        sym.dnd_on.or(sym.notifications)
    } else {
        sym.notifications
    } {
        let icon_rect = Rect::new(
            notif_cell.x + (notif_cell.w as i32 - ic as i32) / 2,
            notif_cell.y + (notif_cell.h as i32 - ic as i32) / 2,
            ic,
            ic,
        );
        canvas.draw_icon_tinted(
            &tga,
            icon_rect,
            if notif_dnd_on {
                theme.warn
            } else if notif_hover || notif_focus || shell.show_notif_panel {
                theme.text
            } else {
                theme.text_dim
            },
        );
    }
    shell.notif_zone = notif_cell;
    shell.top_panel_item_zones[TOP_ITEM_NOTIFICATIONS] = notif_cell;
    rx -= TOP_ICON_GAP;

    // Sound (volume)
    rx -= item_h as i32;
    let sound_cell = Rect::new(rx, item_y, item_h, item_h);
    let sound_hover = shell.top_panel_hover == Some(TOP_ITEM_SOUND);
    let sound_focus = shell.top_panel_focus == Some(TOP_ITEM_SOUND);
    draw_top_panel_item_bg(
        canvas,
        sound_cell,
        theme,
        sound_hover,
        sound_focus,
        shell.show_sound_popover,
    );
    let sound_icon = match shell.audio.icon {
        VolumeIconKind::High => sym.volume_up.or(sym.volume_down),
        VolumeIconKind::Medium => sym.volume_down.or(sym.volume_up),
        VolumeIconKind::Low => sym.volume_down.or(sym.volume_mute),
        VolumeIconKind::Off => sym.volume_off.or(sym.volume_mute),
        VolumeIconKind::Unavailable => sym.volume_off.or(sym.volume_mute),
    };
    let sound_color = match shell.audio.icon {
        VolumeIconKind::Unavailable => theme.text_dim,
        VolumeIconKind::Off => {
            if sound_hover || sound_focus || shell.show_sound_popover {
                theme.warn
            } else {
                theme.text_dim
            }
        }
        _ => {
            if sound_hover || sound_focus || shell.show_sound_popover {
                theme.text
            } else {
                theme.text_dim
            }
        }
    };
    if let Some(tga) = sound_icon {
        let icon_rect = Rect::new(
            sound_cell.x + (sound_cell.w as i32 - ic as i32) / 2,
            sound_cell.y + (sound_cell.h as i32 - ic as i32) / 2,
            ic,
            ic,
        );
        canvas.draw_icon_tinted(&tga, icon_rect, sound_color);
    }
    shell.sound_zone = sound_cell;
    shell.top_panel_item_zones[TOP_ITEM_SOUND] = sound_cell;
    rx -= TOP_ICON_GAP;

    // Network (lan)
    rx -= item_h as i32;
    let net_cell = Rect::new(rx, item_y, item_h, item_h);
    let net_hover = shell.top_panel_hover == Some(TOP_ITEM_NETWORK);
    let net_focus = shell.top_panel_focus == Some(TOP_ITEM_NETWORK);
    draw_top_panel_item_bg(
        canvas,
        net_cell,
        theme,
        net_hover,
        net_focus,
        shell.show_network_popover,
    );
    let net_color = match shell.network.indicator {
        NetworkIndicatorState::Connected => theme.ok,
        NetworkIndicatorState::Configuring => theme.accent,
        NetworkIndicatorState::Disconnected => {
            if net_hover || net_focus || shell.show_network_popover {
                theme.text
            } else {
                theme.text_dim
            }
        }
        NetworkIndicatorState::Error => theme.warn,
    };
    if let Some(tga) = sym.lan {
        let icon_rect = Rect::new(
            net_cell.x + (net_cell.w as i32 - ic as i32) / 2,
            net_cell.y + (net_cell.h as i32 - ic as i32) / 2,
            ic,
            ic,
        );
        canvas.draw_icon_tinted(&tga, icon_rect, net_color);
    } else {
        draw_icon16(canvas, net_cell, &NETWORK_SETTINGS_ROWS, net_color);
    }
    // Preserve status independently of the icon asset/fallback.
    let dot = Rect::new(net_cell.right() - 6, net_cell.y + 4, 3, 3);
    let dot_color = match shell.network.indicator {
        NetworkIndicatorState::Connected => theme.ok,
        NetworkIndicatorState::Configuring => theme.accent,
        NetworkIndicatorState::Disconnected => theme.border.lighten(24),
        NetworkIndicatorState::Error => theme.warn,
    };
    canvas.fill_rect(dot, dot_color);
    shell.net_zone = net_cell;
    shell.top_panel_item_zones[TOP_ITEM_NETWORK] = net_cell;
}

/// Format the center date/time cluster per spec.
/// en_US.UTF-8-ish: "Wed, Jul 8   12:39 AM"
/// C / C.UTF-8:     "2026-07-08   00:39"
/// Uses sunlight-locale helpers. 12h only for en style in this polish.
fn format_center_datetime(
    y: u16,
    mon: u8,
    d: u8,
    h: u8,
    mi: u8,
    weekday_iso: u8,
    loc: &str,
) -> String {
    if !sunlight_tz::is_valid_civil_time(y, mon, d, h, mi, 0, weekday_iso) {
        return String::from("Date/time unavailable");
    }
    let is_en = loc.to_ascii_lowercase().starts_with("en_us")
        || loc.to_ascii_lowercase().starts_with("en-us");
    if is_en {
        let wd = sunlight_locale::weekday_name(weekday_iso, false, loc);
        let mon_s = sunlight_locale::month_name(mon, false, loc);
        let mut hh = h % 12;
        if hh == 0 {
            hh = 12;
        }
        let ap = if h >= 12 { "PM" } else { "AM" };
        alloc::format!("{}, {} {}   {}:{:02} {}", wd, mon_s, d, hh, mi, ap)
    } else {
        alloc::format!("{:04}-{:02}-{:02}   {:02}:{:02}", y, mon, d, h, mi)
    }
}

fn cal_is_leap_year(year: u16) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn cal_days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if cal_is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn cal_weekday_sun0(year: u16, month: u8, day: u8) -> usize {
    calendar_math::weekday_sun0(year, month, day)
}

fn format_cal_date(year: u16, month: u8, day: u8) -> String {
    alloc::format!("{:04}-{:02}-{:02}", year, month, day)
}

fn format_legacy_slash_date(year: u16, month: u8, day: u8) -> String {
    alloc::format!("{:04}/{:02}/{:02}", year, month, day)
}

fn format_event_key(event_id: u64) -> String {
    alloc::format!("{}{:016x}", CAL_EVENT_PREFIX, event_id)
}

fn calendar_index_key(date: &str) -> String {
    let mut key = String::from(CAL_INDEX_BY_DATE_PREFIX);
    key.push_str(date);
    key
}

fn parse_id_list(bytes: &[u8]) -> Vec<u64> {
    let mut ids = Vec::new();
    let Ok(text) = core::str::from_utf8(bytes) else {
        return ids;
    };
    for line in text.lines() {
        if let Some(id) = parse_u64_ascii(line.as_bytes()) {
            if !ids.iter().any(|existing| *existing == id) {
                ids.push(id);
            }
        }
    }
    ids
}

fn parse_u64_ascii(bytes: &[u8]) -> Option<u64> {
    if bytes.is_empty() {
        return None;
    }
    let mut value = 0u64;
    for &b in bytes {
        if !b.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add((b - b'0') as u64)?;
    }
    Some(value)
}

fn calendar_day_has_events(year: u16, month: u8, day: u8) -> bool {
    let date = format_cal_date(year, month, day);
    kv_get_bytes(&calendar_index_key(&date))
        .map(|bytes| !parse_id_list(&bytes).is_empty())
        .unwrap_or(false)
}

fn calendar_day_has_items(year: u16, month: u8, day: u8) -> bool {
    if calendar_day_has_events(year, month, day) {
        return true;
    }
    let date = format_cal_date(year, month, day);
    let legacy_date = format_legacy_slash_date(year, month, day);
    !load_task_ids_with_legacy(
        &reminder_due_date_list_key(&date),
        &reminder_due_date_list_key(&legacy_date),
    )
    .is_empty()
        || !load_task_ids_with_legacy(
            &reminder_date_list_key(&date),
            &reminder_date_list_key(&legacy_date),
        )
        .is_empty()
}

fn load_calendar_events_for_day(year: u16, month: u8, day: u8) -> Vec<CalendarMiniEvent> {
    let mut events = Vec::new();
    let date = format_cal_date(year, month, day);
    let Some(index_bytes) = kv_get_bytes(&calendar_index_key(&date)) else {
        return events;
    };
    for id in parse_id_list(&index_bytes)
        .into_iter()
        .take(CAL_POPUP_EVENTS)
    {
        if let Some(bytes) = kv_get_bytes(&format_event_key(id)) {
            if let Some(event) = parse_calendar_event_summary(&bytes) {
                events.push(event);
            }
        }
    }
    events
}

fn load_tasks_and_reminders_for_day(
    year: u16,
    month: u8,
    day: u8,
) -> (Vec<SelectedDayTaskPreview>, Vec<SelectedDayReminderPreview>) {
    let date = format_cal_date(year, month, day);
    let legacy_date = format_legacy_slash_date(year, month, day);
    let due_ids = load_task_ids_with_legacy(
        &reminder_due_date_list_key(&date),
        &reminder_due_date_list_key(&legacy_date),
    );
    let reminder_ids = load_task_ids_with_legacy(
        &reminder_date_list_key(&date),
        &reminder_date_list_key(&legacy_date),
    );
    let selected = build_selected_day_previews(
        &date,
        &due_ids,
        &reminder_ids,
        |id| kv_get_bytes(&task_key(id)).and_then(|bytes| decode_task(&bytes)),
        |list_id| sunlight_reminders::default_list_name(list_id).map(String::from),
    );
    (selected.tasks, selected.reminders)
}

fn load_task_ids_with_legacy(canonical_key: &str, legacy_key: &str) -> Vec<u64> {
    kv_get_bytes(canonical_key)
        .and_then(|bytes| parse_task_id_list(&bytes))
        .filter(|ids| !ids.is_empty())
        .or_else(|| kv_get_bytes(legacy_key).and_then(|bytes| parse_task_id_list(&bytes)))
        .unwrap_or_default()
}

fn parse_calendar_event_summary(bytes: &[u8]) -> Option<CalendarMiniEvent> {
    let text = core::str::from_utf8(bytes).ok()?;
    if !text.starts_with("SCAL2\n") {
        return None;
    }
    let mut title = String::new();
    let mut start = String::new();
    let mut all_day = false;
    for line in text.lines().skip(1) {
        let Some(eq) = line.find('=') else { continue };
        let name = &line[..eq];
        let value = unescape_calendar_field(&line[eq + 1..]);
        match name {
            "title" => title = value,
            "start" => start = value,
            "all_day" => all_day = value == "1",
            _ => {}
        }
    }
    if title.is_empty() {
        return None;
    }
    if title.chars().count() > CAL_EVENT_TITLE_MAX {
        title = ellipsize_label(&title, CAL_EVENT_TITLE_MAX);
    }
    let time = if all_day {
        String::from("All day")
    } else if start.is_empty() {
        String::from("No time")
    } else {
        start
    };
    Some(CalendarMiniEvent { title, time })
}

fn unescape_calendar_field(value: &str) -> String {
    let mut out = String::new();
    let mut escaped = false;
    for ch in value.chars() {
        if escaped {
            out.push(if ch == 'n' { ' ' } else { ch });
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else {
            out.push(ch);
        }
    }
    out
}

fn kv_cap() -> Option<CapabilityToken> {
    let cached = unsafe { KV_CAP_CACHE };
    if cached != CapabilityToken::INVALID {
        return Some(cached);
    }
    let cap = nameserver_lookup_timeout("sunlight-kv", KV_LOOKUP_TIMEOUT_MS)?;
    unsafe {
        KV_CAP_CACHE = cap;
    }
    Some(cap)
}

fn kv_get_bytes(key: &str) -> Option<Vec<u8>> {
    if key.len() > SHM_PAGE {
        return None;
    }
    let cap = kv_cap()?;
    let (key_ptr, key_tok) = shm_alloc().ok()?;
    unsafe {
        core::ptr::copy_nonoverlapping(key.as_ptr(), key_ptr, key.len());
    }
    let msg = IpcMsg::with_label(KV_GET_SHM2)
        .word(0, key.len() as u64)
        .with_cap(0, key_tok);
    let reply_res = ipc_call_timeout(cap, msg, KV_IPC_TIMEOUT_MS);
    let _ = shm_free(key_tok);
    let reply = reply_res.ok()?;
    if reply.label == KV_ERROR {
        return None;
    }
    if reply.label != KV_VALUE {
        return None;
    }
    let len = (reply.words[0] as usize).min(SHM_PAGE);
    if len == 0 {
        return Some(Vec::new());
    }
    let tok = reply.caps[0];
    if tok == CapabilityToken::INVALID {
        return None;
    }
    let ptr = match shm_map(tok) {
        Ok(ptr) => ptr,
        Err(_) => {
            let _ = shm_free(tok);
            return None;
        }
    };
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len) }.to_vec();
    let _ = shm_free(tok);
    Some(bytes)
}

// ---------------------------------------------------------------------------
// Desktop icons and menu
// ---------------------------------------------------------------------------

fn sanitize_ascii(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            0 | b'\n' | b'\r' => break,
            0x20..=0x7e => out.push(b as char),
            _ => out.push('?'),
        }
    }
    out
}

fn ellipsize_label(text: &str, max_chars: usize) -> String {
    let chars = text.chars().count();
    if chars <= max_chars {
        return String::from(text);
    }
    let keep = max_chars.saturating_sub(3);
    let mut out = String::with_capacity(max_chars);
    for ch in text.chars().take(keep) {
        out.push(ch);
    }
    out.push('.');
    out.push('.');
    out.push('.');
    out
}

#[derive(Clone, PartialEq, Eq)]
struct NotificationRecord {
    storage_key: String,
    id: String,
    timestamp: String,
    sender_pid: Option<u64>,
    sender_name: String,
    sender_icon: Option<String>,
    owner: String,
    title: String,
    body: String,
    priority: NotificationPriority,
    seen: bool,
    dismissed: bool,
}

fn parse_notification_priority(value: &str) -> NotificationPriority {
    match value {
        "low" => NotificationPriority::Low,
        "high" => NotificationPriority::High,
        "critical" => NotificationPriority::Critical,
        _ => NotificationPriority::Normal,
    }
}

fn unescape_notification_field(value: &str) -> String {
    let mut out = String::new();
    let mut escaped = false;
    for ch in value.chars() {
        if escaped {
            out.push(match ch {
                'n' => '\n',
                'e' => '=',
                '\\' => '\\',
                other => other,
            });
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else {
            out.push(ch);
        }
    }
    out
}

fn append_notification_escaped(out: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '=' => out.push_str("\\e"),
            _ => out.push(ch),
        }
    }
}

fn append_notification_field(out: &mut String, key: &str, value: &str) {
    out.push_str(key);
    out.push('=');
    append_notification_escaped(out, value);
    out.push('\n');
}

fn notification_priority_name(priority: NotificationPriority) -> &'static str {
    match priority {
        NotificationPriority::Low => "low",
        NotificationPriority::Normal => "normal",
        NotificationPriority::High => "high",
        NotificationPriority::Critical => "critical",
    }
}

fn decode_notification_record(storage_key: &str, bytes: &[u8]) -> Option<NotificationRecord> {
    let text = core::str::from_utf8(bytes).ok()?;
    let mut record = NotificationRecord {
        storage_key: String::from(storage_key),
        id: String::new(),
        timestamp: String::new(),
        sender_pid: None,
        sender_name: String::new(),
        sender_icon: None,
        owner: String::new(),
        title: String::new(),
        body: String::new(),
        priority: NotificationPriority::Normal,
        seen: false,
        dismissed: false,
    };
    for line in text.lines().skip(1) {
        let Some(eq) = line.find('=') else { continue };
        let key = &line[..eq];
        let value = unescape_notification_field(&line[eq + 1..]);
        match key {
            "id" => record.id = value,
            "timestamp" => record.timestamp = value,
            "sender_pid" => record.sender_pid = parse_u64_ascii(value.as_bytes()),
            "sender_name" => record.sender_name = value,
            "sender_icon" => record.sender_icon = if value.is_empty() { None } else { Some(value) },
            "owner" => record.owner = value,
            "title" => record.title = value,
            "body" => record.body = value,
            "priority" => record.priority = parse_notification_priority(&value),
            "seen" => record.seen = value == "1" || value == "true",
            "dismissed" => record.dismissed = value == "1" || value == "true",
            _ => {}
        }
    }
    if record.id.is_empty() || record.title.is_empty() {
        return None;
    }
    if record.sender_name.is_empty() {
        record.sender_name = String::from("Unknown sender");
    }
    if record.owner.is_empty() {
        record.owner = String::from("unknown");
    }
    Some(record)
}

fn encode_notification_record(record: &NotificationRecord) -> Vec<u8> {
    let mut out = String::from("sunlight-notification-v1\n");
    append_notification_field(&mut out, "id", &record.id);
    append_notification_field(&mut out, "timestamp", &record.timestamp);
    append_notification_field(
        &mut out,
        "sender_pid",
        &record
            .sender_pid
            .map(|pid| alloc::format!("{}", pid))
            .unwrap_or_default(),
    );
    append_notification_field(&mut out, "sender_name", &record.sender_name);
    append_notification_field(
        &mut out,
        "sender_icon",
        record.sender_icon.as_deref().unwrap_or(""),
    );
    append_notification_field(&mut out, "owner", &record.owner);
    append_notification_field(&mut out, "title", &record.title);
    append_notification_field(&mut out, "body", &record.body);
    append_notification_field(
        &mut out,
        "priority",
        notification_priority_name(record.priority),
    );
    append_notification_field(&mut out, "seen", if record.seen { "1" } else { "0" });
    append_notification_field(
        &mut out,
        "dismissed",
        if record.dismissed { "1" } else { "0" },
    );
    out.into_bytes()
}

fn notification_history_recent(limit: usize, include_dismissed: bool) -> Vec<NotificationRecord> {
    let mut index = [0u8; SHM_PAGE];
    let Some(index_len) = notification_kv_get_into(NOTIFICATION_RECENT_KEY, &mut index) else {
        return Vec::new();
    };
    let Ok(text) = core::str::from_utf8(&index[..index_len]) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut value = [0u8; SHM_PAGE];
    for key in text.lines().filter(|line| !line.is_empty()) {
        if out.len() >= limit {
            break;
        }
        let Some(value_len) = notification_kv_get_into(key, &mut value) else {
            continue;
        };
        let Some(record) = decode_notification_record(key, &value[..value_len]) else {
            continue;
        };
        if !include_dismissed && record.dismissed {
            continue;
        }
        out.push(record);
    }
    out
}

pub(crate) fn active_notification_count() -> usize {
    notification_history_recent(50, false).len()
}

fn notification_store_record(record: &NotificationRecord) {
    let encoded = encode_notification_record(record);
    let _ = notification_kv_put(&record.storage_key, &encoded);
}

fn notification_set_seen(record: &NotificationRecord, seen: bool) {
    let mut updated = record.clone();
    updated.seen = seen;
    notification_store_record(&updated);
}

fn notification_set_dismissed(record: &NotificationRecord, dismissed: bool) {
    let mut updated = record.clone();
    updated.dismissed = dismissed;
    notification_store_record(&updated);
}

fn notification_group_label(record: &NotificationRecord) -> String {
    if record.sender_name == record.owner {
        record.sender_name.clone()
    } else {
        alloc::format!("{} · {}", record.sender_name, record.owner)
    }
}

fn notification_time_label(record: &NotificationRecord) -> String {
    let Some(timestamp) = parse_u64_ascii(record.timestamp.as_bytes()) else {
        return String::from("recently");
    };
    let now = get_time_utc();
    if timestamp == 0 || now < timestamp {
        return String::from("recently");
    }
    let age = now.saturating_sub(timestamp);
    if age < 60 {
        String::from("just now")
    } else if age < 3_600 {
        alloc::format!("{}m ago", age / 60)
    } else if age < 86_400 {
        alloc::format!("{}h ago", age / 3_600)
    } else {
        alloc::format!("{}d ago", age / 86_400)
    }
}

fn notification_meta(record: &NotificationRecord) -> String {
    notification_time_label(record)
}

fn notification_priority_color(priority: NotificationPriority) -> Color {
    match priority {
        NotificationPriority::Low => Color(0x00667777),
        NotificationPriority::Normal => Color(0x00888899),
        NotificationPriority::High => Color(0x00D6A94A),
        NotificationPriority::Critical => Color(0x00D95F5F),
    }
}

fn join_path(base: &str, leaf: &str) -> String {
    let mut out = String::with_capacity(base.len() + leaf.len() + 1);
    out.push_str(base);
    if !out.ends_with('/') {
        out.push('/');
    }
    out.push_str(leaf.trim_start_matches('/'));
    out
}

pub(crate) fn load_wallpaper_from_config(cfg: &DesktopConfig) -> (Option<RgbaImage>, bool) {
    // Empty path = solid desktop color (user cleared wallpaper in settings).
    if cfg.wallpaper.is_empty() {
        return (None, false);
    }
    let load_started = monotonic_millis();
    let Some(bytes) = read_file_bytes(cfg.wallpaper.as_bytes(), WALLPAPER_MAX_BYTES) else {
        debug_log("[VORTEX] wallpaper config path unreadable\n");
        return (None, true);
    };
    if bytes.is_empty() {
        return (None, false);
    }
    if !is_supported_wallpaper(&bytes) {
        debug_log("[VORTEX] wallpaper unsupported or corrupt\n");
        return (None, true);
    }
    // SIMG v2 (preferred) or legacy TGA type-2 / historical TGA-bytes `.simg`.
    // Peak RAM ≈ compressed file Vec + decoded ARGB (can exceed 8 MiB for
    // full-resolution wallpapers — shell heap is 16 MiB for this reason).
    let decode_started = monotonic_millis();
    let decoded = decode_simg(&bytes);
    if option_env!("SUNLIGHT_UI_AUDIO_DIAGNOSTICS").is_some() {
        debug_log(&alloc::format!(
            "[WALLPAPER] read_ms={} decode_ms={}\n",
            decode_started - load_started,
            monotonic_millis() - decode_started
        ));
    }
    match decoded {
        Ok(img) => {
            if img.width == 0 || img.height == 0 {
                debug_log("[VORTEX] wallpaper decode empty dimensions\n");
                return (None, true);
            }
            debug_log("[VORTEX] wallpaper decode ok\n");
            (Some(img), false)
        }
        Err(_) => {
            debug_log("[VORTEX] wallpaper decode failed (OOM or corrupt)\n");
            (None, true)
        }
    }
}

fn read_file_bytes(path: &[u8], limit: usize) -> Option<Vec<u8>> {
    let fd = libc::open(path).ok()?;
    let reserve = libc::fstat(fd)
        .ok()
        .map(|stat| (stat.size as usize).min(limit))
        .unwrap_or(0);
    let mut out = Vec::new();
    if out.try_reserve_exact(reserve).is_err() {
        let _ = libc::close(fd);
        return None;
    }
    let mut buf = [0u8; 4096];
    loop {
        let n = match libc::read(fd, &mut buf) {
            Ok(n) => n,
            // The current raw-descriptor ABI distinguishes only EAGAIN and a
            // generic failure.  This synchronous loader has no readiness
            // notification to wait on, so both are handled as one bounded
            // failed load rather than a retry loop.
            Err(_) => {
                let _ = libc::close(fd);
                return None;
            }
        };
        if n == 0 {
            break;
        }
        let take = (limit - out.len()).min(n);
        out.extend_from_slice(&buf[..take]);
        if out.len() >= limit || take < n {
            break;
        }
    }
    let _ = libc::close(fd);
    Some(out)
}

fn parse_u32_ascii(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() {
        return None;
    }
    let mut value = 0u32;
    for &b in bytes {
        if !b.is_ascii_digit() {
            return None;
        }
        value = value.checked_mul(10)?.checked_add((b - b'0') as u32)?;
    }
    Some(value)
}

fn read_hostname() -> String {
    if let Some(bytes) = read_file_bytes(b"/etc/hostname", 128) {
        let host = sanitize_ascii(&bytes);
        if !host.is_empty() {
            return host;
        }
    }
    String::from("sunlight")
}

/// Read /etc/locale.conf (or fallback) and return effective LC_TIME/LANG string.
/// Uses sunlight-locale parser for correct fallback chain. Safe if file missing.
fn read_locale_effective() -> Option<String> {
    let data = read_file_bytes(b"/etc/locale.conf", 1024).unwrap_or_default();
    let cfg = sunlight_locale::parse_locale_conf(&data);
    let eff = cfg.lc_time();
    if eff.is_empty() {
        None
    } else {
        Some(alloc::string::String::from(eff))
    }
}

fn root_desktop_paths(hostname: String) -> DesktopPaths {
    DesktopPaths {
        _username: String::from("root"),
        home_dir: String::from("/root"),
        desktop_dir: String::from("/root/Desktop"),
        trash_dir: String::from("/root/.local/share/Trash"),
        hostname,
    }
}

fn lookup_user_by_uid(uid: u32) -> Option<(String, String)> {
    let bytes = read_file_bytes(b"/etc/passwd", 2048)?;
    for line in bytes.split(|&b| b == b'\n') {
        if line.is_empty() || line[0] == b'#' {
            continue;
        }
        let mut parts = line.split(|&b| b == b':');
        let username = parts.next()?;
        let _passwd = parts.next()?;
        let uid_field = parts.next()?;
        let _gid = parts.next()?;
        let _comment = parts.next()?;
        let home = parts.next()?;
        if parse_u32_ascii(uid_field)? != uid {
            continue;
        }
        let uname = sanitize_ascii(username);
        if uname.is_empty() {
            return None;
        }
        return Some((uname, sanitize_ascii(home)));
    }
    None
}

fn resolve_desktop_paths() -> DesktopPaths {
    let hostname = read_hostname();
    let uid = libc::getuid() as u32;
    let account = lookup_user_by_uid(uid);
    if let Some((_, home)) = &account {
        if home.starts_with('/') {
            provision_theme_directory(home);
        }
    }
    if uid == 0 {
        return root_desktop_paths(hostname);
    }
    if let Some((username, home_dir)) = account {
        let home_dir = if home_dir.is_empty() {
            join_path("/home", &username)
        } else {
            home_dir
        };
        let desktop_dir = join_path(&home_dir, "Desktop");
        let trash_dir = join_path(&home_dir, ".local/share/Trash");
        return DesktopPaths {
            _username: username,
            home_dir,
            desktop_dir,
            trash_dir,
            hostname,
        };
    }
    debug_log("[VORTEX] TODO(user): desktop path fallback to /root/Desktop\n");
    root_desktop_paths(hostname)
}

fn provision_theme_directory(home: &str) {
    for relative in [".theme", ".theme/sunlight-theme", ".theme/sunlight-theme/qt"] {
        let path = join_path(home, relative);
        match libc::mkdir(path.as_bytes(), 0o700) {
            Ok(()) | Err(libc::Errno::Exists) => {}
            Err(_) => {
                debug_log("[VORTEX] theme directory create failed\n");
                break;
            }
        }
    }
}

fn ensure_directory(path: &str) {
    if libc::stat(path.as_bytes()).is_ok() {
        return;
    }
    if libc::mkdir_recursive(path.as_bytes()).is_err() {
        debug_log("[VORTEX] desktop dir create failed\n");
    }
}

fn make_desktop_icon(
    name: String,
    tooltip: &str,
    action: String,
    kind: DesktopIconKind,
) -> DesktopIcon {
    let label = ellipsize_label(&name, DESKTOP_LABEL_CHARS);
    DesktopIcon {
        name,
        label,
        _tooltip: String::from(tooltip),
        _action: action,
        kind,
        rect: Rect::new(0, 0, 0, 0),
    }
}

fn maybe_add_drive_icon(icons: &mut Vec<DesktopIcon>, path: &str, display_name: &str) {
    if libc::stat(path.as_bytes()).is_ok() {
        icons.push(make_desktop_icon(
            String::from(display_name),
            "Mounted drive",
            String::from(path),
            DesktopIconKind::Drive,
        ));
    }
}

fn load_drive_icons() -> Vec<DesktopIcon> {
    let mut icons = Vec::new();
    maybe_add_drive_icon(&mut icons, "/boot", "boot");
    let mut entries = [DirEntry::zeroed(); MAX_DIR_ENTRIES];
    if let Ok(count) = libc::read_dir(b"/mnt", &mut entries) {
        for entry in entries.iter().take(count) {
            if entry.file_type != FT_DIR {
                continue;
            }
            let name = sanitize_ascii(entry.name_bytes());
            if name.is_empty() {
                continue;
            }
            let path = join_path("/mnt", &name);
            icons.push(make_desktop_icon(
                name,
                "Mounted drive",
                path,
                DesktopIconKind::Drive,
            ));
        }
    }
    icons.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
    icons
}

fn load_desktop_dir_icons(desktop_dir: &str) -> Vec<DesktopIcon> {
    let mut icons = Vec::new();
    if let Ok(entries) = libc::file_ops::read_directory(desktop_dir, 4096) {
        for entry in &entries {
            let Ok(name) = core::str::from_utf8(entry.name_bytes()) else {
                continue;
            };
            let name = String::from(name);
            if name.is_empty() {
                continue;
            }
            let path = join_path(desktop_dir, &name);
            let kind = if entry.file_type == FT_DIR {
                DesktopIconKind::Folder
            } else if is_supported_image_name(&name) {
                DesktopIconKind::Image
            } else if name.ends_with(".desktop") {
                DesktopIconKind::DesktopEntry
            } else {
                DesktopIconKind::File
            };
            icons.push(make_desktop_icon(name, "Desktop entry", path, kind));
        }
    }
    icons.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
    icons
}

fn load_desktop_icons(paths: &DesktopPaths) -> Vec<DesktopIcon> {
    let mut icons = Vec::new();
    icons.push(make_desktop_icon(
        paths.hostname.clone(),
        "Computer",
        String::from("computer:///"),
        DesktopIconKind::Computer,
    ));
    icons.push(make_desktop_icon(
        String::from("Home"),
        "Home folder",
        paths.home_dir.clone(),
        DesktopIconKind::Home,
    ));
    // Trash is a monochrome control on the bottom shelf (next to Search), not
    // a desktop shortcut — matches macOS Dock / Windows taskbar placement.
    icons.push(make_desktop_icon(
        String::from("Network"),
        "Network settings",
        String::from("network:///"),
        DesktopIconKind::Network,
    ));
    icons.extend(load_drive_icons());
    icons.extend(load_desktop_dir_icons(&paths.desktop_dir));
    icons
}

/// True when the free-desktop Trash has recoverable items.
fn trash_has_items(trash_dir: &str) -> bool {
    let mut entries = [DirEntry::zeroed(); 8];
    // Prefer the FreeDesktop `files/` subdir; fall back to the trash root.
    let files_dir = join_path(trash_dir, "files");
    if let Ok(count) = libc::read_dir(files_dir.as_bytes(), &mut entries) {
        return count > 0;
    }
    if let Ok(count) = libc::read_dir(trash_dir.as_bytes(), &mut entries) {
        // Ignore well-known empty scaffolding dirs when present as only entries.
        for entry in entries.iter().take(count) {
            let name = sanitize_ascii(entry.name_bytes());
            if name != "files" && name != "info" && !name.is_empty() {
                return true;
            }
        }
    }
    false
}

fn desktop_area(screen_w: u32, screen_h: u32, presentation: PanelPresentation) -> Rect {
    let top = top_bar_rect(screen_w, presentation);
    let x = TOP_PAD + 10;
    let y = top.bottom() + 14;
    let bottom = bot_y(screen_h) - 10;
    Rect::new(
        x,
        y,
        (screen_w as i32 - x - TOP_PAD - 10).max(0) as u32,
        (bottom - y).max(0) as u32,
    )
}

fn layout_desktop_icons(icons: &mut [DesktopIcon], area: Rect) {
    let rows = ((area.h / DESKTOP_CELL_H).max(1)) as usize;
    let cols = ((area.w / DESKTOP_CELL_W).max(1)) as usize;
    for (i, icon) in icons.iter_mut().enumerate() {
        let col = i / rows;
        let row = i % rows;
        if col >= cols {
            icon.rect = Rect::new(-1024, -1024, 0, 0);
            continue;
        }
        icon.rect = Rect::new(
            area.x + col as i32 * DESKTOP_CELL_W as i32,
            area.y + row as i32 * DESKTOP_CELL_H as i32,
            DESKTOP_CELL_W,
            DESKTOP_CELL_H,
        );
    }
}

fn desktop_icon_visual(kind: DesktopIconKind, theme: &Theme) -> (&'static [u16; 16], Color) {
    match kind {
        DesktopIconKind::Computer => (&COMPUTER_ROWS, theme.accent),
        DesktopIconKind::Home => (&HOME_ROWS, theme.ok),
        DesktopIconKind::Network => (&NETWORK_SETTINGS_ROWS, theme.text),
        DesktopIconKind::Drive => (&DRIVE_ROWS, theme.warn),
        DesktopIconKind::Folder => (&FOLDER_ROWS, theme.accent_hover),
        DesktopIconKind::Image => (&FILE_ROWS, theme.accent),
        DesktopIconKind::File | DesktopIconKind::DesktopEntry => (&FILE_ROWS, theme.text),
    }
}

fn is_supported_image_name(name: &str) -> bool {
    name.ends_with(".simg")
        || name.ends_with(".SIMG")
        || name.ends_with(".tga")
        || name.ends_with(".TGA")
}

fn draw_desktop_icons(
    canvas: &mut Canvas,
    theme: &Theme,
    icons: &[DesktopIcon],
    selected: &[usize],
    dt: DesktopTheme,
) {
    for (idx, icon) in icons.iter().enumerate() {
        if icon.rect.w == 0 {
            continue;
        }
        let slot = icon.rect;
        let is_selected = selected.contains(&idx);

        // macOS / Windows 11 style: no chrome when idle; a single translucent
        // selection plate when selected (no double outline, no always-on bg).
        if is_selected {
            let plate = Rect::new(
                slot.x + 6,
                slot.y + 2,
                slot.w.saturating_sub(12),
                slot.h.saturating_sub(6),
            );
            // Soft accent wash only — one plate, no concentric strokes.
            let fill = Color::rgba(theme.accent.r(), theme.accent.g(), theme.accent.b(), 78);
            canvas.blend_rounded_rect(plate, 12, fill);
        }

        let icon_rect = Rect::new(slot.x + 18, slot.y + 6, 48, 40);

        // Prefer TGA theme icon; fall back to pixel-art if not loaded.
        if let Some(tga) = dt.icon_for_entry(icon.kind, &icon.name) {
            canvas.draw_icon(&tga, icon_rect);
        } else {
            let (rows, color) = desktop_icon_visual(icon.kind, theme);
            draw_icon16_scaled(canvas, icon_rect, rows, color, DESKTOP_ICON_SCALE);
        }

        let icon_color = if is_selected {
            theme.text
        } else {
            // Bright label for wallpaper readability without a solid label chip.
            theme.text.lighten(20)
        };
        let label_w = measure_text(&icon.label, FontRole::UiSmall).w;
        let label_x = slot.x + (slot.w as i32 - label_w as i32) / 2;
        let label_h = sun_font::line_height(FontRole::UiSmall) + 4;
        let label_rect_y = slot.y + 58;
        // Subtle drop shadow so labels stay legible over busy wallpapers
        // without the old opaque label background.
        draw_text_vcenter(
            canvas,
            &icon.label,
            label_x + 1,
            label_rect_y + 1,
            label_h,
            &TextStyle::new(FontRole::UiSmall, Color::rgb(0, 0, 0)),
        );
        draw_text_vcenter(
            canvas,
            &icon.label,
            label_x,
            label_rect_y,
            label_h,
            &TextStyle::new(FontRole::UiSmall, icon_color),
        );
    }
}

fn trace_selection(message: &str) {
    if option_env!("SUNLIGHT_INPUT_DIAGNOSTICS") == Some("1") {
        sunlight_ipc::input_diag::emit(sunlight_ipc::input_diag::Source::Shell, message);
    }
}

fn draw_desktop_marquee(canvas: &mut Canvas, theme: &Theme, rect: Rect) {
    if rect.w == 0 || rect.h == 0 {
        return;
    }
    let fill = Color::rgba(theme.accent.r(), theme.accent.g(), theme.accent.b(), 48);
    let border = Color::rgba(theme.accent.r(), theme.accent.g(), theme.accent.b(), 180);
    for y in rect.y..rect.bottom() {
        for x in rect.x..rect.right() {
            canvas.blend_pixel(x, y, fill);
        }
    }
    for x in rect.x..rect.right() {
        canvas.blend_pixel(x, rect.y, border);
        canvas.blend_pixel(x, rect.bottom() - 1, border);
    }
    for y in rect.y..rect.bottom() {
        canvas.blend_pixel(rect.x, y, border);
        canvas.blend_pixel(rect.right() - 1, y, border);
    }
}

fn make_context_menu(
    x: i32,
    y: i32,
    screen_w: u32,
    screen_h: u32,
    selected: bool,
    transferable: bool,
) -> ContextMenuState {
    let mut labels = Vec::new();
    if selected {
        labels.push(("Open", ContextMenuAction::Open));
    }
    if transferable {
        labels.extend_from_slice(&[
            ("Copy", ContextMenuAction::Copy),
            ("Cut", ContextMenuAction::Cut),
            ("Copy Path", ContextMenuAction::CopyPath),
        ]);
    }
    labels.extend_from_slice(&MENU_LABELS);
    let menu_h = MENU_ITEM_H * labels.len() as u32 + 8;
    let rect = Rect::new(
        x.clamp(6, (screen_w as i32 - MENU_W as i32 - 6).max(6)),
        y.clamp(6, (screen_h as i32 - menu_h as i32 - 6).max(6)),
        MENU_W,
        menu_h,
    );
    let items = labels
        .iter()
        .enumerate()
        .map(|(i, (label, action))| {
            let icon = match action {
                ContextMenuAction::NewFolder => IconImage::parse(MENU_NEW_FOLDER_SVG).ok(),
                ContextMenuAction::NewTextFile => IconImage::parse(MENU_NEW_TEXT_SVG).ok(),
                ContextMenuAction::Refresh => IconImage::parse(MENU_REFRESH_SVG).ok(),
                ContextMenuAction::SortByName => IconImage::parse(MENU_SORT_SVG).ok(),
                ContextMenuAction::OpenTerminalHere => IconImage::parse(MENU_TERMINAL_SVG).ok(),
                ContextMenuAction::WallpaperSettings => IconImage::parse(ICON_SETTINGS_SVG).ok(),
                _ => None,
            };
            MenuItem {
                action: *action,
                label,
                rect: Rect::new(
                    rect.x + 4,
                    rect.y + 4 + i as i32 * MENU_ITEM_H as i32,
                    MENU_W - 8,
                    MENU_ITEM_H,
                ),
                icon,
            }
        })
        .collect();
    ContextMenuState { rect, items }
}

fn draw_context_menu(canvas: &mut Canvas, theme: &Theme, menu: &ContextMenuState) {
    canvas.fill_material(
        menu.rect,
        sunlight_ui::Material::for_role(sunlight_ui::SurfaceRole::PopupOrMenu, theme)
            .with_radius(8),
    );
    for (i, entry) in menu.items.iter().enumerate() {
        let label = entry.label;
        let item = entry.rect;
        canvas.fill_rect(Rect::new(item.x, item.y, item.w, item.h), theme.panel_alt);
        if i == 0 {
            canvas.fill_rect(Rect::new(item.x, item.y, item.w, 1), theme.border);
        }
        if let Some(icon) = menu.items[i].icon {
            canvas.draw_icon(&icon, Rect::new(item.x + 4, item.y + 2, 16, 16));
        }
        let tw = measure_text(label, FontRole::UiRegular).w;
        let tx = (item.x + 24).min(item.x + item.w as i32 - tw as i32);
        draw_text_vcenter(
            canvas,
            label,
            tx,
            item.y,
            item.h,
            &TextStyle::new(FontRole::UiRegular, theme.text),
        );
    }
}

fn system_menu_rect(brand_zone: Rect, screen_w: u32) -> Rect {
    let height = SYSTEM_MENU_HEADER_H
        + SYSTEM_MENU_ROW_H * SYSTEM_MENU_ITEMS.len() as u32
        + (SYSTEM_MENU_PAD as u32 * 2);
    let max_x = screen_w as i32 - SYSTEM_MENU_W as i32 - TOP_PAD;
    Rect::new(
        brand_zone.x.clamp(TOP_PAD, max_x.max(TOP_PAD)),
        brand_zone.bottom() + SYSTEM_MENU_GAP_Y,
        SYSTEM_MENU_W,
        height,
    )
}

/// Clip a shell overlay rectangle to the desktop surface. The compositor
/// rejects out-of-bounds overlays, so an unclipped popup would silently stay
/// hidden behind application windows on small displays.
fn clip_overlay_rect(rect: Rect, screen_w: u32, screen_h: u32) -> Option<Rect> {
    let x = rect.x.max(0);
    let y = rect.y.max(0);
    let right = rect.right().min(screen_w as i32);
    let bottom = rect.bottom().min(screen_h as i32);
    if right <= x || bottom <= y {
        return None;
    }
    Some(Rect::new(x, y, (right - x) as u32, (bottom - y) as u32))
}

fn notif_panel_rect(cw: u32, ch: u32, presentation: PanelPresentation) -> Rect {
    let pw = NOTIF_CENTER_W.min(cw.saturating_sub(24));
    let ph = ch.saturating_sub(72).clamp(180, 520);
    let x = cw as i32 - pw as i32 - 12;
    let y = top_bar_rect(cw, presentation).bottom() + 8;
    Rect::new(x, y, pw, ph)
}

fn logout_confirm_rect(screen_w: u32, screen_h: u32) -> Rect {
    let dw = 240u32;
    let dh = 80u32;
    let x = (screen_w / 2) as i32 - (dw / 2) as i32;
    let y = (screen_h / 2) as i32 - (dh / 2) as i32;
    Rect::new(x, y, dw, dh)
}

fn system_menu_item_rect(menu: Rect, index: usize) -> Rect {
    Rect::new(
        menu.x + SYSTEM_MENU_PAD,
        menu.y + SYSTEM_MENU_HEADER_H as i32 + index as i32 * SYSTEM_MENU_ROW_H as i32,
        menu.w.saturating_sub((SYSTEM_MENU_PAD * 2) as u32),
        SYSTEM_MENU_ROW_H,
    )
}

fn system_menu_action_at(menu: Rect, point: Point) -> Option<SystemMenuAction> {
    SYSTEM_MENU_ITEMS
        .iter()
        .enumerate()
        .find(|(index, _)| system_menu_item_rect(menu, *index).contains(point))
        .map(|(_, (_, action))| *action)
}

fn draw_system_menu(canvas: &mut Canvas, theme: &Theme, menu: Rect, hovered: Option<usize>) {
    canvas.fill_material(
        menu,
        sunlight_ui::Material::for_role(sunlight_ui::SurfaceRole::PopupOrMenu, theme)
            .with_radius(10),
    );
    draw_text_vcenter(
        canvas,
        "SunlightOS",
        menu.x + 14,
        menu.y,
        SYSTEM_MENU_HEADER_H,
        &TextStyle::new(FontRole::UiBold, theme.accent),
    );
    canvas.hbar(
        menu.x + SYSTEM_MENU_PAD,
        menu.y + SYSTEM_MENU_HEADER_H as i32 - 1,
        menu.w.saturating_sub((SYSTEM_MENU_PAD * 2) as u32),
        1,
        theme.border,
    );

    for (index, (label, action)) in SYSTEM_MENU_ITEMS.iter().enumerate() {
        let row = system_menu_item_rect(menu, index);
        if hovered == Some(index) {
            canvas.fill_rounded_rect(row, 6, theme.accent.darken(165));
        }
        let icon = match action {
            SystemMenuAction::AboutComputer => IconImage::parse(ICON_COMPUTER_SVG).ok(),
            SystemMenuAction::AboutOs => IconImage::parse(ICON_ABOUT_SVG).ok(),
            SystemMenuAction::Devices => IconImage::parse(ICON_DEVICES_SVG).ok(),
            SystemMenuAction::Tasks => IconImage::parse(ICON_TASKS_SVG).ok(),
            SystemMenuAction::ControlPanel => IconImage::parse(ICON_SETTINGS_SVG).ok(),
        };
        if let Some(icon) = icon {
            canvas.draw_icon(&icon, Rect::new(row.x + 8, row.y + 8, 24, 24));
        }
        draw_text_vcenter(
            canvas,
            label,
            row.x + 42,
            row.y,
            row.h,
            &TextStyle::new(FontRole::UiRegular, theme.text),
        );
    }
}

fn icon_at(icons: &[DesktopIcon], p: Point) -> Option<usize> {
    icons.iter().position(|icon| icon.rect.contains(p))
}

fn menu_action_at(menu: &ContextMenuState, p: Point) -> Option<ContextMenuAction> {
    menu.items
        .iter()
        .find(|item| item.rect.contains(p))
        .map(|item| item.action)
}

fn copy_sanitized_ascii(bytes: &[u8], out: &mut [u8]) -> usize {
    let mut len = 0usize;
    for &b in bytes {
        match b {
            0 | b'\n' | b'\r' => break,
            0x20..=0x7e => {
                if len >= out.len() {
                    break;
                }
                out[len] = b;
                len += 1;
            }
            _ => {
                if len >= out.len() {
                    break;
                }
                out[len] = b'?';
                len += 1;
            }
        }
    }
    len
}

fn write_fallback_app_name(pid: u64, out: &mut [u8; RUNNING_NAME_BUF]) -> usize {
    let prefix = b"App-";
    let mut len = prefix.len();
    out[..len].copy_from_slice(prefix);
    let mut rev = [0u8; 20];
    let mut n = 0usize;
    let mut value = pid;
    if value == 0 {
        rev[n] = b'0';
        n += 1;
    } else {
        while value > 0 && n < rev.len() {
            rev[n] = b'0' + (value % 10) as u8;
            value /= 10;
            n += 1;
        }
    }
    for idx in (0..n).rev() {
        if len >= out.len() {
            break;
        }
        out[len] = rev[idx];
        len += 1;
    }
    len
}

fn normalize_icon_stem(name: &str) -> String {
    let mut stem = name.trim();
    if let Some(rest) = stem.strip_prefix("sunlight-") {
        stem = rest;
    } else if let Some(rest) = stem.strip_prefix("sunlight_") {
        stem = rest;
    }

    let mut out = String::with_capacity(stem.len());
    for ch in stem.chars() {
        let ch = ch.to_ascii_lowercase();
        match ch {
            'a'..='z' | '0'..='9' | '.' | '-' | '_' | '@' => out.push(ch),
            ' ' | '/' | '\\' | ':' | '+' | '=' | ',' | '(' | ')' | '[' | ']' => out.push('-'),
            _ => {}
        }
    }
    while out.starts_with('-') {
        out.remove(0);
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn build_icon_resolution_key(proc_name: Option<&str>, display_name: &str) -> String {
    let mut key = normalize_icon_stem(display_name);
    if let Some(proc_name) = proc_name {
        let proc_key = normalize_icon_stem(proc_name);
        if !proc_key.is_empty() {
            if !key.is_empty() {
                key.push('|');
            }
            key.push_str(&proc_key);
        }
    }
    key
}

fn parse_toml_string(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.starts_with('"') {
        let bare = trimmed.split('#').next().unwrap_or("").trim();
        return (!bare.is_empty()).then(|| String::from(bare));
    }

    let mut out = String::new();
    let mut escape = false;
    for ch in trimmed[1..].chars() {
        if escape {
            out.push(match ch {
                'n' => '\n',
                't' => '\t',
                '"' => '"',
                '\\' => '\\',
                other => other,
            });
            escape = false;
            continue;
        }
        match ch {
            '\\' => escape = true,
            '"' => return Some(out),
            other => out.push(other),
        }
    }
    None
}

fn parse_toml_key(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('"') {
        return parse_toml_string(trimmed);
    }
    Some(String::from(trimmed))
}

fn parse_desktop_icon_overrides(bytes: &[u8]) -> Vec<IconOverride> {
    let mut overrides = Vec::new();
    let Ok(text) = core::str::from_utf8(bytes) else {
        return overrides;
    };
    let mut in_icons = false;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_icons = matches!(line, "[icons]" | "[taskbar.icons]" | "[desktop.icons]");
            continue;
        }
        if !in_icons {
            continue;
        }
        let Some((raw_key, raw_value)) = line.split_once('=') else {
            continue;
        };
        let Some(key) = parse_toml_key(raw_key) else {
            continue;
        };
        let Some(icon_ref) = parse_toml_string(raw_value) else {
            continue;
        };
        let app_key = normalize_icon_stem(&key);
        if app_key.is_empty() || icon_ref.is_empty() {
            continue;
        }
        if let Some(existing) = overrides.iter_mut().find(|entry| entry.app_key == app_key) {
            existing.icon_ref.clear();
            existing.icon_ref.push_str(&icon_ref);
        } else {
            overrides.push(IconOverride { app_key, icon_ref });
        }
    }
    overrides
}

fn load_desktop_icon_overrides() -> Vec<IconOverride> {
    read_file_bytes(DESKTOP_CONFIG_PATH, 4096)
        .map(|bytes| parse_desktop_icon_overrides(&bytes))
        .unwrap_or_default()
}

fn icon_override_for<'a>(overrides: &'a [IconOverride], name: &str) -> Option<&'a str> {
    let key = normalize_icon_stem(name);
    if key.is_empty() {
        return None;
    }
    overrides
        .iter()
        .find(|entry| entry.app_key == key)
        .map(|entry| entry.icon_ref.as_str())
}

fn resolve_icon_ref(icon_ref: &str) -> Option<RunningIcon> {
    if icon_ref.starts_with('/') {
        return read_file_bytes(icon_ref.as_bytes(), 2 * 1024 * 1024).and_then(decode_runtime_icon);
    }
    if let Some(bytes) = resolve_icon_bytes(icon_ref) {
        if let Ok(img) = IconImage::parse(bytes) {
            return Some(RunningIcon::Static(img));
        }
    }
    try_load_runtime_icon(icon_ref).and_then(decode_runtime_icon)
}

fn resolve_icon_bytes(name: &str) -> Option<&'static [u8]> {
    let stem = normalize_icon_stem(name);
    match stem.as_str() {
        "terminal"
        | icon_name::TERMINAL
        | "xterm"
        | "konsole"
        | "alacritty"
        | "sunlight-terminal" => Some(ICON_TERMINAL_SVG),
        "calc" | "calculator" | icon_name::CALCULATOR | "kcalc" | "sunlight-calculator" => {
            Some(ICON_CALC_SVG)
        }
        "files"
        | "file-manager"
        | icon_name::FILE_MANAGER
        | "dolphin"
        | "org.kde.dolphin"
        | "nautilus"
        | "thunar"
        | "sunlight-files" => Some(ICON_FILES_SVG),
        "settings"
        | icon_name::SETTINGS
        | "systemsettings"
        | "system-settings"
        | "sunlight-settings" => Some(ICON_SETTINGS_SVG),
        "folder" | "home" | "folder-home" => Some(ICON_FOLDER_SVG),
        "computer" | "desktop-computer" => Some(ICON_COMPUTER_SVG),
        "drive" | icon_name::DRIVE | "disk" => Some(ICON_DRIVE_SVG),
        "sunlight-writer" | "writer" | "libreoffice-writer" => Some(ICON_WRITER_SVG),
        "text"
        | icon_name::TEXT_GENERIC
        | "editor"
        | "text-editor"
        | "accessories-text-editor"
        | "notes"
        | "sunlight-edit"
        | "sunlight-text"
        | "kate" => Some(ICON_TEXT_EDITOR_SVG),
        "calendar" | "sunlight-calendar" => Some(ICON_CALENDAR_SVG),
        "clock" | "sunlight-clock" => Some(ICON_CLOCK_SVG),
        "sunlight-docview" | "docview" | "document-viewer" => Some(ICON_DOCUMENT_VIEWER_SVG),
        "melody-mina" | "melody" | "music-player" => Some(ICON_MELODY_MINA_SVG),
        "sunlight-empires" | "empires" => Some(ICON_EMPIRES_SVG),
        "silicon-echoes" | "silicon" => Some(ICON_SILICON_ECHOES_SVG),
        "rappid-rabbit" | "rabbit" | "internet-web-browser" | "web-browser" => {
            Some(ICON_GENERIC_APP_SVG)
        }
        "sunlight-api-lab" | "api-lab" | "apifox" => Some(ICON_API_LAB_SVG),
        "runner" | "run" | "system-run" => Some(ICON_RUNNER_SVG),
        "tasks" | "task-manager" | "ksysguard" | "sunlight-tasks" => Some(ICON_TASKS_SVG),
        "bench" | "sunlight-bench" | "cpu-x" => Some(ICON_BENCH_SVG),
        "generic-app" | "app" | "application" | "applications-system" | "windows" => {
            Some(ICON_GENERIC_APP_SVG)
        }
        _ => None,
    }
}

fn is_generated_app_name(stem: &str) -> bool {
    stem.strip_prefix("app-")
        .map(|suffix| !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit()))
        .unwrap_or(false)
}

fn try_load_runtime_icon(name: &str) -> Option<Vec<u8>> {
    let stem = normalize_icon_stem(name);
    if stem.is_empty() || is_generated_app_name(&stem) {
        return None;
    }

    let mut path = [0u8; 160];
    let candidates = [name, stem.as_str()];
    let categories = [
        icon_category::APPS,
        icon_category::PLACES,
        icon_category::MIMETYPES,
        icon_category::DEVICES,
        icon_category::PREFERENCES,
        icon_category::ACTIONS,
    ];
    let sizes = [48u32, 32, 16];

    for candidate in candidates {
        for &category in &categories {
            for &size in &sizes {
                let len = icon_theme::icon_path(category, size, candidate, &mut path);
                if len == 0 {
                    continue;
                }
                if let Some(bytes) = read_file_bytes(&path[..len], 2 * 1024 * 1024) {
                    if !bytes.is_empty() {
                        return Some(bytes);
                    }
                }
            }
        }
    }
    None
}

fn resolve_running_icon(
    proc_name: Option<&str>,
    display_name: &str,
    overrides: &[IconOverride],
) -> Option<RunningIcon> {
    for candidate in [proc_name, Some(display_name)].into_iter().flatten() {
        if let Some(icon_ref) = icon_override_for(overrides, candidate) {
            if let Some(icon) = resolve_icon_ref(icon_ref) {
                return Some(icon);
            }
        }
    }

    for candidate in [proc_name, Some(display_name)].into_iter().flatten() {
        if let Some(bytes) = resolve_icon_bytes(candidate) {
            if let Ok(img) = IconImage::parse(bytes) {
                return Some(RunningIcon::Static(img));
            }
        }
    }

    for candidate in [proc_name, Some(display_name)].into_iter().flatten() {
        if let Some(bytes) = try_load_runtime_icon(candidate) {
            return decode_runtime_icon(bytes);
        }
    }

    if let Some(bytes) = resolve_icon_bytes("generic-app") {
        if let Ok(img) = IconImage::parse(bytes) {
            return Some(RunningIcon::Static(img));
        }
    }
    if let Some(bytes) = try_load_runtime_icon("generic-app") {
        return decode_runtime_icon(bytes);
    }
    Some(RunningIcon::Missing)
}

// ---------------------------------------------------------------------------
// Bottom bar layout
// ---------------------------------------------------------------------------

/// Compute y coordinate of the top of the bottom clusters.
pub(crate) fn bot_y(screen_h: u32) -> i32 {
    screen_h as i32 - SgpMsg::DESKTOP_DOCK_RESERVED_H as i32
}

fn dock_cluster_width(count: usize) -> u32 {
    if count == 0 {
        return CLUSTER_PAD as u32 * 2;
    }
    CLUSTER_PAD as u32 * 2
        + count as u32 * ICON_BTN
        + (count.saturating_sub(1) as u32) * ICON_GAP as u32
}

/// Click zones for the independent controls in the bottom-left cluster.
#[derive(Clone, Copy)]
struct BottomLeftZones {
    overview: Rect,
    sidebar: Rect,
    settings: Rect,
}

fn bottom_left_cluster_width() -> u32 {
    CLUSTER_PAD as u32 * 2 + OVERVIEW_BTN + ICON_BTN * 2 + ICON_GAP as u32 * 2
}

/// Bottom-right shelf: Trash + Search side by side.
fn bot_right_cluster_width() -> u32 {
    CLUSTER_PAD as u32 * 2 + SEARCH_BTN * 2 + ICON_GAP as u32
}

fn search_cluster_width() -> u32 {
    // Kept as an alias for layout math that reserved room for the right shelf.
    bot_right_cluster_width()
}

/// Click zones for the independent controls in the bottom-right cluster.
#[derive(Clone, Copy)]
struct BottomRightZones {
    trash: Rect,
    search: Rect,
}

/// Draw the bottom-left cluster: overview | sidebar | settings.
///
/// Overview toggles the compact Workspace Switcher; Sidebar and Settings are
/// independent controls with mutual-exclusion handled in the shell.
fn draw_bot_left(
    canvas: &mut Canvas,
    theme: &Theme,
    by: i32,
    dock: &DockTheme,
    settings_app: &DockAppState,
    settings_hover: bool,
    sidebar_open: bool,
    overview_open: bool,
    now: u64,
) -> BottomLeftZones {
    let cluster_w = bottom_left_cluster_width();
    let cluster = Rect::new(TOP_PAD, by, cluster_w, BOT_H);
    draw_dock_surface(canvas, theme, cluster, RADIUS);

    let mut cx = cluster.x + CLUSTER_PAD;
    let overview_cell = Rect::new(
        cx,
        cluster.y + (BOT_H as i32 - OVERVIEW_BTN as i32) / 2,
        OVERVIEW_BTN,
        OVERVIEW_BTN,
    );
    // Match the Sidebar's icon-only treatment exactly. The 40×40 cell remains
    // the generous workspace hit target; the shared dock glyph scale keeps the
    // overview visually balanced with neighboring icons. Open is communicated
    // solely by the established orange icon tint.
    draw_icon_btn(
        canvas,
        overview_cell,
        &OVERVIEW_ROWS,
        theme,
        overview_open,
        false,
    );
    cx += OVERVIEW_BTN as i32 + ICON_GAP;

    let sidebar_cell = Rect::new(
        cx,
        cluster.y + (BOT_H as i32 - ICON_BTN as i32) / 2,
        ICON_BTN,
        ICON_BTN,
    );
    draw_icon_btn(
        canvas,
        sidebar_cell,
        &SIDEBAR_ROWS,
        theme,
        sidebar_open,
        false,
    );
    cx += ICON_BTN as i32 + ICON_GAP;

    let settings_cell = Rect::new(
        cx,
        cluster.y + (BOT_H as i32 - ICON_BTN as i32) / 2,
        ICON_BTN,
        ICON_BTN,
    );
    draw_app_button(
        canvas,
        settings_cell,
        theme,
        dock,
        &SETTINGS_ROWS,
        settings_app,
        settings_hover,
        now,
    );
    BottomLeftZones {
        overview: overview_cell,
        sidebar: sidebar_cell,
        settings: settings_cell,
    }
}

/// Pixel-art fallback glyphs for pinned dock apps (used only if TGA parse fails).
fn dock_fallback_rows(app_id: AppId) -> &'static [u16; 16] {
    match app_id {
        AppId::Files => &FOLDER_ROWS,
        AppId::Terminal | AppId::Chronos => &TERMINAL_ROWS,
        AppId::Calendar => &CALENDAR_ROWS,
        AppId::Calculator => &CALC_ROWS,
        AppId::TextEditor | AppId::Writer => &TERMINAL_ROWS,
        AppId::RappidRabbit => &GRID_ROWS,
        _ => &FOLDER_ROWS,
    }
}

/// Draw the bottom-center dock and return `(launcher_rect, pinned_cells)`.
/// `launcher_rect` is the grid icon that toggles the Start Menu; `menu_open`
/// draws it highlighted. Pinned apps are ordered by [`DOCK_PINNED`].
fn draw_bot_center(
    canvas: &mut Canvas,
    theme: &Theme,
    by: i32,
    screen_w: u32,
    hover: Option<usize>,
    running_hover: Option<usize>,
    dock: DockTheme,
    _sym: SymbolTheme,
    pinned_apps: &[&DockAppState; DOCK_PINNED_COUNT],
    running_apps: &[RunningAppEntry],
    running_zones: &mut Vec<(Rect, u64)>,
    menu_open: bool,
    launcher_hover: bool,
    _rtl: bool,
    now: u64,
) -> (Rect, [Rect; DOCK_PINNED_COUNT]) {
    // 1 launcher + N pinned apps
    let fixed_count = 1 + DOCK_PINNED_COUNT;
    let fixed_w = dock_cluster_width(fixed_count);
    let mut running_total_w = 0u32;
    for entry in running_apps {
        running_total_w = running_total_w.saturating_add(entry.cell_w);
    }
    if !running_apps.is_empty() {
        running_total_w = running_total_w.saturating_add(
            ICON_GAP as u32
                + (running_apps.len().saturating_sub(1) as u32) * ICON_GAP as u32
                + CLUSTER_PAD as u32,
        );
    }
    let total_w = fixed_w.saturating_add(running_total_w);
    let min_x = TOP_PAD + bottom_left_cluster_width() as i32 + 8;
    let max_x = screen_w as i32 - TOP_PAD - search_cluster_width() as i32 - 8 - total_w as i32;
    let cx_start = ((screen_w as i32 - total_w as i32) / 2).clamp(min_x, max_x.max(min_x));
    let cluster = Rect::new(cx_start, by, total_w, BOT_H);
    draw_dock_surface(canvas, theme, cluster, RADIUS);

    let mut x = cluster.x + CLUSTER_PAD;
    let mut clickable = [Rect::new(0, 0, 0, 0); DOCK_PINNED_COUNT];
    let mut launcher_rect = Rect::new(0, 0, 0, 0);

    // Slot 0: Start Menu grid
    {
        let cell = Rect::new(
            x,
            cluster.y + (BOT_H as i32 - ICON_BTN as i32) / 2,
            ICON_BTN,
            ICON_BTN,
        );
        launcher_rect = cell;
        if menu_open || launcher_hover {
            canvas.fill_rounded_rect(cell, 5, theme.panel_alt);
            canvas.stroke_rounded_rect(cell, 5, 1, theme.accent);
        }
        // Four application tiles stay crisp at the actual panel size and do
        // not depend on a theme's generic hamburger/menu raster asset.
        let size = (cell.w * 5 / 16).max(2);
        let gap = (cell.w / 12).max(2);
        let extent = size * 2 + gap;
        let left = cell.x + (cell.w - extent) as i32 / 2;
        let top = cell.y + (cell.h - extent) as i32 / 2;
        for row in 0..2 {
            for column in 0..2 {
                canvas.fill_rounded_rect(
                    Rect::new(
                        left + column * (size + gap) as i32,
                        top + row * (size + gap) as i32,
                        size,
                        size,
                    ),
                    (size / 5).max(1),
                    theme.text,
                );
            }
        }
        x += ICON_BTN as i32 + ICON_GAP;
    }

    // Slots 1..N: pinned apps in DOCK_PINNED order
    for (i, app) in pinned_apps.iter().enumerate() {
        let cell = Rect::new(
            x,
            cluster.y + (BOT_H as i32 - ICON_BTN as i32) / 2,
            ICON_BTN,
            ICON_BTN,
        );
        let is_hover = hover.map(|h| h == i).unwrap_or(false);
        draw_app_button(
            canvas,
            cell,
            theme,
            &dock,
            dock_fallback_rows(app.app_id),
            app,
            is_hover,
            now,
        );
        clickable[i] = cell;
        if i + 1 < DOCK_PINNED_COUNT {
            x += ICON_BTN as i32 + ICON_GAP;
        } else {
            x += ICON_BTN as i32;
        }
    }
    if !running_apps.is_empty() {
        x += ICON_GAP as i32;
        for (i, entry) in running_apps.iter().enumerate() {
            let cell_w = entry.cell_w;
            let cell = Rect::new(
                x,
                cluster.y + (BOT_H as i32 - ICON_BTN as i32) / 2,
                cell_w,
                ICON_BTN,
            );
            draw_running_app_button(
                canvas,
                cell,
                theme,
                entry,
                running_hover.map_or(false, |h| h == i),
                now,
            );
            if let Some(zone) = running_zones.get_mut(i) {
                *zone = (cell, entry.win_id);
            } else {
                running_zones.push((cell, entry.win_id));
            }
            if i + 1 < running_apps.len() {
                x += cell_w as i32 + ICON_GAP as i32;
            } else {
                x += cell_w as i32;
            }
        }
    }
    running_zones.truncate(running_apps.len());
    (launcher_rect, clickable)
}

impl VortexShell {
    fn draw_datetime_tooltip(&mut self, canvas: &mut Canvas, theme: &Theme, _cw: u32, _ch: u32) {
        // Build lines with safe fallbacks
        let loc_str = core::str::from_utf8(&self.locale[..self.locale_len.min(47)])
            .unwrap_or("C.UTF-8")
            .trim_end_matches('\0');
        let tz_str = if self.tz_id_len > 0 {
            core::str::from_utf8(&self.tz_id[..self.tz_id_len.min(47)])
                .unwrap_or("UTC")
                .trim_end_matches('\0')
        } else {
            "UTC"
        };
        let tz_disp = if tz_str.eq_ignore_ascii_case("utc") || tz_str.is_empty() {
            "UTC"
        } else {
            tz_str
        };

        let line1 = if let Some(time) = self.status_time {
            // long form using locale helpers
            let dt = sunlight_locale::SimpleDateTime {
                year: time.year as i32,
                month: time.month,
                day: time.day,
                hour: time.hour,
                minute: time.minute,
                second: time.second,
                weekday_iso: time.weekday_iso,
            };
            let long_date = sunlight_locale::format_long_date(&dt, loc_str);
            let long_time = alloc::format!(
                "{:02}:{:02}:{:02} {}",
                time.hour,
                time.minute,
                time.second,
                if time.hour >= 12 { "PM" } else { "AM" }
            );
            alloc::format!("{} {}", long_date, long_time)
        } else {
            String::from("Date/time unavailable")
        };

        let l2 = alloc::format!("Timezone: {}", tz_disp);
        let l3 = alloc::format!("Locale: {}", loc_str);
        let l4 = alloc::format!("LC_TIME: {}", loc_str);

        let lines: [&str; 4] = [&line1, &l2, &l3, &l4];

        let mut w = 0u32;
        for &ln in &lines {
            w = w.max(measure_text(ln, FontRole::UiSmall).w);
        }
        w = w.saturating_add(16);
        let h = 18 * 4 + 10;
        let x = (self.datetime_zone.x + self.datetime_zone.w as i32 / 2 - w as i32 / 2).max(8);
        let y = self.datetime_zone.bottom() + 4;

        let r = Rect::new(x, y, w, h as u32);
        canvas.fill_material(
            r,
            sunlight_ui::Material::for_role(sunlight_ui::SurfaceRole::Tooltip, theme)
                .with_radius(6),
        );

        let mut ty = y + 6;
        for &ln in &lines {
            draw_text_vcenter(
                canvas,
                ln,
                x + 8,
                ty,
                16,
                &TextStyle::new(FontRole::UiSmall, theme.text),
            );
            ty += 16;
        }
    }

    /// Draws the full (untruncated) window title above a running-app cell
    /// after the pointer has dwelt on it. Mirrors the datetime tooltip style
    /// but single-line and anchored to the hovered cell rather than the bar.
    fn draw_running_tooltip(&self, canvas: &mut Canvas, theme: &Theme, idx: usize, cw: u32) {
        let Some(&(cell, _win_id)) = self.running_zones.get(idx) else {
            return;
        };
        let Some(entry) = self.running_apps.get(idx) else {
            return;
        };
        let title = entry.display_name.as_str();
        if title.is_empty() {
            return;
        }

        let pad = 4i32;
        let text_w = measure_text(title, FontRole::UiSmall).w as i32;
        let w = text_w + pad * 2;
        let h = 18u32;

        // Centered on the cell, 8px above its top edge.
        let cx = cell.x + cell.w as i32 / 2;
        let mut x = cx - w / 2;
        let y = (cell.y - h as i32 - 8).max(2);

        // Clamp horizontally into the screen so long titles stay on-screen.
        if x < 2 {
            x = 2;
        } else if x + w > cw as i32 - 2 {
            x = cw as i32 - w - 2;
        }

        let r = Rect::new(x, y, w as u32, h);
        canvas.fill_material(
            r,
            sunlight_ui::Material::for_role(sunlight_ui::SurfaceRole::Tooltip, theme)
                .with_radius(2),
        );
        draw_text_vcenter(
            canvas,
            title,
            x + pad,
            y,
            h,
            &TextStyle::new(FontRole::UiSmall, theme.text),
        );
    }

    fn draw_calendar_popover(&mut self, canvas: &mut Canvas, theme: &Theme, cw: u32, _ch: u32) {
        let panel = self.calendar_popover_rect(cw);
        let x = panel.x;
        let y = panel.y;
        let pw = panel.w;
        canvas.fill_material(
            panel,
            sunlight_ui::Material::for_role(sunlight_ui::SurfaceRole::PopupOrMenu, theme)
                .with_radius(8),
        );

        let mon_name = sunlight_locale::month_name(self.cal_view_month, true, "en_US.UTF-8");
        let header = alloc::format!("{} {}", mon_name, self.cal_view_year);
        draw_text_vcenter(
            canvas,
            &header,
            x + 12,
            y + 4,
            20,
            &TextStyle::new(FontRole::UiMedium, theme.text),
        );

        let mut hx = x + 12;
        let cell = pw.saturating_sub(24) / 7;
        for &wd in &["S", "M", "T", "W", "T", "F", "S"] {
            draw_text_vcenter(
                canvas,
                wd,
                hx + 12,
                y + 26,
                14,
                &TextStyle::new(FontRole::UiSmall, theme.text_muted),
            );
            hx += cell as i32;
        }

        let grid_y = y + 44;
        let offset = cal_weekday_sun0(self.cal_view_year, self.cal_view_month, 1);
        let dim = cal_days_in_month(self.cal_view_year, self.cal_view_month);
        let today_d = self.status_time.map_or(0, |time| {
            if self.cal_view_month == time.month && self.cal_view_year == time.year {
                time.day
            } else {
                0
            }
        });
        for idx in 0..CAL_POPUP_DAYS {
            let row = idx / 7;
            let col = idx % 7;
            let gx = x + 12 + col as i32 * cell as i32;
            let cell_r = Rect::new(gx, grid_y + row as i32 * 22, cell - 4, 20);
            if idx < offset {
                continue;
            }
            let day = (idx - offset + 1) as u8;
            if day > dim {
                continue;
            }
            let is_selected = day == self.cal_selected_day;
            let is_today = day == today_d;
            if is_selected {
                canvas.fill_rounded_rect(cell_r, 4, theme.accent);
            } else if is_today {
                canvas.fill_rounded_rect(cell_r, 4, theme.panel_alt);
                canvas.stroke_rounded_rect(cell_r, 4, 1, theme.accent);
            } else if self.cal_hover_day == Some(day) {
                canvas.fill_rounded_rect(cell_r, 4, theme.panel_alt);
            }
            let s = alloc::format!("{}", day);
            draw_text_vcenter(
                canvas,
                &s,
                gx + (cell_r.w as i32 - measure_text(&s, FontRole::UiSmall).w as i32) / 2,
                cell_r.y,
                cell_r.h,
                &TextStyle::new(
                    FontRole::UiSmall,
                    if is_selected {
                        theme.text_on_accent
                    } else {
                        theme.text
                    },
                ),
            );
            if self.cal_event_days[idx] {
                canvas.fill_rounded_rect(
                    Rect::new(cell_r.right() - 8, cell_r.bottom() - 6, 4, 4),
                    2,
                    if is_selected {
                        theme.text_on_accent
                    } else {
                        theme.accent
                    },
                );
            }
        }

        let list_y = y + 184;
        canvas.hbar(x + 12, list_y - 8, pw - 24, 1, theme.border);
        let selected_date = format_cal_date(
            self.cal_view_year,
            self.cal_view_month,
            self.cal_selected_day,
        );
        draw_text_vcenter(
            canvas,
            &selected_date,
            x + 12,
            list_y - 4,
            18,
            &TextStyle::new(FontRole::UiSmall, theme.text_muted),
        );

        // Clip agenda content above the fixed footer. Rows use local coordinates
        // so long titles and short screens cannot paint over the button or desktop.
        let agenda_y = list_y + 18;
        let agenda_h = (panel.bottom() - 36 - agenda_y).max(0) as u32;
        if agenda_h > 0 {
            let mut agenda = canvas.sub_canvas(Rect::new(x + 12, agenda_y, pw - 24, agenda_h));
            let mut rows: Vec<(String, String)> = Vec::new();
            if self.cal_last_loaded_key_len == 0 {
                rows.push((String::new(), String::from("Loading agenda…")));
            } else {
                for event in self.cal_selected_events.iter().take(3) {
                    rows.push((event.time.clone(), event.title.clone()));
                }
                for task in self.cal_selected_tasks.iter().take(CAL_POPUP_TASKS) {
                    let marker = if task.status == sunlight_reminders::TaskStatus::Done {
                        "Done"
                    } else {
                        "Task"
                    };
                    rows.push((
                        task.due_time.clone(),
                        alloc::format!("{} · {}", marker, task.title),
                    ));
                }
                for reminder in self.cal_selected_reminders.iter().take(CAL_POPUP_REMINDERS) {
                    rows.push((
                        reminder.reminder_time.clone(),
                        alloc::format!("Reminder · {}", reminder.title),
                    ));
                }
                if rows.is_empty() {
                    rows.push((String::new(), String::from("Nothing planned for this day")));
                }
            }
            let capacity = (agenda_h / 26) as usize;
            let more = rows.len() > capacity
                || self.cal_selected_events.len() > 3
                || self.cal_selected_tasks.len() > CAL_POPUP_TASKS
                || self.cal_selected_reminders.len() > CAL_POPUP_REMINDERS;
            let shown = if more {
                capacity.saturating_sub(1)
            } else {
                capacity
            };
            for (idx, (label, title)) in rows.iter().take(shown).enumerate() {
                let row = Rect::new(0, idx as i32 * 26, pw - 24, 24);
                agenda.fill_rounded_rect(row, 5, theme.panel_alt);
                draw_text_vcenter(
                    &mut agenda,
                    label,
                    6,
                    row.y,
                    row.h,
                    &TextStyle::new(FontRole::UiSmall, theme.accent),
                );
                let title_x = if label.is_empty() { 6 } else { 62 };
                draw_text_vcenter(
                    &mut agenda,
                    &ellipsize_label(title, 29),
                    title_x,
                    row.y,
                    row.h,
                    &TextStyle::new(FontRole::UiSmall, theme.text),
                );
            }
            if more && capacity > 0 {
                draw_text_vcenter(
                    &mut agenda,
                    "More in Calendar…",
                    6,
                    shown as i32 * 26,
                    24,
                    &TextStyle::new(FontRole::UiSmall, theme.text_muted),
                );
            }
        }

        let btn_y = panel.bottom() - 26;
        let btn_r = Rect::new(x + 12, btn_y, pw - 24, 20);
        self.cal_popup_open_btn = btn_r;
        canvas.fill_rounded_rect(btn_r, 4, theme.accent);
        draw_text_vcenter(
            canvas,
            "Open Calendar",
            btn_r.x
                + ((btn_r.w as i32 - measure_text("Open Calendar", FontRole::UiSmall).w as i32)
                    / 2),
            btn_r.y,
            btn_r.h,
            &TextStyle::new(FontRole::UiSmall, theme.text_on_accent),
        );
    }

    fn calendar_popover_rect(&self, cw: u32) -> Rect {
        let pw = 300u32.min(cw.saturating_sub(16));
        let y = self.datetime_zone.bottom() + 8;
        let ph = 440u32.min(self.screen_h.saturating_sub(y.max(0) as u32 + 12));
        let cx = self.datetime_zone.x + self.datetime_zone.w as i32 / 2;
        let x = (cx - pw as i32 / 2)
            .max(8)
            .min(cw.saturating_sub(pw + 8) as i32);
        Rect::new(x, y, pw, ph)
    }

    fn calendar_day_at_point(&self, point: Point, cw: u32) -> Option<u8> {
        let panel = self.calendar_popover_rect(cw);
        let grid_x = panel.x + 12;
        let grid_y = panel.y + 44;
        if point.x < grid_x || point.y < grid_y {
            return None;
        }
        let cell = panel.w.saturating_sub(24) / 7;
        if cell == 0 || !panel.contains(point) {
            return None;
        }
        let col = (point.x - grid_x) / cell as i32;
        let row = (point.y - grid_y) / 22;
        if col < 0 || col >= 7 || row < 0 || row >= 6 {
            return None;
        }
        let idx = row as usize * 7 + col as usize;
        let offset = cal_weekday_sun0(self.cal_view_year, self.cal_view_month, 1);
        if idx < offset {
            return None;
        }
        let day = (idx - offset + 1) as u8;
        if day == 0 || day > cal_days_in_month(self.cal_view_year, self.cal_view_month) {
            None
        } else {
            Some(day)
        }
    }

    fn network_popover_rect(&self, cw: u32, ch: u32) -> Rect {
        let pw = 292u32.min(cw.saturating_sub(16));
        let ph = 194u32.min(ch.saturating_sub(TOP_H + 20));
        let preferred_x = self.net_zone.right() - pw as i32;
        let min_x = if self.top_panel_presentation.integrated() {
            8
        } else {
            TOP_PAD
        };
        let max_x = (cw as i32 - pw as i32 - min_x).max(min_x);
        let x = preferred_x.clamp(min_x, max_x);
        let top = top_bar_rect(cw, self.top_panel_presentation).bottom() + 8;
        let max_y = (ch as i32 - ph as i32 - 8).max(top);
        Rect::new(x, top.min(max_y), pw, ph)
    }

    fn sound_popover_rect(&self, cw: u32, ch: u32) -> Rect {
        let pw = 292u32.min(cw.saturating_sub(16));
        let ph = 168u32.min(ch.saturating_sub(TOP_H + 20));
        let preferred_x = self.sound_zone.right() - pw as i32;
        let min_x = if self.top_panel_presentation.integrated() {
            8
        } else {
            TOP_PAD
        };
        let max_x = (cw as i32 - pw as i32 - min_x).max(min_x);
        let x = preferred_x.clamp(min_x, max_x);
        let top = top_bar_rect(cw, self.top_panel_presentation).bottom() + 8;
        let max_y = (ch as i32 - ph as i32 - 8).max(top);
        Rect::new(x, top.min(max_y), pw, ph)
    }

    fn draw_sound_popover(&mut self, canvas: &mut Canvas, theme: &Theme, cw: u32, ch: u32) {
        let panel = self.sound_popover_rect(cw, ch);
        canvas.fill_material(
            panel,
            sunlight_ui::Material::for_role(sunlight_ui::SurfaceRole::PopupOrMenu, theme)
                .with_radius(8),
        );
        let icon = match self.audio.icon {
            VolumeIconKind::High => self.symbols.volume_up.or(self.symbols.volume_down),
            VolumeIconKind::Medium | VolumeIconKind::Low => self.symbols.volume_down,
            VolumeIconKind::Off | VolumeIconKind::Unavailable => {
                self.symbols.volume_off.or(self.symbols.volume_mute)
            }
        };
        let icon_rect = Rect::new(panel.x + 14, panel.y + 12, 18, 18);
        if let Some(tga) = icon {
            canvas.draw_icon_tinted(&tga, icon_rect, theme.text);
        }
        draw_text_vcenter(
            canvas,
            "Sound",
            panel.x + 40,
            panel.y + 8,
            24,
            &TextStyle::new(FontRole::UiMedium, theme.text),
        );

        self.sound_slider.rect =
            Rect::new(panel.x + 40, panel.y + 40, panel.w.saturating_sub(96), 24);
        self.sound_slider.draw(canvas, theme);
        let pct = alloc::format!("{}%", self.sound_slider.value);
        draw_text_vcenter(
            canvas,
            &pct,
            panel.right() - 48,
            panel.y + 40,
            24,
            &TextStyle::new(FontRole::UiMedium, theme.text),
        );

        draw_text_vcenter(
            canvas,
            "Output",
            panel.x + 14,
            panel.y + 72,
            18,
            &TextStyle::new(FontRole::UiSmall, theme.text_dim),
        );
        draw_text_vcenter(
            canvas,
            self.audio.device_name(),
            panel.x + 14,
            panel.y + 90,
            20,
            &TextStyle::new(FontRole::UiRegular, theme.text),
        );

        self.sound_settings_btn = Rect::new(
            panel.x + 12,
            panel.bottom() - 40,
            panel.w.saturating_sub(24),
            28,
        );
        canvas.fill_rounded_rect(
            self.sound_settings_btn,
            6,
            if self.sound_settings_focused {
                theme.accent.darken(40)
            } else {
                theme.panel_alt
            },
        );
        draw_text_vcenter(
            canvas,
            "Sound Settings >",
            self.sound_settings_btn.x + 10,
            self.sound_settings_btn.y,
            self.sound_settings_btn.h,
            &TextStyle::new(FontRole::UiMedium, theme.text),
        );
    }

    fn draw_network_popover(&mut self, canvas: &mut Canvas, theme: &Theme, cw: u32, ch: u32) {
        let panel = self.network_popover_rect(cw, ch);
        canvas.fill_material(
            panel,
            sunlight_ui::Material::for_role(sunlight_ui::SurfaceRole::PopupOrMenu, theme)
                .with_radius(8),
        );

        let icon_rect = Rect::new(panel.x + 14, panel.y + 12, 18, 18);
        let icon_tint = match self.network.indicator {
            NetworkIndicatorState::Connected => theme.ok,
            NetworkIndicatorState::Configuring => theme.accent,
            NetworkIndicatorState::Disconnected => theme.text_dim,
            NetworkIndicatorState::Error => theme.warn,
        };
        if let Some(icon) = self.symbols.lan {
            canvas.draw_icon_tinted(&icon, icon_rect, icon_tint);
        }
        draw_text_vcenter(
            canvas,
            "Network",
            panel.x + 40,
            panel.y + 8,
            24,
            &TextStyle::new(FontRole::UiMedium, theme.text),
        );

        let state_label = match self.network.popover_state {
            NetworkPopoverState::Connected => "Connected",
            NetworkPopoverState::Configuring => "Configuring",
            NetworkPopoverState::CableDisconnected => "Cable disconnected",
            NetworkPopoverState::Unavailable => "Unavailable",
            NetworkPopoverState::ServiceUnavailable => "Network service unavailable",
            NetworkPopoverState::Error => "Error",
        };
        let state_fill = match self.network.popover_state {
            NetworkPopoverState::Connected => theme.ok.darken(52),
            NetworkPopoverState::Configuring => theme.accent.darken(44),
            NetworkPopoverState::CableDisconnected | NetworkPopoverState::Unavailable => {
                theme.panel_alt
            }
            NetworkPopoverState::ServiceUnavailable | NetworkPopoverState::Error => {
                theme.warn.darken(58)
            }
        };
        let state_color = match self.network.popover_state {
            NetworkPopoverState::Connected => theme.ok,
            NetworkPopoverState::Configuring => theme.accent_hover,
            NetworkPopoverState::CableDisconnected | NetworkPopoverState::Unavailable => {
                theme.text_dim
            }
            NetworkPopoverState::ServiceUnavailable | NetworkPopoverState::Error => theme.warn,
        };
        let state_w = measure_text(state_label, FontRole::UiSmall).w as i32 + 16;
        let state_rect = Rect::new(
            panel.right() - state_w - 12,
            panel.y + 10,
            state_w as u32,
            20,
        );
        canvas.fill_rounded_rect(state_rect, 6, state_fill);
        draw_text_vcenter(
            canvas,
            state_label,
            state_rect.x + 8,
            state_rect.y,
            state_rect.h,
            &TextStyle::new(FontRole::UiSmall, state_color),
        );

        let card = Rect::new(panel.x + 12, panel.y + 42, panel.w.saturating_sub(24), 104);
        canvas.fill_rounded_rect(card, 8, theme.panel_alt);
        canvas.stroke_rounded_rect(card, 8, 1, theme.border);
        draw_text_vcenter(
            canvas,
            "Ethernet",
            card.x + 12,
            card.y + 8,
            20,
            &TextStyle::new(FontRole::UiMedium, theme.text),
        );
        draw_text_vcenter(
            canvas,
            state_label,
            card.x + 12,
            card.y + 30,
            20,
            &TextStyle::new(FontRole::UiRegular, state_color),
        );

        let mut line_y = card.y + 54;
        if let Some(summary) = self.network.summary {
            if summary.has_interface() {
                draw_text_vcenter(
                    canvas,
                    summary.interface_name(),
                    card.x + 12,
                    line_y,
                    16,
                    &TextStyle::new(FontRole::UiSmall, theme.text_dim),
                );
                line_y += 16;
            }
            if let Some((address, prefix)) = summary.ipv4_address {
                let text = alloc::format!(
                    "{}.{}.{}.{}/{}",
                    address[0],
                    address[1],
                    address[2],
                    address[3],
                    prefix
                );
                draw_text_vcenter(
                    canvas,
                    &text,
                    card.x + 12,
                    line_y,
                    16,
                    &TextStyle::new(FontRole::UiSmall, theme.text),
                );
                line_y += 16;
            } else if matches!(self.network.popover_state, NetworkPopoverState::Configuring) {
                let text = match summary.configuration_mode as u64 {
                    1 => "DHCP",
                    2 => "Static",
                    _ => "Waiting for address",
                };
                draw_text_vcenter(
                    canvas,
                    text,
                    card.x + 12,
                    line_y,
                    16,
                    &TextStyle::new(FontRole::UiSmall, theme.text),
                );
                line_y += 16;
            }
            if let Some(gateway) = summary.gateway {
                let text = alloc::format!(
                    "Gateway {}.{}.{}.{}",
                    gateway[0],
                    gateway[1],
                    gateway[2],
                    gateway[3]
                );
                draw_text_vcenter(
                    canvas,
                    &text,
                    card.x + 12,
                    line_y,
                    16,
                    &TextStyle::new(FontRole::UiSmall, theme.text_dim),
                );
            } else if summary.has_interface() {
                let text = match summary.configuration_mode as u64 {
                    1 => Some("DHCP"),
                    2 => Some("Static"),
                    _ => None,
                };
                if let Some(text) = text {
                    draw_text_vcenter(
                        canvas,
                        text,
                        card.x + 12,
                        line_y,
                        16,
                        &TextStyle::new(FontRole::UiSmall, theme.text_dim),
                    );
                }
            }
        } else {
            draw_text_vcenter(
                canvas,
                state_label,
                card.x + 12,
                line_y,
                16,
                &TextStyle::new(FontRole::UiSmall, theme.text_dim),
            );
        }

        if self.network.stale {
            draw_text_vcenter(
                canvas,
                "Stale",
                card.right() - 40,
                card.y + 8,
                16,
                &TextStyle::new(FontRole::UiSmall, theme.warn),
            );
        } else if let Some(error) = self.network.last_error {
            let detail = match error {
                SnapshotError::ServiceUnavailable => "Network service unavailable",
                SnapshotError::Timeout => "Network service timed out",
                SnapshotError::Transport => "Network service unavailable",
                SnapshotError::Allocation => "Network state unavailable",
                SnapshotError::Malformed => "Network service returned invalid data",
            };
            draw_text_vcenter(
                canvas,
                detail,
                card.x + 12,
                card.bottom() - 22,
                16,
                &TextStyle::new(FontRole::UiSmall, theme.warn),
            );
        }

        let btn = Rect::new(
            panel.x + 12,
            panel.bottom() - 34,
            panel.w.saturating_sub(24),
            22,
        );
        self.network_settings_btn = btn;
        let btn_fill = if self.network_settings_focused {
            theme.accent
        } else {
            theme.panel
        };
        let btn_text = if self.network_settings_focused {
            theme.text_on_accent
        } else {
            theme.text
        };
        canvas.fill_rounded_rect(btn, 6, btn_fill);
        canvas.stroke_rounded_rect(
            btn,
            6,
            1,
            if self.network_settings_focused {
                theme.accent_hover
            } else {
                theme.border
            },
        );
        if let Some(icon) = self.symbols.settings {
            let icon_rect = Rect::new(btn.x + 8, btn.y + 3, 16, 16);
            canvas.draw_icon_tinted(&icon, icon_rect, btn_text);
        }
        draw_text_vcenter(
            canvas,
            "Network Settings",
            btn.x + 30,
            btn.y,
            btn.h,
            &TextStyle::new(FontRole::UiSmall, btn_text),
        );
        draw_text_vcenter(
            canvas,
            "›",
            btn.right() - 14,
            btn.y,
            btn.h,
            &TextStyle::new(FontRole::UiSmall, btn_text),
        );
    }

    fn draw_notif_panel(&mut self, canvas: &mut Canvas, theme: &Theme) {
        let panel = notif_panel_rect(canvas.width, canvas.height, self.top_panel_presentation);
        canvas.fill_rounded_rect(panel, 10, theme.panel);
        canvas.stroke_rounded_rect(panel, 10, 1, theme.border);

        let header_icon_r = Rect::new(panel.x + 14, panel.y + 11, 18, 18);
        if let Some(icon) = self.symbols.notifications {
            canvas.draw_icon_tinted(&icon, header_icon_r, theme.accent);
        }
        draw_text_vcenter(
            canvas,
            "Notifications",
            panel.x + 38,
            panel.y + 10,
            22,
            &TextStyle::new(FontRole::UiMedium, theme.text),
        );

        let dnd_on = notification_dnd_enabled();
        self.notif_dnd_toggle_r = Rect::new(panel.right() - 98, panel.y + 10, 82, 22);
        canvas.fill_rounded_rect(
            self.notif_dnd_toggle_r,
            6,
            if dnd_on { theme.warn } else { theme.panel_alt },
        );
        canvas.stroke_rounded_rect(
            self.notif_dnd_toggle_r,
            6,
            1,
            if dnd_on {
                theme.warn.darken(40)
            } else {
                theme.border
            },
        );
        let dnd_icon_r = Rect::new(
            self.notif_dnd_toggle_r.x + 7,
            self.notif_dnd_toggle_r.y + 3,
            16,
            16,
        );
        let dnd_icon = if dnd_on {
            self.symbols.dnd_on
        } else {
            self.symbols.dnd_off
        };
        if let Some(icon) = dnd_icon {
            canvas.draw_icon_tinted(
                &icon,
                dnd_icon_r,
                if dnd_on { theme.text } else { theme.icon_muted },
            );
        }
        draw_text_vcenter(
            canvas,
            if dnd_on { "DND On" } else { "DND Off" },
            self.notif_dnd_toggle_r.x + 26,
            self.notif_dnd_toggle_r.y,
            self.notif_dnd_toggle_r.h,
            &TextStyle::new(FontRole::UiSmall, theme.text),
        );

        let records = notification_history_recent(NOTIF_CENTER_RECENT_LIMIT, false);
        self.notif_mark_seen_r = Rect::new(0, 0, 0, 0);
        self.notif_dismiss_r = Rect::new(0, 0, 0, 0);
        self.notif_dismiss_zones.clear();

        if records.is_empty() {
            draw_text_vcenter(
                canvas,
                "No notifications yet.",
                panel.x + 14,
                panel.y + 52,
                18,
                &TextStyle::new(FontRole::UiSmall, theme.text_dim),
            );
            return;
        }

        let mut cy = panel.y + 44;
        let bottom = panel.bottom() - 12;
        let mut rendered_groups: Vec<String> = Vec::new();
        for group_record in &records {
            if cy + 42 > bottom {
                draw_text_vcenter(
                    canvas,
                    "More in history...",
                    panel.x + 14,
                    cy,
                    18,
                    &TextStyle::new(FontRole::UiSmall, theme.text_dim),
                );
                break;
            }
            let group = notification_group_label(group_record);
            if rendered_groups.iter().any(|existing| existing == &group) {
                continue;
            }
            rendered_groups.push(group.clone());
            if rendered_groups.len() > 1 {
                cy += 8;
            }
            let group_icon_r = Rect::new(panel.x + 14, cy + 1, 16, 16);
            if let Some(icon) = self.symbols.settings {
                canvas.draw_icon_tinted(&icon, group_icon_r, theme.text_dim.darken(20));
            }
            let label = ellipsize_label(&group, 30);
            draw_text_vcenter(
                canvas,
                &label,
                panel.x + 34,
                cy,
                18,
                &TextStyle::new(FontRole::UiSmall, theme.text_dim.darken(10)),
            );
            cy += 22;

            for record in records
                .iter()
                .filter(|record| notification_group_label(record) == group)
            {
                let card_h = 70u32;
                if cy + card_h as i32 > bottom {
                    break;
                }
                let card = Rect::new(panel.x + 10, cy, panel.w - 20, card_h);
                let fill = if record.seen {
                    theme.panel_alt
                } else {
                    theme.accent.darken(150)
                };
                canvas.fill_rounded_rect(card, 8, fill);
                canvas.stroke_rounded_rect(
                    card,
                    8,
                    1,
                    notification_priority_color(record.priority),
                );
                let close_r = Rect::new(card.right() - 26, card.y + 8, 16, 16);
                if self.notif_dismiss_zones.len() < NOTIF_DISMISS_ZONES_MAX {
                    self.notif_dismiss_zones
                        .push((close_r, record.storage_key.clone()));
                }
                let title = ellipsize_label(&record.title, 30);
                let body = ellipsize_label(&record.body, 44);
                let meta = notification_meta(record);
                draw_text_vcenter(
                    canvas,
                    &title,
                    card.x + 12,
                    card.y + 8,
                    16,
                    &TextStyle::new(FontRole::UiSmall, theme.text),
                );
                draw_text_vcenter(
                    canvas,
                    &body,
                    card.x + 12,
                    card.y + 30,
                    16,
                    &TextStyle::new(FontRole::UiSmall, theme.text_dim),
                );
                draw_text_vcenter(
                    canvas,
                    &meta,
                    card.x + 12,
                    card.y + 50,
                    14,
                    &TextStyle::new(FontRole::UiSmall, theme.text_dim),
                );
                canvas.fill_rounded_rect(close_r, 4, theme.panel);
                canvas.stroke_rounded_rect(close_r, 4, 1, theme.border);
                if let Some(icon) = self.symbols.close {
                    canvas.draw_icon_tinted(&icon, close_r, theme.text_dim);
                } else {
                    draw_text_vcenter(
                        canvas,
                        "x",
                        close_r.x + 5,
                        close_r.y,
                        close_r.h,
                        &TextStyle::new(FontRole::UiSmall, theme.text_dim),
                    );
                }
                cy += card_h as i32 + 10;
            }
        }
    }

    fn draw_logout_confirm(&mut self, canvas: &mut Canvas, theme: &Theme, _cw: u32, _ch: u32) {
        let panel = logout_confirm_rect(self.screen_w, self.screen_h);
        let (dw, dh) = (panel.w, panel.h);
        let (x, y) = (panel.x, panel.y);
        canvas.fill_rounded_rect(panel, 8, theme.panel);
        canvas.stroke_rounded_rect(panel, 8, 1, theme.border);

        draw_text_vcenter(
            canvas,
            "Log out of SunlightOS?",
            x + 12,
            y + 8,
            18,
            &TextStyle::new(FontRole::UiMedium, theme.text),
        );

        let bw = 90u32;
        let bh = 22u32;
        let by = y + dh as i32 - 30;
        let cancel_r = Rect::new(x + 12, by, bw, bh);
        let logout_r = Rect::new(x + dw as i32 - 12 - bw as i32, by, bw, bh);

        canvas.fill_rounded_rect(cancel_r, 4, theme.panel_alt);
        draw_text_vcenter(
            canvas,
            "Cancel",
            cancel_r.x + 8,
            cancel_r.y,
            bh,
            &TextStyle::new(FontRole::UiSmall, theme.text),
        );

        canvas.fill_rounded_rect(logout_r, 4, theme.warn);
        draw_text_vcenter(
            canvas,
            "Log Out",
            logout_r.x + 8,
            logout_r.y,
            bh,
            &TextStyle::new(FontRole::UiSmall, theme.text),
        );

        self.logout_cancel_r = cancel_r;
        self.logout_confirm_r = logout_r;
    }
} // end impl VortexShell

// (stash fields live in VortexShell)

/// Draw one monochrome shelf control cell (Trash / Search style).
fn draw_shelf_icon_cell(
    canvas: &mut Canvas,
    theme: &Theme,
    cell: Rect,
    active: bool,
    hover: bool,
    pressed: bool,
) -> Color {
    let (fill, border, tint) = if pressed {
        (
            theme.accent_hover.darken(35),
            theme.accent_hover,
            theme.text,
        )
    } else if active {
        (theme.accent.darken(34), theme.accent, theme.accent)
    } else if hover {
        (theme.panel_alt, theme.border.lighten(18), theme.text)
    } else {
        (theme.panel, theme.border, theme.text_dim)
    };
    canvas.fill_rounded_rect(cell, 6, fill);
    canvas.stroke_rounded_rect(cell, 6, 1, border);
    tint
}

/// Draw the bottom-right cluster: Trash (monochrome) + Search Palette trigger.
fn draw_bot_right(
    canvas: &mut Canvas,
    theme: &Theme,
    by: i32,
    screen_w: u32,
    dock: DockTheme,
    sym: SymbolTheme,
    trash_full: bool,
    trash_hover: bool,
    search_open: bool,
    search_hover: bool,
    search_pressed: bool,
) -> BottomRightZones {
    let cluster_w = bot_right_cluster_width();
    let cluster = Rect::new(
        screen_w as i32 - TOP_PAD - cluster_w as i32,
        by,
        cluster_w,
        BOT_H,
    );
    draw_dock_surface(canvas, theme, cluster, RADIUS);

    let cell_y = cluster.y + (BOT_H as i32 - SEARCH_BTN as i32) / 2;
    let trash_rect = Rect::new(cluster.x + CLUSTER_PAD, cell_y, SEARCH_BTN, SEARCH_BTN);
    let search_rect = Rect::new(
        trash_rect.right() + ICON_GAP,
        cell_y,
        SEARCH_BTN,
        SEARCH_BTN,
    );

    // Trash — monochrome symbolic glyph, empty vs full.
    let trash_tint = draw_shelf_icon_cell(canvas, theme, trash_rect, false, trash_hover, false);
    let icon_size = 20u32;
    let trash_icon = Rect::new(
        trash_rect.x + (SEARCH_BTN as i32 - icon_size as i32) / 2,
        trash_rect.y + (SEARCH_BTN as i32 - icon_size as i32) / 2,
        icon_size,
        icon_size,
    );
    if let Some(tga) = dock.trash_icon(trash_full) {
        // Prefer alpha-tint path so white symbolic art picks up shelf color.
        canvas.draw_icon_tinted(&tga, trash_icon, trash_tint);
    } else {
        draw_icon16(canvas, trash_icon, &TRASH_ROWS, trash_tint);
    }

    // Search
    let search_tint = draw_shelf_icon_cell(
        canvas,
        theme,
        search_rect,
        search_open,
        search_hover,
        search_pressed,
    );
    let search_icon = Rect::new(
        search_rect.x + (SEARCH_BTN as i32 - icon_size as i32) / 2,
        search_rect.y + (SEARCH_BTN as i32 - icon_size as i32) / 2,
        icon_size,
        icon_size,
    );
    if let Some(tga) = sym.search {
        draw_icon_tinted_orange(canvas, &tga, search_icon, search_tint);
    }

    BottomRightZones {
        trash: trash_rect,
        search: search_rect,
    }
}

/// Compact shelf tooltip shared by icon-only desktop controls.
fn draw_shelf_tooltip(canvas: &mut Canvas, theme: &Theme, cell: Rect, label: &str, screen_w: u32) {
    let pad = 5i32;
    let width = measure_text(label, FontRole::UiSmall).w as i32 + pad * 2;
    let height = 18u32;
    let mut x = cell.x + cell.w as i32 / 2 - width / 2;
    x = x.clamp(2, screen_w as i32 - width - 2);
    let y = (cell.y - height as i32 - 8).max(2);
    let tooltip = Rect::new(x, y, width as u32, height);
    canvas.fill_material(
        tooltip,
        sunlight_ui::Material::for_role(sunlight_ui::SurfaceRole::Tooltip, theme).with_radius(3),
    );
    draw_text_vcenter(
        canvas,
        label,
        x + pad,
        y,
        height,
        &TextStyle::new(FontRole::UiSmall, theme.text),
    );
}

#[cfg(test)]
mod shelf_control_tests {
    use super::*;

    #[test]
    fn launcher_glyphs_preserve_distinct_identities_and_network_fallback() {
        assert_ne!(OVERVIEW_ROWS, GRID_ROWS);
        assert_ne!(OVERVIEW_ROWS, SETTINGS_ROWS);
        assert_ne!(NETWORK_SETTINGS_ROWS, DRIVE_ROWS);
        assert!(IconImage::parse(ICON_NETWORK_SVG).is_ok());
        assert!(IconImage::parse(ICON_SYM_LAN_TGA).is_ok());
        assert_eq!(ICON_SYM_LAN_TGA, ICON_SYM_PUBLIC_TGA);
        let theme = Theme::default();
        assert_eq!(
            desktop_icon_visual(DesktopIconKind::Network, &theme).0,
            &NETWORK_SETTINGS_ROWS
        );
    }

    fn formatted_12h(hour: u8, minute: u8) -> String {
        let mut out = [0u8; 8];
        let len = format_time_12h(hour, minute, &mut out);
        String::from(core::str::from_utf8(&out[..len]).unwrap())
    }

    #[test]
    fn desktop_file_menus_offer_transfers_only_for_real_files() {
        let background = super::make_context_menu(790, 590, 800, 600, false, false);
        assert!(background
            .items
            .iter()
            .any(|item| matches!(item.action, super::ContextMenuAction::Paste)));
        assert!(!background
            .items
            .iter()
            .any(|item| matches!(item.action, super::ContextMenuAction::Cut)));
        let files = super::make_context_menu(790, 590, 800, 600, true, true);
        assert!(files
            .items
            .iter()
            .any(|item| matches!(item.action, super::ContextMenuAction::Copy)));
        assert!(files
            .items
            .iter()
            .any(|item| matches!(item.action, super::ContextMenuAction::Cut)));
        assert!(files
            .items
            .iter()
            .any(|item| matches!(item.action, super::ContextMenuAction::CopyPath)));
        assert!(files.rect.right() <= 800 && files.rect.bottom() <= 600);
        let shortcut = super::make_context_menu(10, 10, 800, 600, true, false);
        assert!(shortcut
            .items
            .iter()
            .any(|item| matches!(item.action, super::ContextMenuAction::Open)));
        assert!(!shortcut.items.iter().any(|item| matches!(
            item.action,
            super::ContextMenuAction::Copy | super::ContextMenuAction::Cut
        )));
    }

    #[test]
    fn shelf_controls_have_independent_targets_at_supported_widths() {
        let overview_x = TOP_PAD + CLUSTER_PAD;
        let sidebar_x = overview_x + OVERVIEW_BTN as i32 + ICON_GAP;
        let settings_x = sidebar_x + ICON_BTN as i32 + ICON_GAP;
        assert_eq!(OVERVIEW_BTN, 40);
        assert_eq!(SEARCH_BTN, 36);
        assert!(overview_x + OVERVIEW_BTN as i32 <= sidebar_x);
        assert!(sidebar_x + ICON_BTN as i32 <= settings_x);

        for screen_w in [1366u32, 1920] {
            let left_end = TOP_PAD + bottom_left_cluster_width() as i32;
            let right_x = screen_w as i32 - TOP_PAD - bot_right_cluster_width() as i32;
            assert!(left_end < right_x, "controls must fit at {screen_w}px");
            // Trash sits left of Search inside the right shelf cluster.
            assert!(bot_right_cluster_width() > SEARCH_BTN + CLUSTER_PAD as u32 * 2);
        }
    }

    #[test]
    fn melody_mina_dock_launch_uses_the_native_executable_path() {
        assert_eq!(
            VortexShell::app_launch_command(AppId::MelodyMina),
            b"/bin/melody-mina"
        );
        assert_eq!(
            VortexShell::app_launch_path(AppId::MelodyMina),
            "/bin/melody-mina"
        );
    }

    #[test]
    fn panel_formats_july_31_and_august_1_from_service_weekday() {
        assert_eq!(
            format_center_datetime(2026, 7, 31, 23, 59, 5, "en_US.UTF-8"),
            "Fri, Jul 31   11:59 PM"
        );
        assert_eq!(
            format_center_datetime(2026, 8, 1, 0, 0, 6, "en_US.UTF-8"),
            "Sat, Aug 1   12:00 AM"
        );
    }

    #[test]
    fn clock_minutes_are_always_two_digits() {
        assert_eq!(formatted_12h(3, 0), "3:00 AM");
        assert_eq!(formatted_12h(3, 5), "3:05 AM");
        assert_eq!(formatted_12h(3, 25), "3:25 AM");
        assert_eq!(formatted_12h(3, 59), "3:59 AM");
    }

    #[test]
    fn clock_preserves_twelve_hour_boundaries() {
        assert_eq!(formatted_12h(0, 5), "12:05 AM");
        assert_eq!(formatted_12h(3, 5), "3:05 AM");
        assert_eq!(formatted_12h(12, 5), "12:05 PM");
        assert_eq!(formatted_12h(15, 5), "3:05 PM");
        assert_eq!(formatted_12h(23, 59), "11:59 PM");
    }

    #[test]
    fn invalid_minutes_never_reach_normal_presentation() {
        assert_eq!(formatted_12h(15, 60), "??:??");
        assert_eq!(formatted_12h(15, 255), "??:??");
        assert_eq!(
            format_center_datetime(1970, 1, 1, 255, 255, 4, "en_US.UTF-8"),
            "Date/time unavailable"
        );
        assert!(PanelCivilTime::new(2026, 8, 15, 15, 60, 0, 6).is_none());
        assert!(PanelCivilTime::new(2026, 8, 15, 15, 255, 0, 6).is_none());
    }
}

// ---------------------------------------------------------------------------
// App impl
// ---------------------------------------------------------------------------

impl App for VortexShell {
    fn desktop_overlay_keeps_focus(&self) -> bool {
        self.workspace_switcher.is_open()
    }

    fn desktop_overlay_rects(&self) -> [Option<Rect>; MAX_DESKTOP_OVERLAYS] {
        let top_inset = top_bar_rect(self.screen_w, self.top_panel_presentation).bottom() + 8;
        let sidebar = self
            .sidebar
            .overlay_rect(self.screen_w, top_inset, bot_y(self.screen_h) - 8);
        let start_menu =
            self.start_menu
                .overlay_rect(self.screen_w, self.screen_h, &self.recent_apps);
        let workspace_switcher = self.workspace_switcher.overlay_rect(
            self.screen_w,
            self.screen_h,
            top_inset,
            bot_y(self.screen_h),
        );
        let search = self
            .search_palette
            .overlay_rect(self.screen_w, self.screen_h);
        let calendar = self
            .show_calendar_popover
            .then(|| self.calendar_popover_rect(self.screen_w));
        let system_menu = self
            .show_system_menu
            .then(|| system_menu_rect(self.brand_zone, self.screen_w));
        let network = self
            .show_network_popover
            .then(|| self.network_popover_rect(self.screen_w, self.screen_h));
        let sound = self
            .show_sound_popover
            .then(|| self.sound_popover_rect(self.screen_w, self.screen_h));
        let notifications = self
            .show_notif_panel
            .then(|| notif_panel_rect(self.screen_w, self.screen_h, self.top_panel_presentation));
        let logout = self
            .show_logout_confirm
            .then(|| logout_confirm_rect(self.screen_w, self.screen_h));

        let mut overlays = [None; MAX_DESKTOP_OVERLAYS];
        let mut count = 0;
        for rect in [
            sidebar,
            start_menu,
            workspace_switcher,
            search,
            calendar,
            system_menu,
            network,
            sound,
            notifications,
            logout,
        ]
        .into_iter()
        .flatten()
        {
            if let Some(clipped) = clip_overlay_rect(rect, self.screen_w, self.screen_h) {
                if count == MAX_DESKTOP_OVERLAYS {
                    break;
                }
                overlays[count] = Some(clipped);
                count += 1;
            }
        }
        overlays
    }

    fn poll_timeout_ms(&self) -> u64 {
        if self.show_calendar_popover
            && (self.cal_last_loaded_key_len == 0 || self.cal_scan_day != 0)
        {
            1
        } else {
            200
        }
    }

    fn view(&mut self, canvas: &mut Canvas, theme: &Theme) {
        if self.status_time.is_none() {
            let _ = self.refresh_status();
        }
        if self.network.summary.is_none() && self.network.last_error.is_none() {
            let _ = self.refresh_network_state();
        }

        let now = monotonic_millis();
        if now >= self.next_app_poll_ms {
            let _ = self.sync_app_registry(now, false);
        }

        let cw = canvas.width;
        let ch = canvas.height;
        self.maybe_reload_wallpaper(now, cw, ch);
        self.screen_w = cw;
        self.screen_h = ch;

        // ── Wallpaper ────────────────────────────────────────────────────────
        // Prepared wallpaper is opaque and covers the whole canvas: avoid a
        // redundant full-frame clear before copying it.
        if let Some(ref wp) = self.wallpaper {
            // Cover blit forces A=0xFF so glass/compositor never shows a gray hole.
            if wp.width == cw && wp.height == ch {
                for (dst, src) in canvas
                    .pixels
                    .chunks_mut(canvas.stride as usize)
                    .take(ch as usize)
                    .zip(wp.pixels().chunks(cw as usize))
                {
                    dst[..cw as usize].copy_from_slice(src);
                }
            } else {
                // Resolution changed while a new prepared frame is pending.
                let pixels = wp.pixels();
                for y in 0..ch as usize {
                    let sy = y * wp.height as usize / ch as usize;
                    for x in 0..cw as usize {
                        let sx = x * wp.width as usize / cw as usize;
                        canvas.pixels[y * canvas.stride as usize + x] =
                            pixels[sy * wp.width as usize + sx];
                    }
                }
            }
        } else {
            canvas.fill_rect(Rect::new(0, 0, cw, ch), Color(FALLBACK_BG | 0xFF00_0000));
        }

        let desktop_rect = desktop_area(cw, ch, self.top_panel_presentation);
        layout_desktop_icons(&mut self.desktop_icons, desktop_rect);
        draw_desktop_icons(
            canvas,
            theme,
            &self.desktop_icons,
            &self.selected_icons,
            self.desktop_theme,
        );
        if let Some(rect) = self.desktop_selection_rect() {
            draw_desktop_marquee(canvas, theme, rect);
        }

        // The Sidebar is an in-shell system overlay. Draw it above desktop
        // content but below the persistent system panels so it never becomes
        // an ordinary application surface or obscures the panels.
        self.sidebar.view(
            canvas,
            theme,
            self.symbols.sunny,
            self.symbols.article,
            cw,
            top_bar_rect(cw, self.top_panel_presentation).bottom() + 8,
            bot_y(ch) - 8,
        );

        // ── Top bar ──────────────────────────────────────────────────────────
        draw_top_bar(canvas, theme, cw, self);
        // power_zone kept for compat (may be unused now that logout is primary)
        self.power_zone = self.logout_zone; // conservative alias for old code paths

        // Date/time tooltip (hover, long info, safe fallbacks)
        if self.show_datetime_tooltip && !self.show_calendar_popover {
            self.draw_datetime_tooltip(canvas, theme, cw, ch);
        }

        // Running-app title tooltip: only after a dwell and never while the
        // user is dragging out a desktop selection (the pointer is busy).
        if self.selection_state == DesktopSelectState::Idle {
            if let Some(idx) = self.running_hover {
                if let Some(start) = self.running_hover_since {
                    if now.saturating_sub(start) >= RUNNING_TOOLTIP_DELAY_MS {
                        self.draw_running_tooltip(canvas, theme, idx, cw);
                    }
                }
            }
        }

        // Calendar popover (small, under center)
        if self.show_calendar_popover {
            self.draw_calendar_popover(canvas, theme, cw, ch);
        }

        if self.show_network_popover {
            self.draw_network_popover(canvas, theme, cw, ch);
        }
        if self.show_sound_popover {
            self.draw_sound_popover(canvas, theme, cw, ch);
        }

        // Notif placeholder panel
        if self.show_notif_panel {
            self.draw_notif_panel(canvas, theme);
        }

        // Logout confirm dialog
        if self.show_logout_confirm {
            self.draw_logout_confirm(canvas, theme, cw, ch);
        }

        // ── Bottom panels ────────────────────────────────────────────────────
        let by = bot_y(ch);
        let dock_theme = self.dock_theme;
        let settings_app = *self.app(AppId::Settings);
        // Snapshot pinned dock apps in DOCK_PINNED order (Files first, …).
        let pinned_snap: [DockAppState; DOCK_PINNED_COUNT] =
            core::array::from_fn(|i| *self.app(DOCK_PINNED[i]));
        let pinned_refs: [&DockAppState; DOCK_PINNED_COUNT] =
            core::array::from_fn(|i| &pinned_snap[i]);
        let bottom_left = draw_bot_left(
            canvas,
            theme,
            by,
            &dock_theme,
            &settings_app,
            self.settings_hover,
            self.sidebar.is_open(),
            self.workspace_switcher.is_open(),
            now,
        );
        self.overview_zone = bottom_left.overview;
        self.sidebar_zone = bottom_left.sidebar;
        self.settings_zone = bottom_left.settings;
        self.running_zones.clear();
        let running_apps: &[RunningAppEntry] = if ENABLE_RUNNING_TASKBAR {
            &self.running_apps
        } else {
            &[]
        };
        let rtl = self.is_rtl_locale();
        let (launcher_rect, dock_cells) = draw_bot_center(
            canvas,
            theme,
            by,
            cw,
            self.hover,
            self.running_hover,
            dock_theme,
            self.symbols,
            &pinned_refs,
            running_apps,
            &mut self.running_zones,
            self.start_menu.is_open(),
            self.launcher_hover,
            rtl,
            now,
        );
        self.launcher_zone = launcher_rect;
        let bot_right = draw_bot_right(
            canvas,
            theme,
            by,
            cw,
            dock_theme,
            self.symbols,
            self.trash_full,
            self.trash_hover,
            self.search_palette.is_open(),
            self.search_hover,
            self.search_pressed,
        );
        self.trash_zone = bot_right.trash;
        self.search_zone = bot_right.search;

        if self.launcher_hover {
            draw_shelf_tooltip(canvas, theme, self.launcher_zone, "Applications", cw);
        } else if self.overview_hover {
            draw_shelf_tooltip(canvas, theme, self.overview_zone, "Overview", cw);
        } else if self.trash_hover {
            let tip = if self.trash_full {
                "Trash (has items)"
            } else {
                "Trash"
            };
            draw_shelf_tooltip(canvas, theme, self.trash_zone, tip, cw);
        } else if self.search_hover {
            draw_shelf_tooltip(
                canvas,
                theme,
                self.search_zone,
                "Search  Ctrl+K / Super+K",
                cw,
            );
        }

        // Record clickable zones for each pinned app (same order as DOCK_PINNED).
        self.dock_zones = core::array::from_fn(|i| (dock_cells[i], Self::dock_zone_app(i)));

        if self.show_system_menu {
            draw_system_menu(
                canvas,
                theme,
                system_menu_rect(self.brand_zone, cw),
                self.system_menu_hover,
            );
        }

        self.start_menu
            .view(canvas, theme, cw, ch, &self.apps, &self.recent_apps, now);

        // Workspace Switcher: system overlay above desktop content and Start
        // menu chrome order still keeps panels on top for persistent shell UI.
        // Drawn after Start so the compact panel is the top large overlay when
        // mutual-exclusion correctly left only one open.
        if self.workspace_switcher.is_open() {
            let icon_images = self.workspace_switcher_icon_images();
            let generic = IconImage::parse(ICON_GENERIC_APP_SVG).ok();
            let top_inset = top_bar_rect(cw, self.top_panel_presentation).bottom() + 8;
            self.workspace_switcher.view(
                canvas,
                theme,
                cw,
                ch,
                top_inset,
                by,
                &icon_images,
                generic,
                self.current_workspace,
            );
        }

        if self.search_palette.is_open() {
            let mut row_icons = [None; sunlight_ui::widgets::SEARCH_PAGE_ROWS];
            let app_ids = self.search_palette.visible_app_ids();
            for (i, id) in app_ids.iter().enumerate() {
                if let Some(app_id) = id {
                    row_icons[i] = self.icon_tga_for_app(*app_id);
                }
            }
            self.search_palette.view(canvas, theme, cw, ch, &row_icons);
        }

        if let Some(menu) = &self.context_menu {
            draw_context_menu(canvas, theme, menu);
        }
    }

    fn on_ready(&mut self) -> bool {
        // First frame may commit before SESSION_ACTIVATE enables the compositor
        // redraw path. Request one full repaint so dock/top bar land after the
        // desktop owns the framebuffer.
        debug_log("[VORTEX] on_ready: force shell chrome repaint\n");
        true
    }

    fn update(&mut self, event: Event) -> bool {
        self.note_event_progress(event);
        if self.show_calendar_popover {
            match event {
                Event::MouseDown { button: 1, .. } => {
                    self.show_calendar_popover = false;
                    return true;
                }
                Event::MouseDown { .. } | Event::MouseUp { .. } => return false,
                Event::KeyPress {
                    keycode: 1,
                    pressed: true,
                    ..
                } => {
                    self.show_calendar_popover = false;
                    return true;
                }
                _ => {}
            }
            if let Event::MouseMove { x, y } = event {
                let hover = self.calendar_day_at_point(Point::new(x, y), self.screen_w);
                if hover != self.cal_hover_day {
                    self.cal_hover_day = hover;
                    return true;
                }
                return false;
            }
        }
        let sidebar_top = top_bar_rect(self.screen_w, self.top_panel_presentation).bottom() + 8;
        let sidebar_bottom = bot_y(self.screen_h) - 8;
        let switcher_top = sidebar_top;
        let switcher_dock_top = bot_y(self.screen_h);

        // Search gets a pressed frame between physical down and release.
        // Click remains the sole activation event, which keeps one click equal
        // to exactly one action. Overview uses the Sidebar's icon-only style.
        if let Event::MouseDown { x, y, button: 0 } = event {
            let point = Point::new(x, y);
            if self.overview_zone.contains(point) {
                return true;
            }
            if self.search_zone.contains(point) {
                self.search_pressed = true;
                return true;
            }
        }
        if let Event::MouseUp { x, y, button: 0 } = event {
            let point = Point::new(x, y);
            let was_pressed = self.search_pressed;
            self.search_pressed = false;
            if self.overview_zone.contains(point)
                || (was_pressed && self.search_zone.contains(point))
            {
                return true;
            }
        }

        if matches!(
            event,
            Event::KeyPress {
                keycode: 0x2F, // KEY_V
                pressed: true,
                ctrl: false,
                alt: false,
                super_key: true,
                ..
            }
        ) {
            if libc::spawn(b"/bin/sunlight-clipman", &[b"sunlight-clipman"], None).is_err() {
                debug_log("[VORTEX] failed to launch Clipman\n");
            }
            return false;
        }

        // This is the shell half of the single search action. The compositor
        // forwards Super+K globally and Ctrl+K only when no application owns
        // keyboard focus (see sunlight-display's documented routing limit).
        if matches!(
            event,
            Event::KeyPress {
                keycode: 0x25, // KEY_K
                pressed: true,
                shift: false,
                ctrl,
                alt: false,
                super_key,
                ..
            } if (ctrl && !super_key) || (super_key && !ctrl)
        ) {
            return self.open_search_palette();
        }

        if self.search_palette.is_open() {
            if let Event::MouseMove { x, y } = event {
                let point = Point::new(x, y);
                let cursor = if self
                    .search_palette
                    .layout(self.screen_w, self.screen_h)
                    .input
                    .contains(point)
                {
                    CursorShape::Text
                } else {
                    CursorShape::Pointer
                };
                set_client_cursor(cursor);
            }
            match event {
                Event::Click { x, y } if self.search_zone.contains(Point::new(x, y)) => {
                    return self.open_search_palette();
                }
                Event::Click { .. }
                | Event::MouseMove { .. }
                | Event::Key(_)
                | Event::KeyPress { .. } => {
                    let now = monotonic_millis();
                    let (dirty, action) =
                        self.search_palette
                            .handle_event(event, self.screen_w, self.screen_h);
                    let acted = self.apply_search_palette_action(action, now);
                    return dirty || acted;
                }
                Event::MouseDown { x, y, .. } | Event::MouseUp { x, y, .. } => {
                    let point = Point::new(x, y);
                    if self
                        .search_palette
                        .contains(point, self.screen_w, self.screen_h)
                        || self.search_zone.contains(point)
                    {
                        if self.search_zone.contains(point) {
                            return true;
                        }
                        let now = monotonic_millis();
                        let (dirty, action) =
                            self.search_palette
                                .handle_event(event, self.screen_w, self.screen_h);
                        let acted = self.apply_search_palette_action(action, now);
                        return dirty || acted;
                    }
                    let _ = self.search_palette.close();
                    self.suppress_next_click = true;
                    return true;
                }
                _ => {}
            }
        }
        if self.workspace_switcher.is_open() {
            match event {
                Event::Click { x, y } if self.overview_zone.contains(Point::new(x, y)) => {
                    return self.toggle_workspace_switcher();
                }
                Event::Click { .. }
                | Event::MouseMove { .. }
                | Event::Key(_)
                | Event::KeyPress { .. } => {
                    let (dirty, action) = self.workspace_switcher.handle_event(
                        event,
                        self.screen_w,
                        self.screen_h,
                        switcher_top,
                        switcher_dock_top,
                    );
                    let acted = self.apply_workspace_switcher_action(action);
                    return dirty || acted;
                }
                Event::MouseDown { x, y, .. } | Event::MouseUp { x, y, .. } => {
                    let point = Point::new(x, y);
                    if self.workspace_switcher.contains(
                        point,
                        self.screen_w,
                        self.screen_h,
                        switcher_top,
                        switcher_dock_top,
                    ) || self.overview_zone.contains(point)
                    {
                        // Keep the overview button press for toggle-on-click.
                        if self.overview_zone.contains(point) {
                            return true;
                        }
                        let (dirty, action) = self.workspace_switcher.handle_event(
                            event,
                            self.screen_w,
                            self.screen_h,
                            switcher_top,
                            switcher_dock_top,
                        );
                        let acted = self.apply_workspace_switcher_action(action);
                        return dirty || acted;
                    }
                    // Outside: close without click-through on the same press.
                    let _ = self.workspace_switcher.close();
                    self.suppress_next_click = true;
                    return true;
                }
                _ => {}
            }
        }
        if self.sidebar.is_open() {
            match event {
                Event::Click { .. }
                | Event::MouseMove { .. }
                | Event::Key(_)
                | Event::KeyPress { .. } => {
                    let action = self.sidebar.handle_event(
                        event,
                        self.screen_w,
                        sidebar_top,
                        sidebar_bottom,
                    );
                    return self.apply_sidebar_action(action, monotonic_millis());
                }
                Event::MouseDown { x, y, .. } | Event::MouseUp { x, y, .. } => {
                    let point = Point::new(x, y);
                    if self
                        .sidebar
                        .contains(point, self.screen_w, sidebar_top, sidebar_bottom)
                        || self.sidebar_zone.contains(point)
                    {
                        return true;
                    }
                    self.sidebar.close();
                    self.suppress_next_click = true;
                    return true;
                }
                _ => {}
            }
        }
        // The Start Menu owns all interactive input while open (click,
        // mouse move/hover, keyboard search/nav). `Event::Tick` deliberately
        // falls through below so background app-state polling keeps the
        // menu's running-app badges fresh even while it's open.
        if self.start_menu.is_open() {
            match event {
                Event::Click { .. }
                | Event::MouseDown { .. }
                | Event::MouseUp { .. }
                | Event::MouseMove { .. }
                | Event::Key(_)
                | Event::KeyPress { .. } => {
                    let now = monotonic_millis();
                    let (dirty, action) = self.start_menu.handle_event(
                        event,
                        self.screen_w,
                        self.screen_h,
                        &self.recent_apps,
                        now,
                    );
                    self.apply_start_menu_action(action, now);
                    return dirty;
                }
                _ => {}
            }
        }
        match event {
            Event::Click { x, y } => {
                let point = Point::new(x, y);
                if self.suppress_next_click {
                    self.suppress_next_click = false;
                    return true;
                }
                if self.show_system_menu {
                    let menu = system_menu_rect(self.brand_zone, self.screen_w);
                    if let Some(action) = system_menu_action_at(menu, point) {
                        self.show_system_menu = false;
                        self.system_menu_hover = None;
                        match action {
                            SystemMenuAction::AboutComputer => {
                                self.note_recent_app(AppId::Settings);
                                let trace = self.next_launch_trace(LaunchSource::Shell);
                                let request = sun_exec::LaunchRequest {
                                    trace,
                                    source: LaunchSource::Shell,
                                    command: b"settings",
                                    args: &[b"--page", b"about-computer"],
                                    require_display: true,
                                };
                                let _ = sun_exec::launch(request);
                                return true;
                            }
                            SystemMenuAction::AboutOs => {
                                self.note_recent_app(AppId::Settings);
                                let trace = self.next_launch_trace(LaunchSource::Shell);
                                let request = sun_exec::LaunchRequest {
                                    trace,
                                    source: LaunchSource::Shell,
                                    command: b"settings",
                                    args: &[b"--page", b"about-os"],
                                    require_display: true,
                                };
                                let _ = sun_exec::launch(request);
                                return true;
                            }
                            SystemMenuAction::Devices
                            | SystemMenuAction::Tasks
                            | SystemMenuAction::ControlPanel => {
                                let app_id = match action {
                                    SystemMenuAction::Devices => AppId::Devices,
                                    SystemMenuAction::Tasks => AppId::Tasks,
                                    SystemMenuAction::ControlPanel => AppId::Settings,
                                    _ => AppId::Settings,
                                };
                                return self.open_app_from_ui(
                                    app_id,
                                    monotonic_millis(),
                                    LaunchSource::Shell,
                                );
                            }
                        }
                    }
                    if menu.contains(point) {
                        return true;
                    }
                    if self.top_panel_item_at_point(point).is_none()
                        && !self.launcher_zone.contains(point)
                    {
                        self.show_system_menu = false;
                        self.system_menu_hover = None;
                        return true;
                    }
                }
                // A left-button release reaches us as `Click` (the display
                // library aliases left-up to Click). Finish any marquee gesture
                // armed on MouseDown here so the state machine returns to Idle:
                //   - Dragging: commit the final selection rect and consume the
                //     event — a drag must NOT be treated as a launch click.
                //   - Armed (pressed but never dragged past threshold): this is
                //     a plain click on empty desktop; reset and fall through to
                //     normal click handling below.
                match self.selection_state {
                    DesktopSelectState::Dragging { .. } => {
                        self.update_desktop_marquee(point);
                        self.end_selection_gesture();
                        return true;
                    }
                    DesktopSelectState::Armed { .. } => {
                        self.end_selection_gesture();
                    }
                    DesktopSelectState::Idle => {}
                }
                if let Some(menu) = self.context_menu.take() {
                    if let Some(action) = menu_action_at(&menu, point) {
                        match action {
                            ContextMenuAction::Open => {
                                if let Some(index) = self.selected_icons.first().copied() {
                                    self.launch_desktop_icon(index, monotonic_millis());
                                }
                            }
                            ContextMenuAction::Copy => {
                                self.copy_desktop_files(false, false);
                            }
                            ContextMenuAction::Cut => {
                                self.copy_desktop_files(true, false);
                            }
                            ContextMenuAction::CopyPath => {
                                self.copy_desktop_files(false, true);
                            }
                            ContextMenuAction::Paste => {
                                self.paste_desktop_files();
                            }
                            ContextMenuAction::NewFolder => {
                                self.create_desktop_item(true);
                            }
                            ContextMenuAction::NewTextFile => {
                                self.create_desktop_item(false);
                            }
                            ContextMenuAction::Refresh | ContextMenuAction::SortByName => {
                                self.reload_desktop_icons();
                            }
                            ContextMenuAction::OpenTerminalHere => {
                                let _ = self.open_app_from_ui(
                                    AppId::Terminal,
                                    monotonic_millis(),
                                    LaunchSource::Shortcut,
                                );
                            }
                            ContextMenuAction::WallpaperSettings => {
                                let trace = self.next_launch_trace(LaunchSource::Shortcut);
                                let request = sun_exec::LaunchRequest {
                                    trace,
                                    source: LaunchSource::Shortcut,
                                    command: b"settings",
                                    args: &[b"--page", b"wallpaper"],
                                    require_display: true,
                                };
                                let _ = sun_exec::launch(request);
                            }
                        }
                        return true;
                    }
                    return true;
                }
                // Handle "Open Calendar" button in popover
                if self.show_calendar_popover && self.cal_popup_open_btn.contains(point) {
                    self.show_calendar_popover = false;
                    return self.open_app_from_ui(
                        AppId::Calendar,
                        monotonic_millis(),
                        LaunchSource::Shortcut,
                    );
                }
                if self.show_calendar_popover {
                    if let Some(day) = self.calendar_day_at_point(point, self.screen_w) {
                        if self.cal_selected_day != day {
                            self.cal_selected_day = day;
                            self.invalidate_calendar_selection();
                            return true;
                        }
                        return false;
                    }
                    if self.calendar_popover_rect(self.screen_w).contains(point) {
                        return true;
                    }
                    // Consume outside dismissal so this gesture cannot activate
                    // an application or a desktop item underneath the popup.
                    self.show_calendar_popover = false;
                    return true;
                }
                if self.show_network_popover {
                    if self.network_settings_btn.contains(point) {
                        return self.open_network_settings();
                    }
                    if self
                        .network_popover_rect(self.screen_w, self.screen_h)
                        .contains(point)
                    {
                        return true;
                    }
                }
                if self.show_sound_popover {
                    let mute_icon = Rect::new(
                        self.sound_popover_rect(self.screen_w, self.screen_h).x + 14,
                        self.sound_popover_rect(self.screen_w, self.screen_h).y + 12,
                        18,
                        18,
                    );
                    if mute_icon.contains(point) && self.audio.available() {
                        let _ = AudioClient::new().set_mute(!self.audio.muted());
                        let _ = self.refresh_audio_state();
                        return true;
                    }
                    if self.sound_settings_btn.contains(point) {
                        return self.open_sound_settings();
                    }
                    if self
                        .sound_popover_rect(self.screen_w, self.screen_h)
                        .contains(point)
                    {
                        let _ = self.handle_sound_slider(event);
                        return true;
                    }
                }
                if self.show_notif_panel {
                    if self.notif_dnd_toggle_r.contains(point) {
                        let next = !notification_dnd_enabled();
                        let _ = notification_set_dnd(next);
                        return true;
                    }
                    for (rect, key) in &self.notif_dismiss_zones {
                        if rect.contains(point) {
                            for record in
                                notification_history_recent(NOTIF_CENTER_RECENT_LIMIT, false)
                            {
                                if record.storage_key == *key {
                                    notification_set_dismissed(&record, true);
                                    break;
                                }
                            }
                            return true;
                        }
                    }
                    if self.notif_mark_seen_r.contains(point) {
                        if let Some(record) =
                            notification_history_recent(NOTIF_CENTER_RECENT_LIMIT, false)
                                .into_iter()
                                .next()
                        {
                            notification_set_seen(&record, true);
                        }
                        return true;
                    }
                    if self.notif_dismiss_r.contains(point) {
                        if let Some(record) =
                            notification_history_recent(NOTIF_CENTER_RECENT_LIMIT, false)
                                .into_iter()
                                .next()
                        {
                            notification_set_dismissed(&record, true);
                        }
                        return true;
                    }
                    let pw = NOTIF_CENTER_W.min(self.screen_w.saturating_sub(24));
                    let ph = self.screen_h.saturating_sub(72).clamp(180, 520);
                    let panel = Rect::new(
                        self.screen_w as i32 - pw as i32 - 12,
                        top_bar_rect(self.screen_w, self.top_panel_presentation).bottom() + 8,
                        pw,
                        ph,
                    );
                    if panel.contains(point) {
                        for record in notification_history_recent(NOTIF_CENTER_RECENT_LIMIT, false)
                        {
                            if !record.seen {
                                notification_set_seen(&record, true);
                            }
                        }
                        return true;
                    }
                }
                if let Some(item) = self.top_panel_item_at_point(point) {
                    let _ = self.set_top_panel_focus(Some(item));
                    return self.activate_top_panel_item(item, false);
                }
                // Close transient panels on outside click (conservative)
                let mut closed = false;
                if self.show_calendar_popover && !self.datetime_zone.contains(point) {
                    self.show_calendar_popover = false;
                    closed = true;
                }
                if self.show_sound_popover && !self.sound_zone.contains(point) {
                    if !self
                        .sound_popover_rect(self.screen_w, self.screen_h)
                        .contains(point)
                    {
                        self.show_sound_popover = false;
                        self.sound_settings_focused = false;
                    }
                }
                if self.show_network_popover && !self.net_zone.contains(point) {
                    self.show_network_popover = false;
                    self.network_settings_focused = false;
                    closed = true;
                }
                if self.show_notif_panel {
                    self.show_notif_panel = false;
                    closed = true;
                }
                if self.show_logout_confirm && !/*simple*/ false {
                    // keep open until buttons; but if click far we'll close below in draw click
                }
                if closed {
                    return true;
                }

                self.set_top_panel_focus(None);

                // Power button click: no behavior yet. Session/power actions
                // live in the Start Menu footer (see launcher_zone below).
                if self.power_zone.contains(point) {
                    debug_log("[VORTEX] power clicked (no-op; see Start Menu)\n");
                    return false;
                }

                if self.show_logout_confirm {
                    if self.logout_cancel_r.contains(point) {
                        self.show_logout_confirm = false;
                        return true;
                    }
                    if self.logout_confirm_r.contains(point) {
                        self.show_logout_confirm = false;
                        if request_session_action(SessionAction::Logout) {
                            debug_log("[VORTEX] logout requested via sessiond\n");
                        } else {
                            debug_log("[VORTEX] logout request failed\n");
                        }
                        return true;
                    }
                    // click elsewhere on confirm open: close it
                    self.show_logout_confirm = false;
                    return true;
                }
                if self.launcher_zone.contains(point) {
                    self.show_system_menu = false;
                    self.system_menu_hover = None;
                    if self.start_menu.is_open() {
                        self.start_menu.close();
                    } else {
                        self.sidebar.close();
                        let _ = self.workspace_switcher.close();
                        let _ = self.search_palette.close();
                        self.start_menu.open_menu();
                    }
                    return true;
                }
                if self.search_zone.contains(point) {
                    return self.open_search_palette();
                }
                if self.trash_zone.contains(point) {
                    // Open Files at the trash path (same action as the old desktop icon).
                    return self.open_app_from_ui(
                        AppId::Files,
                        monotonic_millis(),
                        LaunchSource::Shortcut,
                    );
                }
                if self.overview_zone.contains(point) {
                    return self.toggle_workspace_switcher();
                }
                if self.sidebar_zone.contains(point) {
                    return self.toggle_sidebar(monotonic_millis());
                }
                if self.settings_zone.contains(point) {
                    return self.open_app_from_ui(
                        AppId::Settings,
                        monotonic_millis(),
                        LaunchSource::Shortcut,
                    );
                }
                if let Some(idx) = icon_at(&self.desktop_icons, point) {
                    return self.handle_desktop_icon_click(idx, monotonic_millis());
                }
                // Pinned dock icons share the exact same open path as Start Menu
                // tiles (`open_app_from_ui` → `handle_app_click` → `launch_app`).
                // Only the launch-trace source tag differs (`dock` vs `shell`).
                for (rect, zone) in &self.dock_zones {
                    if rect.contains(point) {
                        return match zone {
                            DockZone::App(app_id) => self.open_app_from_ui(
                                *app_id,
                                monotonic_millis(),
                                LaunchSource::Dock,
                            ),
                            DockZone::Placeholder => false,
                        };
                    }
                }
                for (rect, win_id) in &self.running_zones {
                    if rect.contains(point) {
                        return self.activate_running_window(*win_id, monotonic_millis());
                    }
                }
                let changed = !self.selected_icons.is_empty();
                self.clear_desktop_selection();
                changed
            }
            Event::MouseDown { x, y, button } if button == 0 => {
                // The release activates/dismisses the menu. Do not change its selection on press.
                if self.context_menu.is_some() {
                    return true;
                }
                let point = Point::new(x, y);
                if self.show_sound_popover
                    && self
                        .sound_popover_rect(self.screen_w, self.screen_h)
                        .contains(point)
                {
                    return self.handle_sound_slider(event);
                }
                if let Some(item) = self.top_panel_item_at_point(point) {
                    self.context_menu = None;
                    self.set_top_panel_focus(Some(item));
                    return true;
                }
                if self.show_system_menu {
                    let menu = system_menu_rect(self.brand_zone, self.screen_w);
                    if menu.contains(point) {
                        return true;
                    }
                    self.show_system_menu = false;
                    self.system_menu_hover = None;
                    if self.launcher_zone.contains(point) {
                        return true;
                    }
                    self.suppress_next_click = true;
                    return true;
                }
                self.set_top_panel_focus(None);
                if self.search_zone.contains(point) {
                    return true;
                }
                if self.trash_zone.contains(point) {
                    return true;
                }
                if self.overview_zone.contains(point) {
                    return true;
                }
                if self.sidebar_zone.contains(point) {
                    return true;
                }
                self.settings_hover = self.settings_zone.contains(point);
                if self.settings_zone.contains(point) {
                    if let Some(app) = self
                        .apps
                        .iter_mut()
                        .find(|app| app.app_id == AppId::Settings)
                    {
                        app.last_click_at = monotonic_millis();
                    }
                    return true;
                }
                for (rect, zone) in &self.dock_zones {
                    if rect.contains(point) {
                        if let DockZone::App(app_id) = zone {
                            if let Some(app) =
                                self.apps.iter_mut().find(|app| app.app_id == *app_id)
                            {
                                app.last_click_at = monotonic_millis();
                            }
                        }
                        return true;
                    }
                }
                for (rect, win_id) in &self.running_zones {
                    if rect.contains(point) {
                        if let Some(entry) = self
                            .running_apps
                            .iter_mut()
                            .find(|entry| entry.win_id == *win_id)
                        {
                            entry.last_click_at = monotonic_millis();
                        }
                        return true;
                    }
                }
                if let Some(idx) = icon_at(&self.desktop_icons, point) {
                    self.select_only_desktop_icon(idx);
                } else {
                    self.arm_desktop_marquee(point);
                }
                true
            }
            Event::MouseDown { x, y, button } if button == 1 => {
                let point = Point::new(x, y);
                if let Some(item) = self.top_panel_item_at_point(point) {
                    let _ = self.set_top_panel_focus(Some(item));
                    return self.activate_top_panel_item(item, true);
                }
                if self.show_system_menu {
                    self.show_system_menu = false;
                    self.system_menu_hover = None;
                }
                self.set_top_panel_focus(None);
                self.settings_hover = self.settings_zone.contains(point);
                if self.settings_zone.contains(point) {
                    return true;
                }
                for (rect, zone) in &self.dock_zones {
                    if rect.contains(point) {
                        if let DockZone::App(app_id) = zone {
                            if let Some(app) =
                                self.apps.iter_mut().find(|app| app.app_id == *app_id)
                            {
                                app.last_click_at = monotonic_millis();
                            }
                        }
                        return true;
                    }
                }
                for (rect, win_id) in &self.running_zones {
                    if rect.contains(point) {
                        if let Some(entry) = self
                            .running_apps
                            .iter_mut()
                            .find(|entry| entry.win_id == *win_id)
                        {
                            entry.last_click_at = monotonic_millis();
                        }
                        return true;
                    }
                }
                self.end_selection_gesture();
                if let Some(idx) = icon_at(&self.desktop_icons, point) {
                    if !self.selected_icons.contains(&idx) {
                        self.select_only_desktop_icon(idx);
                    }
                } else {
                    self.clear_desktop_selection();
                }
                self.context_menu = Some(make_context_menu(
                    x,
                    y,
                    self.screen_w,
                    self.screen_h,
                    !self.selected_icons.is_empty(),
                    self.selected_file_paths().is_ok(),
                ));
                true
            }
            Event::KeyPress {
                keycode,
                pressed: true,
                ctrl: true,
                shift,
                ..
            } if self.top_panel_focus.is_none()
                && !self.show_calendar_popover
                && !self.show_network_popover
                && !self.show_sound_popover
                && !self.show_notif_panel
                && !self.show_logout_confirm
                && !self.show_system_menu =>
            {
                self.context_menu = None;
                match keycode {
                    0x2E => self.copy_desktop_files(false, shift),
                    0x2D => self.copy_desktop_files(true, false),
                    0x2F => self.paste_desktop_files(),
                    0x31 if shift => self.create_desktop_item(true),
                    0x1E => {
                        self.selected_icons = self
                            .desktop_icons
                            .iter()
                            .enumerate()
                            .filter_map(|(i, icon)| {
                                matches!(
                                    icon.kind,
                                    DesktopIconKind::File
                                        | DesktopIconKind::Image
                                        | DesktopIconKind::DesktopEntry
                                        | DesktopIconKind::Folder
                                )
                                .then_some(i)
                            })
                            .collect();
                        true
                    }
                    _ => false,
                }
            }
            Event::KeyPress {
                keycode: 0x3F,
                pressed: true,
                ..
            } => {
                self.reload_desktop_icons();
                true
            }
            Event::FocusChanged { focused: true } => {
                self.reload_desktop_icons();
                true
            }
            Event::Key('\x1b') => {
                let mut did = self.context_menu.take().is_some();
                if self.show_system_menu {
                    self.show_system_menu = false;
                    self.system_menu_hover = None;
                    did = true;
                }
                if self.show_calendar_popover {
                    self.show_calendar_popover = false;
                    did = true;
                }
                if self.show_network_popover {
                    self.show_network_popover = false;
                    self.network_settings_focused = false;
                    did = true;
                }
                if self.show_sound_popover {
                    self.show_sound_popover = false;
                    self.sound_settings_focused = false;
                    did = true;
                }
                if self.show_notif_panel {
                    self.show_notif_panel = false;
                    did = true;
                }
                if self.show_logout_confirm {
                    self.show_logout_confirm = false;
                    did = true;
                }
                if self.search_palette.close() {
                    did = true;
                }
                if self.workspace_switcher.close() {
                    did = true;
                }
                if self.sidebar.close() {
                    did = true;
                }
                self.show_datetime_tooltip = false;
                did
            }
            Event::FocusChanged { focused: false } => {
                let mut dirty = self.set_top_panel_focus(None);
                if self.show_system_menu {
                    self.show_system_menu = false;
                    self.system_menu_hover = None;
                    dirty = true;
                }
                if self.show_network_popover {
                    self.show_network_popover = false;
                    self.network_settings_focused = false;
                    dirty = true;
                }
                if self.top_panel_hover.take().is_some() {
                    dirty = true;
                }
                if self.show_datetime_tooltip {
                    self.show_datetime_tooltip = false;
                    dirty = true;
                }
                dirty
            }
            Event::KeyPress {
                keycode: 1,
                pressed: true,
                ..
            } => {
                if self.context_menu.take().is_some() {
                    return true;
                }
                if self.show_system_menu {
                    self.show_system_menu = false;
                    self.system_menu_hover = None;
                    true
                } else {
                    false
                }
            }
            Event::KeyPress {
                keycode: KEY_TAB,
                pressed: true,
                shift,
                ..
            } => {
                if self.network_popover_keyboard_toggle() {
                    true
                } else if self.sound_popover_keyboard_toggle() {
                    true
                } else {
                    self.top_panel_focus_step(shift)
                }
            }
            Event::KeyPress {
                keycode: KEY_ENTER,
                pressed: true,
                ..
            } => {
                if self.show_network_popover && self.network_settings_focused {
                    self.open_network_settings()
                } else if self.show_sound_popover && self.sound_settings_focused {
                    self.open_sound_settings()
                } else {
                    self.top_panel_focus
                        .map(|item| self.activate_top_panel_item(item, false))
                        .unwrap_or(false)
                }
            }
            Event::KeyPress {
                keycode: KEY_SPACE,
                pressed: true,
                ..
            } => {
                if self.show_network_popover && self.network_settings_focused {
                    self.open_network_settings()
                } else if self.show_sound_popover && self.sound_settings_focused {
                    self.open_sound_settings()
                } else {
                    self.top_panel_focus
                        .map(|item| self.activate_top_panel_item(item, true))
                        .unwrap_or(false)
                }
            }
            Event::MouseMove { x, y } => {
                if self.show_sound_popover && self.sound_slider.dragging {
                    return self.handle_sound_slider(event);
                }
                if self.selection_state != DesktopSelectState::Idle {
                    self.update_desktop_marquee(Point::new(x, y));
                    return true;
                }
                let point = Point::new(x, y);
                let previous_system_menu_hover = self.system_menu_hover;
                self.system_menu_hover = if self.show_system_menu {
                    let menu = system_menu_rect(self.brand_zone, self.screen_w);
                    SYSTEM_MENU_ITEMS
                        .iter()
                        .enumerate()
                        .find(|(index, _)| system_menu_item_rect(menu, *index).contains(point))
                        .map(|(index, _)| index)
                } else {
                    None
                };
                let prev = self.hover;
                self.hover = None;
                for (i, (rect, _)) in self.dock_zones.iter().enumerate() {
                    if rect.contains(point) {
                        self.hover = Some(i);
                        break;
                    }
                }
                let prev_running = self.running_hover;
                self.running_hover = None;
                for (i, (rect, _)) in self.running_zones.iter().enumerate() {
                    if rect.contains(point) {
                        self.running_hover = Some(i);
                        break;
                    }
                }
                // Reset the tooltip timer whenever the hovered cell changes
                // (including leaving the strip entirely), so the >300ms dwell
                // only counts continuous rest on one item.
                if self.running_hover != prev_running {
                    self.running_hover_since = self.running_hover.map(|_| monotonic_millis());
                }
                let prev_settings = self.settings_hover;
                self.settings_hover = self.settings_zone.contains(point);
                let prev_launcher = self.launcher_hover;
                self.launcher_hover = self.launcher_zone.contains(point);
                let prev_overview = self.overview_hover;
                self.overview_hover = self.overview_zone.contains(point);
                let prev_search = self.search_hover;
                self.search_hover = self.search_zone.contains(point);
                let prev_trash = self.trash_hover;
                self.trash_hover = self.trash_zone.contains(point);
                let prev_top_hover = self.top_panel_hover;
                self.top_panel_hover = self.top_panel_item_at_point(point);
                let prev_network_focus = self.network_settings_focused;
                if self.show_network_popover {
                    self.network_settings_focused = self.network_settings_btn.contains(point);
                }
                if self.settings_hover != prev_settings
                    || self.launcher_hover != prev_launcher
                    || self.overview_hover != prev_overview
                    || self.search_hover != prev_search
                    || self.trash_hover != prev_trash
                    || self.top_panel_hover != prev_top_hover
                    || self.network_settings_focused != prev_network_focus
                    || self.system_menu_hover != previous_system_menu_hover
                {
                    return true;
                }

                // Date/time hover for tooltip (no busy, just flag)
                let p = Point::new(x, y);
                let prev_tip = self.show_datetime_tooltip;
                self.show_datetime_tooltip = self.datetime_zone.contains(p)
                    && !self.show_calendar_popover
                    && self.top_panel_focus != Some(TOP_ITEM_DATETIME);
                if self.show_datetime_tooltip != prev_tip {
                    return true;
                }

                self.hover != prev
                    || self.running_hover != prev_running
                    || self.launcher_hover != prev_launcher
                    || self.overview_hover != prev_overview
                    || self.search_hover != prev_search
                    || self.trash_hover != prev_trash
                    || self.top_panel_hover != prev_top_hover
                    || self.network_settings_focused != prev_network_focus
                    || self.show_datetime_tooltip != prev_tip
            }
            Event::MouseUp { x, y, button } if button == 0 => {
                if self.show_sound_popover && self.sound_slider.dragging {
                    return self.handle_sound_slider(event);
                }
                match self.selection_state {
                    DesktopSelectState::Dragging { .. } => {
                        self.update_desktop_marquee(Point::new(x, y));
                        self.suppress_next_click = true;
                        self.end_selection_gesture();
                        return true;
                    }
                    DesktopSelectState::Armed { .. } => {
                        // Simple click on empty desktop — clear selection.
                        self.clear_desktop_selection();
                        self.end_selection_gesture();
                        return true;
                    }
                    DesktopSelectState::Idle => {}
                }
                false
            }
            Event::Tick => {
                if self.start_menu.refresh_identity(monotonic_millis()) {
                    return true;
                }
                let now = monotonic_millis();
                let mut dirty = self.advance_calendar_load() || wallpaper_worker::pending();
                #[cfg(feature = "stress")]
                self.run_stress_cycle();
                if self.sync_app_registry(now, false) {
                    dirty = true;
                }
                if self.refresh_sidebar_telemetry(now) {
                    dirty = true;
                }
                if self.refresh_network_state_if_due(now) {
                    dirty = true;
                }
                if self.refresh_audio_state_if_due(now) {
                    dirty = true;
                }
                self.log_diagnostics_if_due(now);
                if now < self.next_status_poll_ms {
                    return dirty;
                }
                self.next_status_poll_ms = now.saturating_add(STATUS_POLL_MS);
                if self.refresh_status() {
                    dirty = true;
                }
                dirty
            }
            _ => false,
        }
    }

    fn event_poll_counters(&mut self, counters: EventPollCounters) -> bool {
        let wrong_window_delta = counters
            .wrong_window_replies
            .wrapping_sub(self.last_wrong_window_replies);
        self.last_wrong_window_replies = counters.wrong_window_replies;
        self.events_dropped = self.events_dropped.saturating_add(wrong_window_delta);
        self.last_display_polls = counters.display_polls;
        self.last_events_available = counters.events_available;
        self.last_events_dequeued = counters.events_dequeued;
        self.last_local_ticks = counters.local_ticks;
        self.last_interleaved_polls = counters.interleaved_polls;
        let mut dirty = false;
        if (1..=4).contains(&counters.active_workspace_id)
            && self.current_workspace != counters.active_workspace_id
        {
            self.current_workspace = counters.active_workspace_id;
            dirty = true;
        }
        let presentation = if counters.integrated_top_panel {
            PanelPresentation::MaximizedIntegrated
        } else {
            PanelPresentation::Floating
        };
        if self.top_panel_presentation != presentation {
            self.top_panel_presentation = presentation;
            debug_log("[VORTEX] top_panel event mode=");
            debug_log(if presentation.integrated() {
                "maximized-integrated"
            } else {
                "floating"
            });
            debug_log(" workspace=");
            debug_log_u32(self.current_workspace as u32);
            debug_log("\n");
            dirty = true;
        }
        dirty
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

#[cfg(not(test))]
fn application_main(argc: u64, argv: *const *const u8) -> ! {
    if lock_presenter::requested(argc, argv) {
        lock_presenter::run();
    }
    debug_log("[VORTEX] starting\n");

    // Resolve display_server endpoint (spin until ready).
    let display_ep = loop {
        if let Some(ep) = nameserver_lookup("display_server") {
            break ep;
        }
        process_yield();
    };

    let mut shell = VortexShell::new(display_ep);

    // Query physical framebuffer dimensions before allocating the SHM window.
    // This ensures the shell canvas matches the actual screen, not the image size.
    let metrics = query_display_metrics(display_ep).unwrap_or_else(|| {
        debug_log("[VORTEX] GET_SCREEN_INFO failed, using fallback resolution\n");
        DisplayMetrics::safe_fallback()
    });
    let screen_w = metrics.width_px;
    let screen_h = metrics.height_px;

    debug_log("[VORTEX] screen ");
    debug_log_u32(screen_w);
    debug_log("x");
    debug_log_u32(screen_h);
    debug_log("\n");

    let surface_bytes = u64::from(screen_w)
        .checked_mul(u64::from(screen_h))
        .and_then(|pixels| pixels.checked_mul(core::mem::size_of::<u32>() as u64))
        .unwrap_or(0);
    debug_log("[VORTEX-SURFACE] dimensions=");
    debug_log_u32(screen_w);
    debug_log("x");
    debug_log_u32(screen_h);
    debug_log(" stride_bytes=");
    debug_log_u64(u64::from(screen_w) * core::mem::size_of::<u32>() as u64);
    debug_log(" surface_bytes=");
    debug_log_u64(surface_bytes);
    debug_log(" compositor_target=");
    debug_log_u32(metrics.width_px);
    debug_log("x");
    debug_log_u32(metrics.height_px);
    debug_log("\n");

    // Create the desktop-layer window in one shot (Desktop + Fullscreen + no chrome).
    // Creating as Normal first used to place the window at y=titlebar (50) and only
    // later reconfigure it; that race left incomplete chrome after session activate.
    let mut window = loop {
        match Window::connect_with_flags(
            WindowConfig {
                width: screen_w,
                height: screen_h,
                title: "Vortex Shell",
                decoration: sunlight_ui::WindowDecoration::Normal,
            },
            DESKTOP_LAYER_FLAGS,
        ) {
            Some(w) => break w,
            None => process_yield(),
        }
    };

    // Keep configure as a belt-and-suspenders reassert of desktop-layer flags.
    window.configure_flags(DESKTOP_LAYER_FLAGS);
    if let Some(binding) = session_component_hello() {
        if session_component_ready(binding) {
            set_session_binding(binding);
            debug_log("[VORTEX] session component ready\n");
        } else {
            debug_log("[VORTEX] session ready notify failed\n");
        }
    } else {
        debug_log("[VORTEX] session hello unavailable\n");
    }
    debug_log("[VORTEX] desktop layer registered, entering event loop\n");

    window.run(&mut shell);
    ProcessExit::exit(0);
}

/// Minimal decimal logger for u32 (avoids pulling in format!/alloc).
fn debug_log_u32(mut n: u32) {
    let mut buf = [0u8; 10];
    let mut len = 0usize;
    if n == 0 {
        debug_log("0");
        return;
    }
    while n > 0 {
        buf[len] = b'0' + (n % 10) as u8;
        n /= 10;
        len += 1;
    }
    // buf is reversed — print digits in correct order
    let mut s = [0u8; 11];
    for i in 0..len {
        s[i] = buf[len - 1 - i];
    }
    if let Ok(text) = core::str::from_utf8(&s[..len]) {
        debug_log(text);
    }
}

/// Minimal decimal logger for u64 (avoids formatting and allocator recursion).
fn debug_log_u64(mut n: u64) {
    let mut buf = [0u8; 20];
    let mut len = 0usize;
    if n == 0 {
        debug_log("0");
        return;
    }
    while n > 0 {
        buf[len] = b'0' + (n % 10) as u8;
        n /= 10;
        len += 1;
    }
    let mut output = [0u8; 20];
    let mut index = 0usize;
    while index < len {
        output[index] = buf[len - 1 - index];
        index += 1;
    }
    if let Ok(text) = core::str::from_utf8(&output[..len]) {
        debug_log(text);
    }
}

#[cfg(feature = "stress")]
fn append_u64(out: &mut String, mut value: u64) {
    let mut digits = [0u8; 20];
    let mut len = 0usize;
    if value == 0 {
        out.push('0');
        return;
    }
    while value > 0 {
        digits[len] = b'0' + (value % 10) as u8;
        value /= 10;
        len += 1;
    }
    while len > 0 {
        len -= 1;
        out.push(digits[len] as char);
    }
}

fn open_error_notification(err: sun_open::OpenError, path: &str) -> (&'static str, &'static str) {
    match err {
        sun_open::OpenError::NoAssociation => (
            "Cannot open file",
            "No application is registered for this file type",
        ),
        sun_open::OpenError::InvalidDesktopEntry => (
            "Cannot open shortcut",
            "The desktop entry file is invalid or missing Exec=",
        ),
        sun_open::OpenError::MissingPath => ("Cannot open file", "Missing file path"),
        sun_open::OpenError::PathTooLong => ("Cannot open file", "Path is too long"),
        sun_open::OpenError::LaunchFailed(_) => {
            debug_log("[VORTEX] open failed for ");
            debug_log(path);
            debug_log("\n");
            (
                "Cannot open file",
                "Unable to launch the default application",
            )
        }
    }
}

fn launch_error_text(err: sun_exec::LaunchError) -> &'static str {
    match err {
        sun_exec::LaunchError::AppNotFound => "app not found",
        sun_exec::LaunchError::InvalidCommand => "invalid command",
        sun_exec::LaunchError::SpawnFailed(_) => "spawn failed",
        sun_exec::LaunchError::PermissionDenied => "permission denied",
        sun_exec::LaunchError::DisplayUnavailable => "display unavailable",
        sun_exec::LaunchError::TooManyArgs => "too many arguments",
        sun_exec::LaunchError::ArgTooLong => "argument too long",
        sun_exec::LaunchError::InvalidBundle => "invalid application bundle",
        sun_exec::LaunchError::UnsupportedBundleFormat => "unsupported application bundle format",
        sun_exec::LaunchError::UnsupportedRuntime => "unsupported application runtime",
        sun_exec::LaunchError::MissingEntry => "application entry is missing",
    }
}

#[cfg(not(test))]
#[cfg(not(feature = "native-svg"))]
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    debug_log("[VORTEX] panic");
    if let Some(loc) = info.location() {
        debug_log(" at ");
        debug_log(loc.file());
        debug_log(":");
        debug_log_u32(loc.line());
        debug_log(":");
        debug_log_u32(loc.column());
    }
    debug_log("\n");
    loop {
        process_yield();
    }
}

#[cfg(all(not(test), feature = "native-svg", target_os = "sunlightos"))]
fn main() {
    let (argc, argv, _envp) = sunlight_libc::std_runtime::startup_args();
    application_main(argc, argv);
}
