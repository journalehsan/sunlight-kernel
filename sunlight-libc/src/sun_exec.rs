//! Shared app launcher used by `sun-exec` and GUI launch entry points.
//!
//! This intentionally stays policy-light: it resolves an app id or command,
//! emits timing trace points, then calls the existing spawn syscall wrapper.
//! TODO: nice_d profile lookup.
//! TODO: VIP launch flag.
//! TODO: scheduler bypass lanes.

use sunlight_ipc::{
    application::Application,
    debug_log,
    launch_trace::{self, LaunchSource, LaunchTrace},
    monotonic_millis,
};

use crate::{self as libc, Errno, MAX_ARGS, MAX_PATH};

const MAX_ARG_LEN: usize = 96;
const MAX_MANIFEST_BYTES: usize = 8192;
const MAX_BUNDLE_PATH: usize = MAX_PATH - 14;
const CHRONOS_RUNTIME_PATH: &[u8] = b"/bin/sunlight-chronos";
const CHRONOS_BUNDLE_ARG_COUNT: usize = 11;
pub const ACTION_ALIAS_MODEL_VERSION: u16 = 1;

/// Runtime selected by a validated external application bundle.  Native
/// applications keep using the established executable resolver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeKind {
    Native,
    Chronos,
    Helios,
}

/// Validated external launch metadata.  It deliberately contains only
/// guest-facing metadata and bounded byte slices; capabilities stay owned by
/// the native process that opens the scoped roots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ApplicationLaunchRequest<'a> {
    pub app_id: &'a [u8],
    pub display_name: &'a [u8],
    pub runtime: RuntimeKind,
    pub entry: &'a [u8],
    pub bundle_root: &'a [u8],
    pub documents_read_write: bool,
}

/// The authoritative bounded Control Panel page registry. These are the only
/// page identifiers accepted by typed settings dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlPanelPage {
    Wallpaper,
    Display,
    AboutComputer,
    AboutOs,
    Network,
    PowerThermal,
    DateTime,
    LoginSession,
    UsersGroups,
    OnlineAccounts,
    Sound,
}

/// Public, path-free metadata from the canonical launcher registry.
///
/// The executable mapping remains private to `sun_exec`. Consumers such as
/// Wise Owl may inspect only canonical IDs, display names, and explicit
/// locale-bound aliases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegisteredAlias {
    locale: &'static str,
    value: &'static str,
}

impl RegisteredAlias {
    pub const fn locale(self) -> &'static str {
        self.locale
    }

    pub const fn value(self) -> &'static str {
        self.value
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ApplicationRegistryEntry {
    canonical_id: &'static str,
    display_name: &'static str,
    aliases: &'static [RegisteredAlias],
    executable: &'static [u8],
}

impl ApplicationRegistryEntry {
    pub const fn canonical_id(self) -> &'static str {
        self.canonical_id
    }

    pub const fn display_name(self) -> &'static str {
        self.display_name
    }

    pub const fn aliases(self) -> &'static [RegisteredAlias] {
        self.aliases
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsPageRegistryEntry {
    page: ControlPanelPage,
    display_name: &'static str,
    aliases: &'static [RegisteredAlias],
}

impl SettingsPageRegistryEntry {
    pub const fn canonical_id(self) -> &'static str {
        // Canonical IDs are ASCII by construction.
        match core::str::from_utf8(self.page.id()) {
            Ok(id) => id,
            Err(_) => "",
        }
    }

    pub const fn page(self) -> ControlPanelPage {
        self.page
    }

    pub const fn display_name(self) -> &'static str {
        self.display_name
    }

    pub const fn aliases(self) -> &'static [RegisteredAlias] {
        self.aliases
    }
}

macro_rules! aliases {
    ($(($locale:literal, $value:literal)),* $(,)?) => {
        &[$(RegisteredAlias { locale: $locale, value: $value }),*]
    };
}

static APPLICATION_REGISTRY: &[ApplicationRegistryEntry] = &[
    ApplicationRegistryEntry {
        canonical_id: "sunlight-docview",
        display_name: "Document Viewer",
        aliases: aliases![("en", "docview"), ("en", "document-viewer")],
        executable: b"/bin/sunlight-docview",
    },
    ApplicationRegistryEntry {
        canonical_id: "voice-recorder",
        display_name: "Sunlight Voice Recorder",
        aliases: aliases![
            ("en", "recorder"),
            ("en", "sunlight-voice-recorder"),
            ("fa", "ضبط صدا")
        ],
        executable: b"/bin/voice-recorder",
    },
    ApplicationRegistryEntry {
        canonical_id: Application::Calculator.id(),
        display_name: Application::Calculator.display_name(),
        aliases: aliases![("en", "calc"), ("fa", "ماشین حساب")],
        executable: b"/bin/calculator",
    },
    ApplicationRegistryEntry {
        canonical_id: "welcome",
        display_name: "Welcome",
        aliases: aliases![("en", "wiseowl-welcome"), ("en", "sunlight-welcome")],
        executable: b"/bin/welcome",
    },
    ApplicationRegistryEntry {
        canonical_id: "wiseowl",
        display_name: "Wise Owl",
        aliases: aliases![
            ("en", "wise-owl"),
            ("en", "wiseowl-console"),
            ("fa", "جغد دانا")
        ],
        executable: b"/bin/wiseowl",
    },
    ApplicationRegistryEntry {
        canonical_id: "terminal",
        display_name: "Terminal",
        aliases: aliases![("en", "term"), ("en", "sunlight-terminal")],
        executable: b"/bin/sunlight-terminal",
    },
    ApplicationRegistryEntry {
        canonical_id: "chronos",
        display_name: "Chronos",
        aliases: aliases![("en", "sunlight-chronos"), ("en", "sunlight-dos-terminal")],
        executable: b"/Applications/ChronosDosShell.sunapp",
    },
    ApplicationRegistryEntry {
        canonical_id: "settings",
        display_name: "Settings",
        aliases: aliases![("en", "control-panel"), ("en", "preferences")],
        executable: b"/bin/control-panel",
    },
    ApplicationRegistryEntry {
        canonical_id: Application::Files.id(),
        display_name: Application::Files.display_name(),
        aliases: aliases![
            ("en", "file-manager"),
            ("en", "sunlight-files"),
            ("fa", "پرونده‌ها")
        ],
        executable: b"/bin/sunlight-files",
    },
    ApplicationRegistryEntry {
        canonical_id: "tasks",
        display_name: "Tasks",
        aliases: aliases![("en", "task-manager"), ("en", "sunlight-tasks")],
        executable: b"/bin/sunlight-tasks",
    },
    ApplicationRegistryEntry {
        canonical_id: "eyes",
        display_name: "Eyes",
        aliases: aliases![],
        executable: b"/bin/eyes",
    },
    ApplicationRegistryEntry {
        canonical_id: "bench",
        display_name: "SunBench",
        aliases: aliases![("en", "sunbench"), ("en", "sunlight-bench")],
        executable: b"/bin/sunbench",
    },
    ApplicationRegistryEntry {
        canonical_id: "sunlight-edit",
        display_name: "Text Editor",
        aliases: aliases![
            ("en", "sunlight-text"),
            ("en", "edit"),
            ("en", "text-editor")
        ],
        executable: b"/bin/sunlight-edit",
    },
    ApplicationRegistryEntry {
        canonical_id: "light-lens",
        display_name: "Light Lens",
        aliases: aliases![("en", "photos"), ("en", "photo-viewer")],
        executable: b"/bin/light-lens",
    },
    ApplicationRegistryEntry {
        canonical_id: "calendar",
        display_name: "Calendar",
        aliases: aliases![("en", "sunlight-calendar")],
        executable: b"/bin/sunlight-calendar",
    },
    ApplicationRegistryEntry {
        canonical_id: "clock",
        display_name: "Sunlight Clock",
        aliases: aliases![("en", "sunlight-clock")],
        executable: b"/bin/sunlight-clock",
    },
    ApplicationRegistryEntry {
        canonical_id: "rappid-rabbit",
        display_name: "Rappid Rabbit",
        aliases: aliases![("en", "rabbit")],
        executable: b"/bin/rappid-rabbit",
    },
    ApplicationRegistryEntry {
        canonical_id: "sunlight-api-lab",
        display_name: "API Lab",
        aliases: aliases![("en", "api-lab")],
        executable: b"/bin/sunlight-api-lab",
    },
    ApplicationRegistryEntry {
        canonical_id: "sunlight-empires",
        display_name: "Sunlight Empires",
        aliases: aliases![("en", "empires")],
        executable: b"/bin/sunlight-empires",
    },
    ApplicationRegistryEntry {
        canonical_id: "silicon-echoes",
        display_name: "Silicon Echoes",
        aliases: aliases![("en", "silicon")],
        executable: b"/bin/silicon-echoes",
    },
    ApplicationRegistryEntry {
        canonical_id: "emoji-picker",
        display_name: "Emoji Picker",
        aliases: aliases![("en", "emoji"), ("en", "picker")],
        executable: b"/bin/emoji-picker",
    },
    ApplicationRegistryEntry {
        canonical_id: "sun-open",
        display_name: "Sun Open",
        aliases: aliases![],
        executable: b"/bin/sun-open",
    },
    ApplicationRegistryEntry {
        canonical_id: "btop",
        display_name: "Btop",
        aliases: &[],
        executable: b"/Applications/Btop.sunapp",
    },
    ApplicationRegistryEntry {
        canonical_id: "git",
        display_name: "Git",
        aliases: &[],
        executable: b"/Applications/Git.sunapp",
    },
    #[cfg(feature = "helios-wayland-sunapp-test")]
    ApplicationRegistryEntry {
        canonical_id: "sunlight-canvas",
        display_name: "Sunlight Canvas",
        aliases: &[],
        executable: b"/Applications/SunlightCanvas.sunapp",
    },
    #[cfg(feature = "helios-dynamic-elf-probe")]
    ApplicationRegistryEntry {
        canonical_id: "elf-pie",
        display_name: "ELF pie probe",
        aliases: &[],
        executable: b"/Applications/elf-pie.sunapp",
    },
    #[cfg(feature = "helios-dynamic-elf-probe")]
    ApplicationRegistryEntry {
        canonical_id: "elf-exec",
        display_name: "ELF exec probe",
        aliases: &[],
        executable: b"/Applications/elf-exec.sunapp",
    },
    #[cfg(feature = "helios-dynamic-elf-probe")]
    ApplicationRegistryEntry {
        canonical_id: "elf-static",
        display_name: "ELF static probe",
        aliases: &[],
        executable: b"/Applications/elf-static.sunapp",
    },
    #[cfg(feature = "helios-dynamic-elf-relocation-fixture")]
    ApplicationRegistryEntry {
        canonical_id: "elf-relocation",
        display_name: "ELF relocation probe",
        aliases: &[],
        executable: b"/Applications/elf-relocation.sunapp",
    },
    #[cfg(feature = "helios-dynamic-elf-shared-fixture")]
    ApplicationRegistryEntry {
        canonical_id: "elf-shared",
        display_name: "ELF shared library probe",
        aliases: &[],
        executable: b"/Applications/elf-shared.sunapp",
    },
    #[cfg(feature = "helios-dynamic-elf-shared-fixture")]
    ApplicationRegistryEntry {
        canonical_id: "elf-real",
        display_name: "ELF toolchain library probe",
        aliases: &[],
        executable: b"/Applications/elf-real.sunapp",
    },
    #[cfg(feature = "helios-dynamic-elf-shared-fixture")]
    ApplicationRegistryEntry {
        canonical_id: "elf-graph",
        display_name: "ELF dependency graph probe",
        aliases: &[],
        executable: b"/Applications/elf-graph.sunapp",
    },
    #[cfg(feature = "helios-dynamic-elf-tls-fixture")]
    ApplicationRegistryEntry {
        canonical_id: "elf-tls",
        display_name: "ELF static TLS probe",
        aliases: &[],
        executable: b"/Applications/elf-tls.sunapp",
    },
    #[cfg(feature = "helios-dynamic-elf-tls-fixture")]
    ApplicationRegistryEntry {
        canonical_id: "elf-tls-init",
        display_name: "ELF initialized TLS control",
        aliases: &[],
        executable: b"/Applications/elf-tls-init.sunapp",
    },
    #[cfg(feature = "helios-dynamic-elf-tls-fixture")]
    ApplicationRegistryEntry {
        canonical_id: "elf-tls-shared",
        display_name: "ELF shared TLS probe",
        aliases: &[],
        executable: b"/Applications/elf-tls-shared.sunapp",
    },
    #[cfg(feature = "helios-runtime-mmap")]
    ApplicationRegistryEntry {
        canonical_id: "elf-mmap",
        display_name: "Helios anonymous mapping probe",
        aliases: &[],
        executable: b"/Applications/elf-mmap.sunapp",
    },
    #[cfg(feature = "helios-qalculate-probe")]
    ApplicationRegistryEntry {
        canonical_id: "qalculate",
        display_name: "Qalculate!",
        aliases: &[],
        executable: b"/Applications/Qalculate.sunapp",
    },
    ApplicationRegistryEntry {
        canonical_id: "dos-navigator",
        display_name: "DOS Navigator 1.51",
        aliases: aliases![],
        executable: b"/Applications/DosNavigator.sunapp",
    },
    ApplicationRegistryEntry {
        canonical_id: "mines",
        display_name: "Sunlight Mines",
        aliases: aliases![("en", "sunlight-mines")],
        executable: b"/Applications/SunlightMines.sunapp",
    },
    ApplicationRegistryEntry {
        canonical_id: "melody-mina",
        display_name: "Melody Mina",
        aliases: aliases![("en", "music"), ("en", "music-player"), ("en", "melody")],
        executable: b"/bin/melody-mina",
    },
];

static SETTINGS_PAGE_REGISTRY: &[SettingsPageRegistryEntry] = &[
    SettingsPageRegistryEntry {
        page: ControlPanelPage::Wallpaper,
        display_name: "Wallpaper",
        aliases: aliases![("fa", "پس‌زمینه")],
    },
    SettingsPageRegistryEntry {
        page: ControlPanelPage::Display,
        display_name: "Display",
        aliases: aliases![("en", "monitor"), ("fa", "نمایشگر")],
    },
    SettingsPageRegistryEntry {
        page: ControlPanelPage::AboutComputer,
        display_name: "About Computer",
        aliases: aliases![("en", "computer"), ("fa", "درباره رایانه")],
    },
    SettingsPageRegistryEntry {
        page: ControlPanelPage::AboutOs,
        display_name: "About SunlightOS",
        aliases: aliases![
            ("en", "about"),
            ("en", "about-sunlightos"),
            ("fa", "درباره سیستم")
        ],
    },
    SettingsPageRegistryEntry {
        page: ControlPanelPage::Network,
        display_name: "Network",
        aliases: aliases![("fa", "شبکه")],
    },
    SettingsPageRegistryEntry {
        page: ControlPanelPage::PowerThermal,
        display_name: "Power and Thermal",
        aliases: aliases![("en", "power"), ("en", "thermal"), ("fa", "توان")],
    },
    SettingsPageRegistryEntry {
        page: ControlPanelPage::DateTime,
        display_name: "Date and Time",
        aliases: aliases![
            ("en", "datetime"),
            ("en", "time"),
            ("en", "timezone"),
            ("fa", "تاریخ و زمان")
        ],
    },
    SettingsPageRegistryEntry {
        page: ControlPanelPage::LoginSession,
        display_name: "Login and Session",
        aliases: aliases![
            ("en", "session"),
            ("en", "startup"),
            ("en", "startup-apps"),
            ("fa", "ورود و نشست")
        ],
    },
    SettingsPageRegistryEntry {
        page: ControlPanelPage::UsersGroups,
        display_name: "Users & Groups",
        aliases: aliases![("en", "accounts")],
    },
    SettingsPageRegistryEntry {
        page: ControlPanelPage::Sound,
        display_name: "Sound",
        aliases: aliases![("en", "audio"), ("en", "volume"), ("fa", "صدا")],
    },
];

pub const fn application_registry() -> &'static [ApplicationRegistryEntry] {
    APPLICATION_REGISTRY
}

pub const fn settings_page_registry() -> &'static [SettingsPageRegistryEntry] {
    SETTINGS_PAGE_REGISTRY
}

impl ControlPanelPage {
    pub const fn from_id(id: &[u8]) -> Option<Self> {
        match id {
            b"wallpaper" => Some(Self::Wallpaper),
            b"display" => Some(Self::Display),
            b"about-computer" => Some(Self::AboutComputer),
            b"about-os" => Some(Self::AboutOs),
            b"network" => Some(Self::Network),
            b"power-thermal" => Some(Self::PowerThermal),
            b"date-time" => Some(Self::DateTime),
            b"login-session" => Some(Self::LoginSession),
            b"users-groups" => Some(Self::UsersGroups),
            b"sound" => Some(Self::Sound),
            b"online-accounts" => Some(Self::OnlineAccounts),
            _ => None,
        }
    }

    pub const fn id(self) -> &'static [u8] {
        match self {
            Self::Wallpaper => b"wallpaper",
            Self::Display => b"display",
            Self::AboutComputer => b"about-computer",
            Self::AboutOs => b"about-os",
            Self::Network => b"network",
            Self::PowerThermal => b"power-thermal",
            Self::DateTime => b"date-time",
            Self::LoginSession => b"login-session",
            Self::UsersGroups => b"users-groups",
            Self::Sound => b"sound",
            Self::OnlineAccounts => b"online-accounts",
        }
    }

    /// Compatibility parser for direct Control Panel CLI use. Typed executor
    /// dispatch deliberately uses `from_id` and therefore accepts canonical
    /// registry IDs only.
    pub fn from_cli_id(id: &[u8]) -> Option<Self> {
        if let Some(page) = Self::from_id(id) {
            return Some(page);
        }
        for entry in SETTINGS_PAGE_REGISTRY {
            if entry
                .aliases
                .iter()
                .any(|alias| alias.value.as_bytes() == id)
            {
                return Some(entry.page);
            }
        }
        None
    }
}

/// Typed request for a registered app ID. It contains no executable path,
/// arguments, environment, or command string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegisteredApplicationRequest<'a> {
    pub trace: LaunchTrace,
    pub source: LaunchSource,
    pub app_id: &'a [u8],
}

/// Typed request for an allowlisted Control Panel page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegisteredSettingsPageRequest {
    pub trace: LaunchTrace,
    pub source: LaunchSource,
    pub page: ControlPanelPage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchError {
    AppNotFound,
    InvalidCommand,
    SpawnFailed(Errno),
    PermissionDenied,
    DisplayUnavailable,
    TooManyArgs,
    ArgTooLong,
    InvalidBundle,
    UnsupportedBundleFormat,
    UnsupportedRuntime,
    MissingEntry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaunchResult {
    pub pid: u64,
    pub path_len: usize,
    pub path: [u8; MAX_PATH],
}

impl LaunchResult {
    pub fn path(&self) -> &[u8] {
        &self.path[..self.path_len]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaunchRequest<'a> {
    pub trace: LaunchTrace,
    pub source: LaunchSource,
    pub command: &'a [u8],
    pub args: &'a [&'a [u8]],
    pub require_display: bool,
}

impl<'a> LaunchRequest<'a> {
    pub fn new(trace: LaunchTrace, source: LaunchSource, command: &'a [u8]) -> Self {
        Self {
            trace,
            source,
            command,
            args: &[],
            require_display: true,
        }
    }
}

pub fn launch(request: LaunchRequest<'_>) -> Result<LaunchResult, LaunchError> {
    launch_with_environment(request, None)
}

/// Preserve canonical resolution/display authorization while optionally
/// replacing only the child's environment. Existing callers inherit normally.
pub fn launch_with_environment(
    request: LaunchRequest<'_>,
    environment: Option<&[u8]>,
) -> Result<LaunchResult, LaunchError> {
    if let Some(blob) = environment {
        sunlight_ipc::spawn_env::validate(blob).map_err(|error| {
            LaunchError::SpawnFailed(match error {
                sunlight_ipc::spawn_env::EnvironmentError::TooLarge => Errno::TooBig,
                _ => Errno::Inval,
            })
        })?;
    }
    let subject_buf = Subject::new(request.command);
    let subject = subject_buf.as_str();
    launch_trace::log_phase_now(request.trace, subject, "request_received", None);

    validate_command(request.command)?;
    if request.args.len() + 2 > MAX_ARGS {
        log_error(request.trace, subject, "too_many_args");
        return Err(LaunchError::TooManyArgs);
    }

    if request.require_display && sunlight_ipc::nameserver_lookup("display_server").is_none() {
        log_error(request.trace, subject, "display_unavailable");
        return Err(LaunchError::DisplayUnavailable);
    }

    if is_bundle_path(request.command) {
        return launch_bundle(request, environment);
    }
    if is_com_path(request.command) || is_mz_path(request.command) {
        return launch_direct_com(request, environment);
    }

    let resolved = match resolve(request.command) {
        Some(resolved) => resolved,
        None => {
            log_error(request.trace, subject, "app_not_found");
            return Err(LaunchError::AppNotFound);
        }
    };
    if is_bundle_path(resolved.path()) {
        return launch_bundle(
            LaunchRequest {
                command: resolved.path(),
                ..request
            },
            environment,
        );
    }
    launch_trace::log_phase_now(request.trace, resolved.subject(), "app_resolved", None);

    if !is_executable(resolved.path()) {
        log_error(request.trace, resolved.subject(), "permission_denied");
        return Err(LaunchError::PermissionDenied);
    }

    let mut trace_arg = [0u8; 64];
    let trace_arg_len = launch_trace::format_launch_arg(request.trace, &mut trace_arg).unwrap_or(0);
    let mut argv: [&[u8]; MAX_ARGS] = [&[]; MAX_ARGS];
    let mut argc = 0usize;
    argv[argc] = resolved.argv0();
    argc += 1;
    for arg in request.args {
        if arg.len() > MAX_ARG_LEN || arg.contains(&0) {
            log_error(request.trace, resolved.subject(), "invalid_command");
            return Err(LaunchError::ArgTooLong);
        }
        argv[argc] = arg;
        argc += 1;
    }
    if trace_arg_len != 0 && argc < MAX_ARGS {
        argv[argc] = &trace_arg[..trace_arg_len];
        argc += 1;
    }

    launch_trace::log_phase_now(request.trace, resolved.subject(), "spawn_entered", None);
    match spawn_environment(resolved.path(), &argv[..argc], environment) {
        Ok(pid) => {
            launch_trace::log_phase_now(
                request.trace,
                resolved.subject(),
                "spawn_returned",
                Some(pid),
            );
            launch_trace::log_phase_now(
                request.trace,
                resolved.subject(),
                "process_created",
                Some(pid),
            );
            Ok(LaunchResult {
                pid,
                path_len: resolved.path_len,
                path: resolved.path,
            })
        }
        Err(err) => {
            log_error(request.trace, resolved.subject(), "spawn_failed");
            Err(LaunchError::SpawnFailed(err))
        }
    }
}

pub fn registered_application_available(app_id: &[u8]) -> bool {
    is_strict_identifier(app_id)
        && map_app_id(app_id)
            .and_then(ResolvedApp::from_path)
            .is_some()
}

pub fn launch_registered_application(
    request: RegisteredApplicationRequest<'_>,
) -> Result<LaunchResult, LaunchError> {
    if !registered_application_available(request.app_id) {
        return Err(LaunchError::AppNotFound);
    }
    launch(LaunchRequest {
        trace: request.trace,
        source: request.source,
        command: request.app_id,
        args: &[],
        require_display: true,
    })
}

pub fn settings_page_available(page_id: &[u8]) -> bool {
    ControlPanelPage::from_id(page_id).is_some()
        && map_app_id(b"settings")
            .and_then(ResolvedApp::from_path)
            .is_some()
}

pub fn open_registered_settings_page(
    request: RegisteredSettingsPageRequest,
) -> Result<LaunchResult, LaunchError> {
    if !settings_page_available(request.page.id()) {
        return Err(LaunchError::AppNotFound);
    }
    launch(LaunchRequest {
        trace: request.trace,
        source: request.source,
        command: b"settings",
        args: &[b"--page", request.page.id()],
        require_display: true,
    })
}

const TERMINAL_PATH: &[u8] = b"/bin/sunlight-terminal";
pub const TERMINAL_APP_ARG: &[u8] = b"--terminal-app=";

fn launch_bundle(
    request: LaunchRequest<'_>,
    environment: Option<&[u8]>,
) -> Result<LaunchResult, LaunchError> {
    let bundle = request.command;
    if let Some(entry) = helios_bundle_entry(bundle) {
        let (entry, kind) = entry?;
        if !request.args.is_empty() {
            return Err(LaunchError::InvalidCommand);
        }
        if kind == HeliosKind::Gui || !request.require_display {
            if kind == HeliosKind::Gui && !request.require_display {
                return Err(LaunchError::DisplayUnavailable);
            }
            launch_trace::log_phase_now(request.trace, entry.subject(), "spawn_entered", None);
            let pid = spawn_environment(entry.path(), &[entry.path()], environment)
                .map_err(LaunchError::SpawnFailed)?;
            return Ok(LaunchResult { pid, path: entry.path, path_len: entry.path_len });
        }
        let mut flag = [0; MAX_ARG_LEN];
        let length = TERMINAL_APP_ARG.len() + bundle.len();
        if length > flag.len().min(128) {
            return Err(LaunchError::ArgTooLong);
        }
        flag[..TERMINAL_APP_ARG.len()].copy_from_slice(TERMINAL_APP_ARG);
        flag[TERMINAL_APP_ARG.len()..length].copy_from_slice(bundle);
        let mut trace_arg = [0; 64];
        let trace_len = launch_trace::format_launch_arg(request.trace, &mut trace_arg).unwrap_or(0);
        let args = [TERMINAL_PATH, &flag[..length], &trace_arg[..trace_len]];
        let argc = if trace_len == 0 { 2 } else { 3 };
        let pid = spawn_environment(TERMINAL_PATH, &args[..argc], environment)
            .map_err(LaunchError::SpawnFailed)?;
        let mut path = [0; MAX_PATH];
        path[..TERMINAL_PATH.len()].copy_from_slice(TERMINAL_PATH);
        return Ok(LaunchResult { pid, path, path_len: TERMINAL_PATH.len() });
    }
    launch_chronos_bundle(request, environment)
}

pub fn resolve_terminal_application(command: &[u8]) -> Result<Option<([u8; MAX_PATH], usize)>, LaunchError> {
    match helios_bundle_entry(command) {
        Some(result) => result.map(|(entry, kind)| {
            (kind == HeliosKind::Terminal).then_some((entry.path, entry.path_len))
        }),
        None => Ok(None),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HeliosKind {
    Terminal,
    Gui,
}

fn helios_bundle_entry(command: &[u8]) -> Option<Result<(ResolvedApp, HeliosKind), LaunchError>> {
    let bundle = map_app_id(command).unwrap_or(command);
    if !is_bundle_path(bundle) || !APPLICATION_REGISTRY.iter().any(|app| app.executable == bundle) {
        return None;
    }
    let manifest = read_bundle_manifest(bundle).ok()?;
    if toml_value(&manifest, b"runtime", b"type") != Some(b"helios") {
        return None;
    }
    Some(validate_helios_entry(bundle, &manifest))
}

fn validate_helios_entry(bundle: &[u8], manifest: &[u8]) -> Result<(ResolvedApp, HeliosKind), LaunchError> {
    let (entry, kind) = parse_helios_entry(manifest)?;
    let mut path = [0; MAX_PATH];
    for relative in [b"".as_slice(), b"Manifest.toml", b"Program", entry] {
        let full_path = if relative.is_empty() {
            bundle
        } else {
            let len = join_path(&mut path, bundle, relative).ok_or(LaunchError::InvalidBundle)?;
            &path[..len]
        };
        let metadata = libc::stat(full_path).map_err(|_| LaunchError::MissingEntry)?;
        if metadata.uid != 0 || metadata.mode & 0o022 != 0 {
            return Err(LaunchError::PermissionDenied);
        }
    }
    let length = join_path(&mut path, bundle, entry).ok_or(LaunchError::InvalidBundle)?;
    let executable = &path[..length];
    if !is_executable(executable) {
        return Err(LaunchError::PermissionDenied);
    }
    let fd = libc::open_with_flags(executable, libc::O_NOFOLLOW)
        .map_err(|_| LaunchError::MissingEntry)?;
    let mut ident = [0; 16];
    let count = libc::read(fd, &mut ident);
    let _ = libc::close(fd);
    let mut helios_ident = &ident[9..15] == b"HLNX01";
    if cfg!(feature = "helios-dynamic-elf-shared-fixture")
        && matches!(executable, b"/Applications/elf-real.sunapp/Program/probe"
            | b"/Applications/elf-graph.sunapp/Program/probe")
        && ident[5..] == [1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    {
        helios_ident = true;
    }
    if count != Ok(ident.len()) || &ident[..5] != b"\x7fELF\x02" || !helios_ident {
        return Err(LaunchError::UnsupportedRuntime);
    }
    Ok((ResolvedApp { path, path_len: length }, kind))
}

fn parse_helios_entry(manifest: &[u8]) -> Result<(&[u8], HeliosKind), LaunchError> {
    let manifest = manifest.split(|byte| *byte == 0).next().unwrap_or_default();
    let entry = toml_value(manifest, b"entry", b"executable").ok_or(LaunchError::MissingEntry)?;
    let kind = match toml_value(manifest, b"application", b"kind") {
        Some(b"terminal") => HeliosKind::Terminal,
        Some(b"gui") => HeliosKind::Gui,
        _ => return Err(LaunchError::InvalidBundle),
    };
    if toml_value(manifest, b"bundle", b"format") != Some(b"1")
        || toml_value(manifest, b"runtime", b"type") != Some(b"helios")
        || !toml_value(manifest, b"application", b"id").is_some_and(valid_app_id)
        || !entry.strip_prefix(b"Program/").is_some_and(|name| {
            is_strict_identifier(name) && !matches!(name, b"." | b"..")
        })
        || manifest.split(|byte| *byte == b'\n').map(trim).any(|line| {
            line.starts_with(b"[") && !matches!(line, b"[bundle]" | b"[application]" | b"[runtime]" | b"[entry]")
        })
    {
        return Err(LaunchError::InvalidBundle);
    }
    Ok((entry, kind))
}

fn launch_chronos_bundle(
    request: LaunchRequest<'_>,
    environment: Option<&[u8]>,
) -> Result<LaunchResult, LaunchError> {
    let bundle = normalize_bundle_path(request.command)?;
    let bundle = &bundle[..request.command.len()];
    let manifest = read_bundle_manifest(bundle)?;
    let descriptor = parse_chronos_manifest(bundle, &manifest[..])?;
    if request.require_display && sunlight_ipc::nameserver_lookup("display_server").is_none() {
        return Err(LaunchError::DisplayUnavailable);
    }

    let mut entry = [0u8; MAX_PATH];
    let entry_len = join_bundle_program(&mut entry, bundle, descriptor.entry)?;
    let mut document_root = [0u8; MAX_PATH];
    let document_len = user_documents_path(&mut document_root)?;
    let args: [&[u8]; CHRONOS_BUNDLE_ARG_COUNT] = [
        b"--chronos-bundle",
        bundle,
        b"--chronos-entry",
        &entry[..entry_len],
        b"--chronos-app-id",
        descriptor.app_id,
        b"--chronos-title",
        descriptor.display_name,
        b"--chronos-cpu",
        descriptor.cpu,
        b"--chronos-exit-on-completion",
    ];
    // terminal=false indicates a pure graphical app (no generic shell banner expected)
    // The document scope policy is sent as one extra bounded argument when
    // writable.  Chronos defaults to no D: access if it is absent.
    let document_args: [&[u8]; 2] = if descriptor.documents_read_write {
        [b"--chronos-documents", &document_root[..document_len]]
    } else {
        [b"", b""]
    };
    launch_runtime(
        request.trace,
        &args[..if descriptor.exit_on_completion {
            args.len()
        } else {
            args.len() - 1
        }],
        if descriptor.documents_read_write {
            &document_args
        } else {
            &[]
        },
        environment,
    )
}

fn launch_direct_com(
    request: LaunchRequest<'_>,
    environment: Option<&[u8]>,
) -> Result<LaunchResult, LaunchError> {
    let program = normalize_existing_path(request.command)?;
    let program = &program[..request.command.len()];
    if request.require_display && sunlight_ipc::nameserver_lookup("display_server").is_none() {
        return Err(LaunchError::DisplayUnavailable);
    }
    let title = b"Chronos - Sunlight DOS Terminal";
    let app_id = filename(program).unwrap_or(b"dos-program");
    let mut args: [&[u8]; 8] = [&[]; 8];
    args[0] = b"--chronos-direct";
    args[1] = program;
    args[2] = b"--chronos-app-id";
    args[3] = app_id;
    args[4] = b"--chronos-title";
    args[5] = title;
    let mut argc = 6usize;
    for argument in request.args {
        if argument.len() > MAX_ARG_LEN || argument.contains(&0) || argc >= args.len() {
            return Err(LaunchError::ArgTooLong);
        }
        args[argc] = argument;
        argc += 1;
    }
    launch_runtime(request.trace, &args[..argc], &[], environment)
}

fn spawn_environment(
    path: &[u8],
    argv: &[&[u8]],
    environment: Option<&[u8]>,
) -> Result<u64, Errno> {
    match environment {
        Some(blob) => libc::spawn_with_stdio_env(path, argv, None, None, None, blob),
        None => libc::spawn(path, argv, None),
    }
}

fn launch_runtime(
    trace: LaunchTrace,
    chronos_args: &[&[u8]],
    extra_args: &[&[u8]],
    environment: Option<&[u8]>,
) -> Result<LaunchResult, LaunchError> {
    let mut trace_arg = [0u8; 64];
    let trace_arg_len = launch_trace::format_launch_arg(trace, &mut trace_arg).unwrap_or(0);
    if chronos_args.len() + extra_args.len() + 2 > MAX_ARGS {
        return Err(LaunchError::TooManyArgs);
    }
    let mut argv: [&[u8]; MAX_ARGS] = [&[]; MAX_ARGS];
    let mut argc = 0;
    argv[argc] = CHRONOS_RUNTIME_PATH;
    argc += 1;
    for value in chronos_args.iter().chain(extra_args.iter()) {
        argv[argc] = value;
        argc += 1;
    }
    if trace_arg_len != 0 && argc < MAX_ARGS {
        argv[argc] = &trace_arg[..trace_arg_len];
        argc += 1;
    }
    let pid = spawn_environment(CHRONOS_RUNTIME_PATH, &argv[..argc], environment)
        .map_err(LaunchError::SpawnFailed)?;
    let mut path = [0; MAX_PATH];
    path[..CHRONOS_RUNTIME_PATH.len()].copy_from_slice(CHRONOS_RUNTIME_PATH);
    Ok(LaunchResult {
        pid,
        path_len: CHRONOS_RUNTIME_PATH.len(),
        path,
    })
}

#[derive(Clone, Copy)]
struct ChronosManifest<'a> {
    app_id: &'a [u8],
    display_name: &'a [u8],
    entry: &'a [u8],
    cpu: &'a [u8],
    documents_read_write: bool,
    terminal: bool,
    exit_on_completion: bool,
}

fn parse_chronos_manifest<'a>(
    bundle_root: &[u8],
    source: &'a [u8],
) -> Result<ChronosManifest<'a>, LaunchError> {
    let format = toml_value(source, b"bundle", b"format").ok_or(LaunchError::InvalidBundle)?;
    if format != b"1" {
        return Err(LaunchError::UnsupportedBundleFormat);
    }
    let runtime = toml_value(source, b"runtime", b"type").ok_or(LaunchError::InvalidBundle)?;
    if runtime != b"chronos" {
        return Err(LaunchError::UnsupportedRuntime);
    }
    let app_id = toml_value(source, b"application", b"id").ok_or(LaunchError::InvalidBundle)?;
    let display_name =
        toml_value(source, b"application", b"name").ok_or(LaunchError::InvalidBundle)?;
    let entry = toml_value(source, b"entry", b"executable").ok_or(LaunchError::MissingEntry)?;
    let icon = toml_value(source, b"application", b"icon").ok_or(LaunchError::InvalidBundle)?;
    if !valid_app_id(app_id)
        || display_name.is_empty()
        || !valid_bundle_relative(icon)
        || !valid_dos_entry(entry)
    {
        return Err(LaunchError::InvalidBundle);
    }
    let mut entry_path = [0u8; MAX_PATH];
    let entry_len = join_bundle_program(&mut entry_path, bundle_root, entry)?;
    if libc::stat(&entry_path[..entry_len]).is_err() {
        return Err(LaunchError::MissingEntry);
    }
    let mut icon_path = [0u8; MAX_PATH];
    let icon_len = join_bundle_file(&mut icon_path, bundle_root, icon)?;
    if libc::stat(&icon_path[..icon_len]).is_err() {
        return Err(LaunchError::InvalidBundle);
    }
    let document_permission = toml_value(source, b"permissions", b"documents").unwrap_or(b"none");
    let documents_read_write = match document_permission {
        b"none" | b"read-only" => false,
        b"read-write" => true,
        _ => return Err(LaunchError::InvalidBundle),
    };
    let cpu = toml_value(source, b"chronos", b"cpu").unwrap_or(b"8086");
    if !matches!(
        cpu,
        b"8086" | b"80186" | b"80286" | b"80386" | b"186" | b"286" | b"386"
    ) {
        return Err(LaunchError::InvalidBundle);
    }
    let term_raw = toml_value(source, b"chronos", b"terminal").unwrap_or(b"true");
    let terminal = term_raw != b"false" && term_raw != b"0";
    let exit_on_completion = match toml_value(source, b"chronos", b"on_exit") {
        None | Some(b"keep-window") => false,
        Some(b"close-window") => true,
        _ => return Err(LaunchError::InvalidBundle),
    };
    Ok(ChronosManifest {
        app_id,
        display_name,
        entry,
        cpu,
        documents_read_write,
        terminal,
        exit_on_completion,
    })
}

fn toml_value<'a>(source: &'a [u8], wanted_section: &[u8], wanted_key: &[u8]) -> Option<&'a [u8]> {
    let mut section = &[][..];
    for raw_line in source.split(|byte| *byte == b'\n') {
        let line = trim(raw_line);
        if line.starts_with(b"[") && line.ends_with(b"]") {
            section = &line[1..line.len() - 1];
            continue;
        }
        if section != wanted_section || line.starts_with(b"#") {
            continue;
        }
        let Some(separator) = line.iter().position(|byte| *byte == b'=') else {
            continue;
        };
        let (key, value) = (&line[..separator], &line[separator + 1..]);
        if trim(key) != wanted_key {
            continue;
        }
        let value = trim(value);
        if value.len() >= 2 && value[0] == b'"' && value[value.len() - 1] == b'"' {
            return Some(&value[1..value.len() - 1]);
        }
        if value.iter().all(|byte| byte.is_ascii_digit()) {
            return Some(value);
        }
        return None;
    }
    None
}

fn read_bundle_manifest(bundle: &[u8]) -> Result<[u8; MAX_MANIFEST_BYTES], LaunchError> {
    let mut path = [0u8; MAX_PATH];
    let len = join_path(&mut path, bundle, b"Manifest.toml").ok_or(LaunchError::InvalidBundle)?;
    let fd = libc::open(&path[..len]).map_err(|_| LaunchError::InvalidBundle)?;
    let mut out = [0u8; MAX_MANIFEST_BYTES];
    let count = libc::read(fd, &mut out).map_err(|_| LaunchError::InvalidBundle)?;
    let _ = libc::close(fd);
    if count == 0 || count == out.len() {
        return Err(LaunchError::InvalidBundle);
    }
    out[count] = 0;
    Ok(out)
}

fn normalize_bundle_path(command: &[u8]) -> Result<[u8; MAX_PATH], LaunchError> {
    let path = normalize_existing_path(command)?;
    if !is_bundle_path(&path[..command.len()]) {
        return Err(LaunchError::InvalidBundle);
    }
    Ok(path)
}

fn normalize_existing_path(command: &[u8]) -> Result<[u8; MAX_PATH], LaunchError> {
    let mut path = [0u8; MAX_PATH];
    let value = if command.first() == Some(&b'/') {
        command
    } else {
        return Err(LaunchError::InvalidCommand);
    };
    if value.len() >= MAX_PATH || value.contains(&0) || libc::stat(value).is_err() {
        return Err(LaunchError::AppNotFound);
    }
    path[..value.len()].copy_from_slice(value);
    Ok(path)
}

fn is_bundle_path(path: &[u8]) -> bool {
    path.ends_with(b".sunapp")
}

fn is_com_path(path: &[u8]) -> bool {
    path.len() >= 4 && path[path.len() - 4..].eq_ignore_ascii_case(b".com")
}

fn is_mz_path(path: &[u8]) -> bool {
    if path.len() < 4 || !path[path.len() - 4..].eq_ignore_ascii_case(b".exe") {
        return false;
    }
    let Ok(fd) = libc::open(path) else {
        return false;
    };
    let mut magic = [0u8; 2];
    let read = libc::read(fd, &mut magic).unwrap_or(0);
    let _ = libc::close(fd);
    read == magic.len() && matches!(&magic, b"MZ" | b"ZM")
}

fn valid_bundle_relative(value: &[u8]) -> bool {
    !value.is_empty()
        && !value.starts_with(b"/")
        && !value.contains(&b'\\')
        && !value
            .split(|byte| *byte == b'/')
            .any(|part| part.is_empty() || part == b"." || part == b"..")
}

fn valid_dos_entry(value: &[u8]) -> bool {
    value.len() > 3
        && value[1] == b':'
        && value[0].eq_ignore_ascii_case(&b'C')
        && value[2..].starts_with(b"\\")
        && !value.contains(&b'/')
        && !value
            .split(|byte| *byte == b'\\')
            .any(|part| part == b".." || part == b".")
}

fn valid_app_id(value: &[u8]) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

fn join_bundle_program(
    out: &mut [u8; MAX_PATH],
    bundle: &[u8],
    dos_entry: &[u8],
) -> Result<usize, LaunchError> {
    let mut program = [0u8; MAX_PATH];
    let program_len =
        join_path(&mut program, bundle, b"Program").ok_or(LaunchError::InvalidBundle)?;
    let mut index = 3usize;
    while index < dos_entry.len() && dos_entry[index] == b'\\' {
        index += 1;
    }
    join_bundle_file(out, &program[..program_len], &dos_entry[index..])
}

fn join_bundle_file(
    out: &mut [u8; MAX_PATH],
    bundle: &[u8],
    relative: &[u8],
) -> Result<usize, LaunchError> {
    let mut transformed = [0u8; MAX_BUNDLE_PATH];
    let mut len = 0usize;
    for byte in relative {
        if *byte == b'\\' {
            transformed[len] = b'/';
        } else {
            transformed[len] = *byte;
        }
        len += 1;
    }
    join_path(out, bundle, &transformed[..len]).ok_or(LaunchError::InvalidBundle)
}

fn join_path(out: &mut [u8; MAX_PATH], left: &[u8], right: &[u8]) -> Option<usize> {
    let separator = (!left.ends_with(b"/")) as usize;
    let total = left
        .len()
        .checked_add(separator)?
        .checked_add(right.len())?;
    if total >= out.len() {
        return None;
    }
    out[..left.len()].copy_from_slice(left);
    if separator != 0 {
        out[left.len()] = b'/';
    }
    out[left.len() + separator..total].copy_from_slice(right);
    Some(total)
}

fn user_documents_path(out: &mut [u8; MAX_PATH]) -> Result<usize, LaunchError> {
    let home = crate::env::getenv_bytes(b"HOME").unwrap_or(b"/root");
    join_path(out, home, b"Documents").ok_or(LaunchError::InvalidBundle)
}

fn trim(mut value: &[u8]) -> &[u8] {
    while value.first().is_some_and(|byte| byte.is_ascii_whitespace()) {
        value = &value[1..];
    }
    while value
        .last()
        .is_some_and(|byte| byte.is_ascii_whitespace() || *byte == b'\r')
    {
        value = &value[..value.len() - 1];
    }
    value
}

fn filename(path: &[u8]) -> Option<&[u8]> {
    path.rsplit(|byte| *byte == b'/')
        .next()
        .filter(|part| !part.is_empty())
}

pub fn launch_from_words(
    trace: LaunchTrace,
    source: LaunchSource,
    words: &[&[u8]],
    require_display: bool,
) -> Result<LaunchResult, LaunchError> {
    if words.is_empty() || words[0].is_empty() {
        return Err(LaunchError::InvalidCommand);
    }
    launch(LaunchRequest {
        trace,
        source,
        command: words[0],
        args: &words[1..],
        require_display,
    })
}

pub fn split_words<'a>(input: &'a [u8], out: &mut [&'a [u8]]) -> Result<usize, LaunchError> {
    let mut count = 0usize;
    let mut pos = 0usize;
    while pos < input.len() {
        while pos < input.len() && input[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos >= input.len() {
            break;
        }
        if count >= out.len() {
            return Err(LaunchError::TooManyArgs);
        }
        let start = pos;
        while pos < input.len() && !input[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if pos - start > MAX_ARG_LEN {
            return Err(LaunchError::ArgTooLong);
        }
        out[count] = &input[start..pos];
        count += 1;
    }
    Ok(count)
}

fn resolve(command: &[u8]) -> Option<ResolvedApp> {
    if let Some(path) = map_app_id(command) {
        return ResolvedApp::from_path(path);
    }
    if command.first() == Some(&b'/') {
        return ResolvedApp::from_path(command);
    }

    let mut path = [0u8; MAX_PATH];
    for prefix in [b"/bin/".as_slice(), b"/usr/bin/".as_slice()] {
        let len = prefix.len().checked_add(command.len())?;
        if len > path.len() {
            return None;
        }
        path[..prefix.len()].copy_from_slice(prefix);
        path[prefix.len()..len].copy_from_slice(command);
        if libc::stat(&path[..len]).is_ok() {
            return ResolvedApp::from_path(&path[..len]);
        }
    }
    None
}

fn map_app_id(command: &[u8]) -> Option<&'static [u8]> {
    for entry in APPLICATION_REGISTRY {
        if command == entry.canonical_id.as_bytes()
            || entry
                .aliases
                .iter()
                .any(|alias| command == alias.value.as_bytes())
        {
            return Some(entry.executable);
        }
    }
    None
}

fn is_strict_identifier(value: &[u8]) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

fn validate_command(command: &[u8]) -> Result<(), LaunchError> {
    if command.is_empty() || command.len() >= MAX_PATH || command.contains(&0) {
        return Err(LaunchError::InvalidCommand);
    }
    if command.iter().any(|b| b.is_ascii_control()) {
        return Err(LaunchError::InvalidCommand);
    }
    Ok(())
}

fn is_executable(path: &[u8]) -> bool {
    let Ok(stat) = libc::stat(path) else {
        return false;
    };
    stat.mode & 0o111 != 0
}

fn log_error(trace: LaunchTrace, subject: &str, error: &str) {
    launch_trace::log_phase_now(trace, subject, error, None);
    debug_log("sun-exec error=");
    debug_log(error);
    debug_log("\n");
}

struct ResolvedApp {
    path: [u8; MAX_PATH],
    path_len: usize,
}

impl ResolvedApp {
    fn from_path(path: &[u8]) -> Option<Self> {
        if path.is_empty() || path.len() > MAX_PATH {
            return None;
        }
        let mut out = [0u8; MAX_PATH];
        out[..path.len()].copy_from_slice(path);
        if libc::stat(path).is_err() {
            return None;
        }
        Some(Self {
            path: out,
            path_len: path.len(),
        })
    }

    fn path(&self) -> &[u8] {
        &self.path[..self.path_len]
    }

    fn argv0(&self) -> &[u8] {
        self.path()
    }

    fn subject(&self) -> &str {
        core::str::from_utf8(self.path()).unwrap_or("app")
    }
}

struct Subject {
    buf: [u8; 96],
    len: usize,
}

impl Subject {
    fn new(command: &[u8]) -> Self {
        let mut out = Self {
            buf: [0; 96],
            len: 0,
        };
        let prefix = b"app=";
        out.buf[..prefix.len()].copy_from_slice(prefix);
        out.len = prefix.len();
        let take = command.len().min(out.buf.len().saturating_sub(out.len));
        out.buf[out.len..out.len + take].copy_from_slice(&command[..take]);
        out.len += take;
        out
    }

    fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("app")
    }
}

pub fn next_cli_trace(source: LaunchSource) -> LaunchTrace {
    LaunchTrace::new(monotonic_millis(), source, monotonic_millis())
}

#[cfg(test)]
mod tests {
    #[test]
    fn embedded_application_labels_keep_normal_launch_routes() {
        use super::Application;

        for (app, alias, path) in [
            (Application::Files, "file-manager", b"/bin/sunlight-files".as_slice()),
            (Application::Calculator, "calc", b"/bin/calculator".as_slice()),
        ] {
            assert_eq!(map_app_id(app.id().as_bytes()), Some(path));
            assert_eq!(map_app_id(alias.as_bytes()), Some(path));
        }
        assert_eq!(map_app_id(b"/tmp/sunlight-files"), None);
    }

    #[test]
    fn helios_terminal_manifest_limits_payload_path_and_grants() {
        extern crate std;

        let manifest = include_str!("../../Btop.sunapp/Manifest.toml");
        assert!(matches!(super::parse_helios_entry(manifest.as_bytes()),
            Ok((b"Program/btop", super::HeliosKind::Terminal))));
        let gui = include_bytes!("../../SunlightCanvas.sunapp/Manifest.toml");
        assert!(matches!(super::parse_helios_entry(gui),
            Ok((b"Program/sunlight-ui-wayland", super::HeliosKind::Gui))));
        for entry in ["Program/..", "Program/../btop", "/bin/btop", "Resources/btop"] {
            let invalid = manifest.replace("Program/btop", entry);
            assert!(super::parse_helios_entry(invalid.as_bytes()).is_err());
        }
        let invalid = std::format!("{manifest}\n[permissions]\nnetwork = true\n");
        assert!(super::parse_helios_entry(invalid.as_bytes()).is_err());
    }

    #[test]
    fn explicit_environment_validation_precedes_service_access() {
        use super::*;
        let trace = LaunchTrace::new(1, LaunchSource::Shell, 1);
        let request = LaunchRequest::new(trace, LaunchSource::Shell, b"files");
        assert_eq!(
            launch_with_environment(request, Some(b"A=x\0A=y\0")),
            Err(LaunchError::SpawnFailed(Errno::Inval))
        );
        assert_eq!(
            launch_with_environment(request, Some(&[0; sunlight_ipc::spawn_env::MAX_BYTES + 1])),
            Err(LaunchError::SpawnFailed(Errno::TooBig))
        );
    }
    use super::{
        is_bundle_path, is_strict_identifier, join_bundle_program, map_app_id, ControlPanelPage,
        APPLICATION_REGISTRY, CHRONOS_BUNDLE_ARG_COUNT, MAX_ARGS, MAX_PATH, SETTINGS_PAGE_REGISTRY,
    };

    #[test]
    fn typed_registry_rejects_paths_commands_and_unknown_settings_pages() {
        assert!(is_strict_identifier(b"calculator"));
        assert!(!is_strict_identifier(b"/bin/calculator"));
        assert!(!is_strict_identifier(b"calculator --unsafe"));
        assert!(!is_strict_identifier(b"calculator;reboot"));
        assert_eq!(
            ControlPanelPage::from_id(b"network"),
            Some(ControlPanelPage::Network)
        );
        assert_eq!(ControlPanelPage::from_id(b"unknown"), None);
        assert_eq!(ControlPanelPage::from_id(b"root"), None);
        assert_eq!(ControlPanelPage::from_id(b"timezone"), None);
        assert_eq!(
            ControlPanelPage::from_cli_id(b"timezone"),
            Some(ControlPanelPage::DateTime)
        );
    }

    #[test]
    fn every_typed_settings_page_has_a_canonical_round_trip() {
        for page in [
            ControlPanelPage::Wallpaper,
            ControlPanelPage::Display,
            ControlPanelPage::AboutComputer,
            ControlPanelPage::AboutOs,
            ControlPanelPage::Network,
            ControlPanelPage::PowerThermal,
            ControlPanelPage::DateTime,
            ControlPanelPage::LoginSession,
            ControlPanelPage::UsersGroups,
            ControlPanelPage::Sound,
        ] {
            assert_eq!(ControlPanelPage::from_id(page.id()), Some(page));
        }
    }

    #[test]
    fn public_registry_ids_and_locale_aliases_are_collision_free() {
        for (index, left) in APPLICATION_REGISTRY.iter().enumerate() {
            assert!(is_strict_identifier(left.canonical_id.as_bytes()));
            for right in APPLICATION_REGISTRY.iter().skip(index + 1) {
                assert_ne!(left.canonical_id, right.canonical_id);
                for left_alias in left.aliases {
                    for right_alias in right.aliases {
                        assert!(
                            left_alias.locale != right_alias.locale
                                || left_alias.value != right_alias.value,
                            "application alias collision"
                        );
                    }
                }
            }
        }
        for (index, left) in SETTINGS_PAGE_REGISTRY.iter().enumerate() {
            assert!(is_strict_identifier(left.canonical_id().as_bytes()));
            for right in SETTINGS_PAGE_REGISTRY.iter().skip(index + 1) {
                assert_ne!(left.canonical_id(), right.canonical_id());
                for left_alias in left.aliases {
                    for right_alias in right.aliases {
                        assert!(
                            left_alias.locale != right_alias.locale
                                || left_alias.value != right_alias.value,
                            "settings alias collision"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn chronos_aliases_resolve_to_the_dos_shell_bundle() {
        assert_eq!(
            map_app_id(b"chronos"),
            Some(b"/Applications/ChronosDosShell.sunapp".as_slice())
        );
        assert_eq!(
            map_app_id(b"sunlight-chronos"),
            Some(b"/Applications/ChronosDosShell.sunapp".as_slice())
        );
    }

    #[test]
    fn melody_mina_id_and_aliases_resolve_to_the_native_binary() {
        for command in [
            b"melody-mina".as_slice(),
            b"melody".as_slice(),
            b"music".as_slice(),
            b"music-player".as_slice(),
        ] {
            assert_eq!(map_app_id(command), Some(b"/bin/melody-mina".as_slice()));
        }
    }

    #[test]
    fn dos_bundle_entry_collapses_manifest_escaped_root_separators() {
        let mut path = [0u8; MAX_PATH];
        let length = join_bundle_program(
            &mut path,
            b"/Applications/ChronosDosShell.sunapp",
            b"C:\\\\SUNSH.EXE",
        )
        .unwrap();
        assert_eq!(
            &path[..length],
            b"/Applications/ChronosDosShell.sunapp/Program/SUNSH.EXE"
        );
    }

    #[test]
    fn bundle_detection_uses_the_populated_path_slice() {
        let command = b"/Applications/ChronosDosShell.sunapp";
        let mut path = [0u8; MAX_PATH];
        path[..command.len()].copy_from_slice(command);

        assert!(is_bundle_path(&path[..command.len()]));
        assert!(!is_bundle_path(&path));
    }

    #[test]
    fn chronos_bundle_arguments_fit_with_documents_and_launch_trace() {
        assert!(CHRONOS_BUNDLE_ARG_COUNT + 2 + 2 <= MAX_ARGS);
    }
}
