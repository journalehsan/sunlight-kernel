use super::*;
use decoration::REFERENCE;

#[test]
#[ignore = "explicit release profiling only"]
fn measure_decoration_stages() {
    use std::time::Instant;
    let state = test_state(vec![]);
    let mut pixels = vec![0xff123456; 800 * 600];
    let mut title = [0; 64];
    title[..14].copy_from_slice(b"Sunlight Clock");
    for sample in 0..101 {
        for original in [sample % 2 == 0, sample % 2 != 0] {
            REFERENCE.set(original);
            for workload in 0..3 {
                let width = if workload == 1 { 320 + sample * 3 } else { 422 };
                let rect = Rect::new(55, 50, width, 480);
                let active = workload != 2 || sample % 2 == 0;
                let begin = Instant::now();
                draw_solar_halo(&state, &mut pixels, rect, 10, 28, 0, 38);
                let ambient = begin.elapsed().as_nanos();
                let mut canvas = back_buffer_canvas(&state, &mut pixels);
                let start = Instant::now();
                decoration::chrome(&mut canvas, rect, 10, Some(Color(0xff343435)));
                let geometry = start.elapsed().as_nanos();
                let start = Instant::now();
                let layout = sunlight_ui::horizon::layout_controls(
                    55,
                    50,
                    width,
                    32,
                    HORIZON_METRICS,
                    false,
                    false,
                );
                let hover = (workload == 2).then_some(sunlight_ui::HorizonControl::Close);
                sunlight_ui::horizon::draw_control_strip(
                    &mut canvas,
                    &layout,
                    &horizon_palette(),
                    active,
                    false,
                    hover,
                    None,
                    None,
                );
                let buttons = start.elapsed().as_nanos();
                let start = Instant::now();
                draw_title(
                    &mut canvas,
                    &title,
                    Rect::new(67, 51, 200, 30),
                    Color(0xffffffff),
                );
                let text = start.elapsed().as_nanos();
                core::hint::black_box(&pixels);
                std::println!(
                    "BENCH {sample} {original} {workload} {ambient} {geometry} {buttons} {text}"
                );
            }
        }
    }
    REFERENCE.set(false);
}

fn compare(background: &[u32], mut paint: impl FnMut(&mut [u32])) {
    let mut original = background.to_vec();
    let mut optimized = original.clone();
    REFERENCE.set(true);
    paint(&mut original);
    REFERENCE.set(false);
    paint(&mut optimized);
    if let Some(index) = original
        .iter()
        .zip(&optimized)
        .position(|(old, new)| old != new)
    {
        panic!(
            "pixel {index}: {:08x} != {:08x}",
            original[index], optimized[index]
        );
    }
}

#[test]
#[ignore = "supply a 320x240 BGRA photo via DISPLAY_TEST_PHOTO"]
fn photographic_overlap() {
    let bytes = std::fs::read(std::env::var("DISPLAY_TEST_PHOTO").unwrap()).unwrap();
    assert_eq!(bytes.len(), 320 * 240 * 4);
    let pixels: Vec<_> = bytes
        .chunks_exact(4)
        .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
        .collect();
    let mut state = test_state(vec![]);
    state.fb_width = 320;
    state.fb_height = 240;
    state.fb_pitch = 320 * 4;
    compare(&pixels, |back| {
        for (left, top) in [(-20, 10), (34, 83), (53, 89), (288, 200)] {
            let rect = Rect::new(left, top, 210, 129);
            draw_solar_halo(&state, back, rect, 10, 28, 0, 38);
            draw_solar_halo(&state, back, rect, 10, 10, SUNLIGHT_ACCENT, 40);
            decoration::chrome(&mut back_buffer_canvas(&state, back), rect, 10, None);
        }
    });
}

#[test]
fn clipped_effects_and_span_boundaries() {
    let mut state = test_state(vec![]);
    state.fb_width = 117;
    state.fb_height = 91;
    state.fb_pitch = 123 * 4;
    let background: Vec<_> = (0u32..123 * 91)
        .map(|index| index.wrapping_mul(2654435761))
        .collect();
    for size in 1..=61 {
        for corner in [0, 9, 10, 15] {
            let rect = Rect::new(size - 34, 16 - size / 2, size as u32, 63 - size as u32);
            compare(&background, |pixels| {
                let mut canvas = back_buffer_canvas(&state, pixels);
                decoration::chrome(
                    &mut canvas,
                    rect,
                    corner.min(10),
                    (size % 2 == 0).then_some(Color(0xff123456)),
                );
            });
            if size as u32 > 2 * corner && rect.h > 2 * corner {
                compare(&background, |pixels| {
                    draw_solar_halo(&state, pixels, rect, corner, 28, 0, 38);
                    draw_solar_halo(&state, pixels, rect, corner, 10, SUNLIGHT_ACCENT, 40);
                });
            }
        }
    }
}

#[test]
fn mixed_window_lifecycle() {
    let mut state = test_state(vec![]);
    let mut source = vec![0x80123456u32; 1280 * 800];
    let dimensions = [
        (MIN_WIN_W, MIN_WIN_H),
        (41, 17),
        (159, 101),
        (160, 120),
        (320, 240),
        (420, 450),
        (640, 360),
        (800, 600),
        (1280, 720),
    ];
    for cycle in 0..100u32 {
        let (width, height) = if cycle % 9 == 8 {
            (1280, 800)
        } else {
            (513, 369)
        };
        state.fb_width = width;
        state.fb_height = height;
        state.fb_pitch = 4 * (width + 3);
        let background: Vec<_> = (0..(width + 3) * height)
            .map(|index| match cycle % 5 {
                0 => 0xff080808,
                1 => 0xffeeeeee,
                2 => 0xff000000 | index * 13,
                3 => {
                    if (index / 8 + index / (width + 3) / 8) % 2 == 0 {
                        0
                    } else {
                        u32::MAX
                    }
                }
                _ => index.wrapping_mul(2654435761),
            })
            .collect();
        let mut peer = test_window(
            2,
            36,
            40,
            160,
            120,
            WindowType::Normal,
            WindowState::Normal,
            ZIndexType::Normal,
        );
        peer.buffer = source.as_mut_ptr();
        let (wide, high) = dimensions[cycle as usize % dimensions.len()];
        let mut win = test_window(
            1,
            10,
            10,
            wide,
            high,
            WindowType::Normal,
            WindowState::Normal,
            ZIndexType::Normal,
        );
        win.buffer = source.as_mut_ptr();
        for phase in 0..12 {
            source[0] = cycle * 10 + phase;
            match phase {
                1 => win.config.title[..5].copy_from_slice(b"Clock"),
                2 => {
                    win.config.title.fill(b'A');
                    win.x = cycle * 37 % width;
                    win.y = cycle * 19 % height;
                }
                3 => {
                    win.width = wide - 7;
                    win.height = high - 2;
                    win.config.z_index_type = ZIndexType::OnTop;
                }
                4 => win.config.state = WindowState::Minimized,
                5 => win.config.state = WindowState::Maximized,
                6 => win.config.state = WindowState::Fullscreen,
                7 => {
                    win.config.state = WindowState::Normal;
                    win.config.decoration = WindowDecoration::HiddenOverlay;
                }
                8 => {
                    win.overlay_decorations_visible = true;
                    win.rolled_up = cycle % 2 == 0;
                }
                9 => {
                    win.rolled_up = false;
                    win.config.decoration = WindowDecoration::Normal;
                    win.config.state = WindowState::Minimized;
                }
                10 => {
                    win.config.state = WindowState::Normal;
                    win.x = width.saturating_sub(win.width / 2);
                    win.y = height.saturating_sub(win.height / 2);
                }
                _ => {}
            }
            state.mouse_x = (win.x + win.width.saturating_sub(16 + 32 * (cycle % 4))) as _;
            state.mouse_y = (win.y + 16) as _;
            state.prev_buttons = (cycle % 2) as _;
            compare(&background, |pixels| {
                composite_window(&state, pixels, &peer, phase % 2 == 0);
                if phase != 11 {
                    composite_window(&state, pixels, &win, phase % 2 != 0);
                }
            });
        }
    }
}
