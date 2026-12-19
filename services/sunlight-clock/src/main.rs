#![no_std]
#![no_main]

extern crate alloc;

use alloc::format;
use sun_font::{draw_text_centered, FontRole, TextStyle};
use sunlight_ipc::{debug_log, monotonic_millis, ProcessExit};
use sunlight_tz::client::{LocalTimeSnapshot, TzClient};
use sunlight_ui::{
    app::request_close, widgets::solar_clock::draw_analog_face, App, Canvas, Event, Rect, Theme,
    Window, WindowConfig, WindowDecoration, WindowEvent,
};

const REFRESH_MS: u64 = 1_000;
const NS_PER_SECOND: u64 = 1_000_000_000;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    debug_log("[CLOCK] panic\n");
    ProcessExit::exit(1)
}

#[derive(Default)]
struct Clock {
    time: Option<LocalTimeSnapshot>,
    next_refresh_ms: u64,
}

impl Clock {
    fn refresh(&mut self) -> bool {
        let now = monotonic_millis();
        if now < self.next_refresh_ms {
            return false;
        }
        self.time = TzClient::connect()
            .and_then(|client| client.get_local_time())
            .ok();
        let elapsed = now.saturating_sub(self.next_refresh_ms);
        self.next_refresh_ms = now.saturating_add(REFRESH_MS - elapsed % REFRESH_MS);
        true
    }
}

impl App for Clock {
    fn on_ready(&mut self) -> bool {
        self.refresh()
    }

    fn update(&mut self, event: Event) -> bool {
        match event {
            Event::KeyPress {
                keycode: 0x01,
                pressed: true,
                ..
            } => {
                request_close();
                false
            }
            _ => self.refresh(),
        }
    }

    fn window_event(&mut self, event: WindowEvent) -> bool {
        matches!(event, WindowEvent::Resized { .. })
    }

    fn poll_timeout_ms(&self) -> u64 {
        self.next_refresh_ms
            .saturating_sub(monotonic_millis())
            .max(1)
    }

    fn view(&mut self, canvas: &mut Canvas, theme: &Theme) {
        let (width, height) = (canvas.width, canvas.height);
        let bounds = Rect::new(0, 0, width, height);
        canvas.fill_rect(bounds, theme.bg);
        let Some(time) = self.time else {
            draw_text_centered(
                canvas,
                bounds,
                "Local time unavailable",
                &TextStyle::new(FontRole::UiRegular, theme.text_dim),
            );
            return;
        };

        let side = width.saturating_sub(32).min(height.saturating_sub(84));
        let top = (height.saturating_sub(side + 60) / 2) as i32;
        let face = Rect::new(((width - side) / 2) as i32, top, side, side);
        let seconds =
            u64::from(time.hour) * 3600 + u64::from(time.minute) * 60 + u64::from(time.second);
        if side >= 16 {
            draw_analog_face(canvas, face, theme, seconds * NS_PER_SECOND);
        }

        let labels = top + side as i32 + 8;
        let digits = format!("{:02}:{:02}:{:02}", time.hour, time.minute, time.second);
        draw_text_centered(
            canvas,
            Rect::new(0, labels, width, 26),
            &digits,
            &TextStyle::new(FontRole::UiTitle, theme.text),
        );
        let sign = if time.utc_offset_secs < 0 { '-' } else { '+' };
        let offset = time.utc_offset_secs.unsigned_abs();
        let caption = format!(
            "{:04}-{:02}-{:02}  UTC{sign}{:02}:{:02}",
            time.year,
            time.month,
            time.day,
            offset / 3600,
            offset / 60 % 60,
        );
        draw_text_centered(
            canvas,
            Rect::new(0, labels + 26, width, 20),
            &caption,
            &TextStyle::new(FontRole::UiRegular, theme.text_dim),
        );
    }
}

#[no_mangle]
extern "C" fn _start(argc: u64, argv: *const *const u8) -> ! {
    sunlight_libc::launch_trace::init_from_argv(argc, argv);
    let Some(mut window) = Window::connect(WindowConfig {
        width: 420,
        height: 448,
        title: "Sunlight Clock",
        decoration: WindowDecoration::Normal,
    }) else {
        debug_log("[CLOCK] could not open window\n");
        ProcessExit::exit(1);
    };
    let mut clock = Clock::default();
    window.run(&mut clock);
    drop(window);
    ProcessExit::exit(0)
}
