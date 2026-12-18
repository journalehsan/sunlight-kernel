#![cfg_attr(not(feature = "native-svg"), no_std)]
#![cfg_attr(not(feature = "native-svg"), no_main)]
#![allow(static_mut_refs)]

extern crate alloc;

use alloc::string::ToString;
use alloc::vec::Vec;

use sunlight_dialogs::{
    AlertRequest, ColorPickerRequest, ConfirmRequest, ConfirmStyle, DialogButton, DialogClient,
    DialogCommonOptions, DialogError, DialogRequest, DialogResult,
    DialogSeverity, OpenFileRequest, OpenFolderRequest, SaveFileRequest, TextInputRequest,
};
use sunlight_ipc::ProcessExit;

const MAX_ARGS: usize = 32;

macro_rules! println {
    ($($arg:tt)*) => {{
        use core::fmt::Write;
        let mut buf = heapless::String::<512>::new();
        let _ = write!(&mut buf, $($arg)*);
        stdout_write(&buf);
        stdout_write("\n");
    }};
}

fn application_main(argc: u64, argv: *const *const u8) -> ! {
    let mut storage = [""; MAX_ARGS];
    let count = unsafe { collect_args(argc, argv, &mut storage) };
    let args = &storage[..count];

    let code = match parse_request(args) {
        Ok(request) => run_request(request),
        Err(message) => {
            println!("{}", message);
            print_usage();
            1
        }
    };

    ProcessExit::exit(code);
}

fn parse_request(args: &[&str]) -> Result<DialogRequest, &'static str> {
    let Some(cmd) = args.get(1).copied() else {
        return Err("missing subcommand");
    };
    match cmd {
        "color-picker" => Ok(DialogRequest::ColorPicker(ColorPickerRequest {
            title: read_flag(args, "--title")
                .unwrap_or("Choose color")
                .to_string(),
            initial_color: read_flag(args, "--initial-color")
                .unwrap_or("#FFB52E")
                .to_string(),
            allow_alpha: has_flag(args, "--alpha"),
        })),
        "alert" => {
            let title = read_flag(args, "--title").unwrap_or("");
            let message = read_flag(args, "--message").unwrap_or("");
            Ok(DialogRequest::Alert(AlertRequest {
                common: dialog_common(args, title, message, DialogSeverity::Information),
            }))
        }
        "confirm" => {
            let title = read_flag(args, "--title").unwrap_or("");
            let message = read_flag(args, "--message").unwrap_or("");
            let style = match read_flag(args, "--style").unwrap_or("yes-no") {
                "ok-cancel" => ConfirmStyle::OkCancel,
                _ => ConfirmStyle::YesNo,
            };
            Ok(DialogRequest::Confirm(ConfirmRequest {
                common: dialog_common(args, title, message, DialogSeverity::Question),
                style,
                default_button: match style {
                    ConfirmStyle::OkCancel => DialogButton::Ok,
                    ConfirmStyle::YesNo => DialogButton::Yes,
                },
            }))
        }
        "input" => {
            let title = read_flag(args, "--title").unwrap_or("");
            let message = read_flag(args, "--message").unwrap_or("");
            let default_value = read_flag(args, "--default").unwrap_or("");
            let allow_empty = !has_flag(args, "--no-empty");
            Ok(DialogRequest::TextInput(TextInputRequest {
                common: dialog_common(args, title, message, DialogSeverity::Information),
                default_value: default_value.to_string(),
                allow_empty,
            }))
        }
        "open-file" => Ok(DialogRequest::OpenFile(OpenFileRequest {
            title: read_flag(args, "--title")
                .unwrap_or("Open File")
                .to_string(),
            initial_dir: read_flag(args, "--initial-dir").map(StringLike::to_string_like),
            allowed_mime_types: read_csv_flag(args, "--mime"),
            allowed_extensions: read_csv_flag(args, "--ext"),
            allow_multiple: has_flag(args, "--multiple"),
            show_preview: !has_flag(args, "--no-preview"),
            confirm_button_label: read_flag(args, "--confirm").map(StringLike::to_string_like),
        })),
        "open-folder" => Ok(DialogRequest::OpenFolder(OpenFolderRequest {
            title: read_flag(args, "--title")
                .unwrap_or("Open Folder")
                .to_string(),
            initial_dir: read_flag(args, "--initial-dir").map(StringLike::to_string_like),
            confirm_button_label: read_flag(args, "--confirm").map(StringLike::to_string_like),
        })),
        "save-file" => Ok(DialogRequest::SaveFile(SaveFileRequest {
            title: read_flag(args, "--title")
                .unwrap_or("Save File")
                .to_string(),
            initial_dir: read_flag(args, "--initial-dir").map(StringLike::to_string_like),
            suggested_name: read_flag(args, "--suggested-name").map(StringLike::to_string_like),
            default_extension: read_flag(args, "--default-extension")
                .map(StringLike::to_string_like),
            allowed_extensions: read_csv_flag(args, "--ext"),
            overwrite_confirm: !has_flag(args, "--no-overwrite-confirm"),
            confirm_button_label: read_flag(args, "--confirm").map(StringLike::to_string_like),
        })),
        _ => Err("unknown subcommand"),
    }
}

fn dialog_common(
    args: &[&str],
    title: &str,
    message: &str,
    fallback: DialogSeverity,
) -> DialogCommonOptions {
    let severity = match read_flag(args, "--severity") {
        Some("success") => DialogSeverity::Success,
        Some("warning") => DialogSeverity::Warning,
        Some("error") => DialogSeverity::Error,
        Some("critical") => DialogSeverity::Critical,
        Some("question") => DialogSeverity::Question,
        Some("information" | "info") => DialogSeverity::Information,
        _ => fallback,
    };
    let mut common =
        DialogCommonOptions::new(title.to_string(), message.to_string()).with_severity(severity);
    common.silent = has_flag(args, "--silent");
    common
}

fn run_request(request: DialogRequest) -> i32 {
    let result = match DialogClient::new().show_native(&request) {
        Ok(result) => result,
        Err(err) => return print_error(err),
    };
    match result {
        DialogResult::Ok => println!("ok"),
        DialogResult::Cancel => println!("cancel"),
        DialogResult::Yes => println!("yes"),
        DialogResult::No => println!("no"),
        DialogResult::Dismissed => println!("dismissed"),
        DialogResult::TextSubmitted(text) => println!("{}", text),
        DialogResult::ColorSelected(color) => println!("{}", color),
        DialogResult::FileSelected(path) => println!("{}", path),
        DialogResult::FilesSelected(paths) => {
            for path in paths {
                println!("{}", path);
            }
        }
        DialogResult::FolderSelected(path) => println!("{}", path),
        DialogResult::SavePathSelected(path) => println!("{}", path),
        DialogResult::Cancelled => println!("cancelled"),
        DialogResult::Error(message) => println!("error: {}", message),
    }
    0
}

fn read_flag<'a>(args: &'a [&str], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find_map(|pair| (pair[0] == flag).then_some(pair[1]))
}

fn read_csv_flag(args: &[&str], flag: &str) -> Vec<alloc::string::String> {
    let mut out = Vec::new();
    if let Some(value) = read_flag(args, flag) {
        for part in value.split(',') {
            if !part.is_empty() {
                out.push(part.to_string());
            }
        }
    }
    out
}

fn has_flag(args: &[&str], flag: &str) -> bool {
    args.iter().any(|arg| *arg == flag)
}

trait StringLike {
    fn to_string_like(self) -> alloc::string::String;
}

impl StringLike for &str {
    fn to_string_like(self) -> alloc::string::String {
        self.to_string()
    }
}

fn stdout_write(s: &str) {
    let mut data = s.as_bytes();
    while !data.is_empty() {
        match sunlight_libc::write(sunlight_libc::STDOUT, data) {
            Ok(n) if n > 0 => data = &data[n..],
            _ => break,
        }
    }
}

fn print_usage() {
    println!("Usage:");
    println!("  sunlight-dialog alert --title <title> --message <message>");
    println!(
        "  sunlight-dialog confirm --title <title> --message <message> [--style yes-no|ok-cancel]"
    );
    println!("  sunlight-dialog input --title <title> --message <message> [--default <text>] [--no-empty]");
    println!(
        "  sunlight-dialog color-picker [--title <title>] [--initial-color '#FFB52E'] [--alpha]"
    );
    println!("  sunlight-dialog open-file [--title <title>] [--initial-dir <dir>] [--ext txt,rs] [--mime text/plain]");
    println!("  sunlight-dialog open-folder [--title <title>] [--initial-dir <dir>]");
    println!("  sunlight-dialog save-file [--title <title>] [--initial-dir <dir>] [--suggested-name <name>]");
}

fn print_error(err: DialogError) -> i32 {
    match err {
        DialogError::BadRequest => println!("bad request"),
        DialogError::TooLarge => println!("dialog payload too large"),
        DialogError::Unsupported => println!("dialog type not implemented yet"),
        DialogError::Busy => println!("dialog host busy"),
        DialogError::HostUnavailable => println!("dialog host unavailable"),
        DialogError::Corrupt => println!("corrupt dialog reply"),
        DialogError::Internal => println!("dialog error"),
    }
    1
}

unsafe fn collect_args(argc: u64, argv: *const *const u8, out: &mut [&str]) -> usize {
    let mut count = 0usize;
    for index in 0..(argc as usize).min(out.len()) {
        let ptr = *argv.add(index);
        if ptr.is_null() {
            break;
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        out[count] = core::str::from_utf8_unchecked(core::slice::from_raw_parts(ptr, len));
        count += 1;
    }
    count
}

#[cfg(not(feature = "native-svg"))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    println!("sunlight-dialog: PANIC");
    ProcessExit::exit(101);
}

#[cfg(not(feature = "native-svg"))]
#[no_mangle]
pub extern "C" fn _start(argc: u64, argv: *const *const u8) -> ! {
    application_main(argc, argv)
}

#[cfg(all(feature = "native-svg", target_os = "sunlightos"))]
fn main() {
    let (argc, argv, _) = sunlight_libc::std_runtime::startup_args();
    application_main(argc, argv);
}
