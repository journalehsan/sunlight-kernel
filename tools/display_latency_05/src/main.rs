#![no_std]
#![no_main]
extern crate alloc;
use alloc::{format, vec};
use sunlight_ipc::{
    debug_log,
    monotonic::{monotonic_now_ns, sleep_for_ns},
    ProcessExit,
};
use sunlight_ui::{
    app::{Window, WindowConfig, WindowDecoration},
    damage::DamageRegion,
    Color, Rect,
};

#[global_allocator]
static ALLOC: sunlight_libc::alloc::SunlightAlloc = sunlight_libc::alloc::SunlightAlloc;
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    debug_log(&format!("DL05 panic {info}\n"));
    ProcessExit::exit(1)
}
const SCREEN: Rect = Rect::new(0, 0, 480, 300);
const BG: Color = Color::rgb(24, 36, 51);
const FG: Color = Color::rgb(246, 155, 50);
fn now() -> u64 {
    monotonic_now_ns().unwrap_or(0)
}

fn draw(window: &mut Window, case: usize, frame: i32) -> DamageRegion {
    let mut canvas = window.canvas();
    let mut region = DamageRegion::default();
    let ink = if frame % 2 == 0 { FG } else { BG };
    let bounds = match case {
        0 => Rect::new(35, 45, 1, 1),
        1 => Rect::new(80, 100, 8, 16),
        2 | 3 => Rect::new(90, 90, 200, 32),
        4 => Rect::new(148, 58, 185, 185),
        5 => Rect::new(40 + frame * 5, 150, 5, 12),
        6 => Rect::new(50, 50, 300, 120),
        7 => Rect::new(20 + frame * 6, 120, 24, 24),
        8 => Rect::new(24, 40, 30, 30),
        9 => Rect::new(20, 40, 400, 200),
        10 => SCREEN,
        _ => return region,
    };
    region.insert(bounds);
    match case {
        2 | 3 => {
            canvas.fill_rect(bounds, BG);
            let text = if case == 2 {
                if frame % 2 == 0 {
                    "Online"
                } else {
                    "Offline"
                }
            } else {
                if frame % 2 == 0 {
                    "12:00:00"
                } else {
                    "12:00:01"
                }
            };
            canvas.draw_text(94, 94, text, FG);
        }
        4 => {
            canvas.fill_rect(bounds, BG);
            let slope = frame % 61 - 30;
            for distance in 0..80 {
                let numerator = slope * distance;
                let left = 240 + numerator.div_euclid(40);
                let alpha = (numerator.rem_euclid(40) * 255 / 40) as u8;
                canvas.blend_pixel(left, 150 - distance, Color::rgba(255, 160, 30, 255 - alpha));
                canvas.blend_pixel(left + 1, 150 - distance, Color::rgba(255, 160, 30, alpha));
            }
        }
        5 => canvas.fill_rect(bounds, FG),
        6 => {
            canvas.fill_rect(bounds, BG);
            for bar in 0..30 {
                let height = (13 * bar + 7 * frame) % 115 + 1;
                canvas.fill_rect(Rect::new(50 + bar * 10, 170 - height, 7, height as u32), FG);
            }
        }
        7 => {
            if frame > 0 {
                let old = Rect::new(bounds.x - 6, 120, 24, 24);
                region.insert(old);
                canvas.fill_rect(old, BG);
            }
            canvas.fill_rect(bounds, FG);
        }
        8 => {
            let other = Rect::new(390, 220, 32, 32);
            region.insert(other);
            canvas.fill_rect(other, ink);
            canvas.fill_rect(bounds, ink);
        }
        9 => {
            canvas.fill_rect(bounds, BG);
            for row in 0..9 {
                canvas.draw_text(
                    24,
                    60 + row * 20 - frame % 18,
                    "Scrolling diagnostic text",
                    FG,
                );
            }
        }
        10 => {
            canvas.fill_rect(
                bounds,
                if frame % 2 == 0 {
                    FG
                } else {
                    Color::rgb(54, 110, 230)
                },
            );
            region = DamageRegion::full();
        }
        _ => canvas.fill_rect(bounds, ink),
    }
    region
}

fn run(mut window: Window) {
    assert!(window.supports_damage());
    assert!(window.set_close_grace(6000));
    let mut previous = vec![0; 480 * 300];
    for case in 0..12 {
        for partial in [false, true] {
            window.canvas().fill_rect(SCREEN, BG);
            assert!(window.present_damage(&DamageRegion::full()));
            previous.copy_from_slice(window.canvas().pixels);
            if case == 11 {
                let _ = sleep_for_ns(500_000_000);
                continue;
            }
            for frame in 0..if case == 3 { 2 } else { 32 } {
                if case == 3 {
                    let _ = sleep_for_ns(1_000_000_000);
                }
                let start = now();
                let damage = draw(&mut window, case, frame);
                let paint = now() - start;
                let canvas = window.canvas();
                let changed = canvas
                    .pixels
                    .iter()
                    .zip(&previous)
                    .filter(|(new, old)| new != old)
                    .count();
                previous.copy_from_slice(canvas.pixels);
                let area = if damage.is_full() {
                    144000
                } else {
                    damage.rects().iter().map(|rect| rect.w * rect.h).sum()
                };
                let start = now();
                assert!(if partial {
                    window.present_damage(&damage)
                } else {
                    window.commit_reply()
                });
                let submit = now() - start;
                debug_log(&format!(
                    "DL05 {case} {} {frame} {changed} {area} {} {paint} {submit}\n",
                    partial as u8,
                    damage.rects().len()
                ));
            }
        }
    }
}
#[no_mangle]
extern "C" fn _start() -> ! {
    run(Window::connect(WindowConfig {
        width: 480,
        height: 300,
        title: "Sunlight Clock Damage Probe",
        decoration: WindowDecoration::Normal,
    })
    .unwrap());
    debug_log("DL05 done\n");
    ProcessExit::exit(0)
}
