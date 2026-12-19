use super::*;
#[path = "damage_tests/publication_tests.rs"]
mod publication_tests;

const GUARD: u32 = 0x6789_abcd;

fn client(id: u64, bounds: Rect, pixels: &mut [u32]) -> Window {
    let mut window = test_window(
        id,
        bounds.x as u32,
        bounds.y as u32,
        bounds.w,
        bounds.h,
        WindowType::Normal,
        WindowState::Normal,
        ZIndexType::Normal,
    );
    window.buffer = pixels.as_mut_ptr();
    window
}

fn attach(state: &mut CompositorState, width: u32, height: u32, pitch: u32, front: &mut [u32]) {
    state.fb_width = width;
    state.fb_height = height;
    state.fb_pitch = pitch * 4;
    state.back_buffer = alloc_page_aligned_pixels(front.len(), GUARD);
    state.display_backend = backend::DisplayBackend::Limine {
        fb: front.as_mut_ptr(),
        pitch_words: pitch as usize,
    };
}

fn reference(state: &mut CompositorState, pixels: &mut [u32]) {
    let saved = state.software_cursor;
    pixels.fill(DESKTOP_COLOR);
    paint_scene_region(state, pixels, screen_rect(state));
    draw_cursor(state, pixels);
    state.software_cursor = saved;
}

fn compare_desktop(state: &mut CompositorState, front: &[u32], expected: &mut [u32], step: usize) {
    reference(state, expected);
    let stride = fb_stride(state);
    let width = state.fb_width as usize;
    let height = state.fb_height as usize;
    for row in 0..height {
        let origin = row * stride;
        for (name, pixels) in [("back", &*state.back_buffer), ("front", front)] {
            let span = origin..origin + width;
            if let Some(column) = pixels[span.clone()]
                .iter()
                .zip(&expected[span])
                .position(|(new, old)| new != old)
            {
                panic!(
                    "{name}: step {step}, pixel ({column},{row}), {:08x} != {:08x}",
                    pixels[origin + column],
                    expected[origin + column]
                );
            }
        }
        assert!(front[origin + width..origin + stride]
            .iter()
            .all(|&word| word == GUARD));
        assert!(state.back_buffer[origin + width..origin + stride]
            .iter()
            .all(|&word| word == GUARD));
    }
    assert!(front[height * stride..].iter().all(|&word| word == GUARD));
    assert!(state.back_buffer[height * stride..]
        .iter()
        .all(|&word| word == GUARD));
}

fn textured_surface(photo: Option<&[u8]>, width: u32, height: u32) -> Vec<u32> {
    (0..height)
        .flat_map(|row| {
            (0..width).map(move |column| {
                if let Some(photo) = photo {
                    let offset = ((row as usize % 240) * 320 + column as usize % 320) * 4;
                    0xff00_0000
                        | (u32::from_le_bytes(photo[offset..offset + 4].try_into().unwrap())
                            & 0x00ff_ffff)
                } else {
                    0xff00_0000 | (row.wrapping_mul(7213) ^ column.wrapping_mul(477)) & 0x00ff_ffff
                }
            })
        })
        .collect()
}

fn mixed(photo: Option<&[u8]>) {
    for (case, (width, height)) in [(351, 253), (501, 337), (663, 445)].into_iter().enumerate() {
        let pitch = width + 9;
        let mut front = vec![GUARD; (pitch * height) as usize + 32];
        let mut expected = front.clone();
        let mut background = textured_surface(photo, width, height);
        let mut alpha = vec![0x8879_5a35; 267 * 155];
        let mut opaque = vec![0xff65_482a; 237 * 137];
        let mut root = client(1, Rect::new(0, 0, width, height), &mut background);
        root.config.window_type = WindowType::Desktop;
        root.config.state = WindowState::Fullscreen;
        root.config.border = BorderStyle::None;
        let mut first = client(2, Rect::new(11, 55, 237, 137), &mut opaque);
        let title = b"A long window title that deliberately spills past the chrome";
        first.config.title[..title.len()].copy_from_slice(title);
        let mut second = client(3, Rect::new(98, 95, 267, 155), &mut alpha);
        second.config.surface_material = SurfaceMaterial::WindowGlassStraightArgb;
        let mut state = if case == 0 && photo.is_none() {
            test_state(vec![first, second])
        } else {
            test_state(vec![root, first, second])
        };
        attach(&mut state, width, height, pitch, &mut front[8..]);
        let initial = state.windows.len() - 2;
        mark_dirty_full(&mut state);
        redraw_scene(&mut state);
        let mut seed = 0xd820_bbf4u32.wrapping_add(case as u32);
        for step in 0..400 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let which = initial + ((seed >> 16) as usize & 1);
            let operation = step % 20;
            match operation {
                0 | 1 | 2 | 3 | 4 => {
                    let old = window_scene_bounds(&state, &state.windows[which]);
                    let win = &mut state.windows[which];
                    if operation <= 2 {
                        win.x = (seed >> 9) % (width + 10);
                        win.y = 43 + (seed >> 19) % (height - 43);
                    } else {
                        win.width = MIN_WIN_W + (seed >> 21) % 139;
                        win.height = MIN_WIN_H + (seed >> 9) % 111;
                    }
                    let new = window_scene_bounds(&state, &state.windows[which]);
                    mark_decoration_transition_damage(&mut state, Some(old), Some(new));
                    redraw_scene(&mut state);
                }
                5 | 6 | 7 => {
                    // Modify stable backing before the same full-publication mark
                    // used by COMMIT_FRAME; no source changes while the oracle runs.
                    let backing = if state.windows[which].id == 2 {
                        &mut opaque
                    } else {
                        &mut alpha
                    };
                    let index = (seed as usize) % backing.len();
                    backing[index] ^= 0x0053_b2aa;
                    if mark_surface_commit(&mut state, which, false) {
                        redraw_scene(&mut state);
                    }
                }
                8 | 9 | 10 => {
                    let old = (state.mouse_x as u32, state.mouse_y as u32);
                    let target = if operation == 8 {
                        let (x, y, w, _) = state.windows[which].chrome_rect(width, height);
                        (
                            (x + w).saturating_sub(13).min(width - 1),
                            (y + 15).min(height - 1),
                        )
                    } else {
                        ((seed >> 5) % width, (seed >> 15) % height)
                    };
                    state.mouse_x = target.0 as u16;
                    state.mouse_y = target.1 as u16;
                    let edge = operation == 9;
                    state.prev_buttons = u8::from(edge);
                    state.active_cursor = if operation == 10 {
                        CursorShape::Text
                    } else {
                        CursorShape::Pointer
                    };
                    if mark_all_control_transitions(&mut state, old, target, edge)
                        || !move_software_cursor(&mut state)
                    {
                        redraw_scene(&mut state);
                    }
                }
                11 | 12 => {
                    state.windows[which].config.state = if operation == 11 {
                        WindowState::Minimized
                    } else {
                        WindowState::Normal
                    };
                    // Model the following activation/generic-state invalidation.
                    mark_dirty_full(&mut state);
                    redraw_scene(&mut state);
                }
                13 => {
                    state.windows.swap(initial, initial + 1);
                    mark_dirty_full(&mut state);
                    redraw_scene(&mut state);
                }
                14 | 15 => {
                    if initial != 0 {
                        state.windows[0].desktop_overlays[0] =
                            (operation == 14).then_some(Rect::new(81, 61, 180, 125));
                        assert!(mark_surface_commit(&mut state, 0, false));
                    } else {
                        mark_dirty_full(&mut state);
                    }
                    redraw_scene(&mut state);
                }
                16 => {
                    let mut removed = state.windows.remove(which);
                    mark_dirty_full(&mut state);
                    redraw_scene(&mut state);
                    compare_desktop(&mut state, &front[8..], &mut expected, step + 1000);
                    removed.has_presented_frame = false;
                    state.windows.insert(which, removed);
                    compare_desktop(&mut state, &front[8..], &mut expected, step + 2000);
                    state.windows[which].has_presented_frame = true;
                    assert!(mark_surface_commit(&mut state, which, true));
                    redraw_scene(&mut state);
                }
                17 => {
                    for index in 0..17 {
                        mark_dirty_rect(&mut state, Rect::new(index * 10, 1, 1, 1));
                    }
                    assert!(state.dirty.overflowed);
                    redraw_scene(&mut state);
                }
                18 => {
                    mark_dirty_rect(&mut state, Rect::new(0, 0, width - 1, height - 1));
                    redraw_scene(&mut state);
                }
                _ => {
                    state.presentation_uncertain = true;
                    mark_dirty_rect(&mut state, Rect::new(1, 1, 1, 1));
                    redraw_scene(&mut state);
                    assert!(!state.presentation_uncertain);
                }
            }
            compare_desktop(&mut state, &front[8..], &mut expected, step);
            assert!(front[..8].iter().all(|&word| word == GUARD));
        }
    }
}

#[test]
fn mixed_scene_matches_independent_full_destination() {
    mixed(None);
}

#[test]
fn failed_partial_transfer_retries_full_once() {
    let mut damage = dirty::DirtyList::new();
    let first = Rect::new(1, 2, 3, 4);
    let second = Rect::new(6, 20, 3, 4);
    let third = Rect::new(15, 30, 3, 4);
    for rect in [first, second, third] {
        damage.mark(rect);
    }
    let mut calls = Vec::new();
    assert!(submit_damage(&damage, false, |rect| {
        calls.push(rect);
        rect != Some(second)
    }));
    assert_eq!(calls, [Some(first), Some(second), None]);
    calls.clear();
    assert!(!submit_damage(&damage, true, |rect| {
        calls.push(rect);
        false
    }));
    assert_eq!(calls, [None]);
}

#[test]
#[ignore = "supply the existing photograph with DISPLAY_TEST_PHOTO"]
fn mixed_photographic_scene_matches_full_destination() {
    let photo = std::fs::read(std::env::var("DISPLAY_TEST_PHOTO").unwrap()).unwrap();
    assert_eq!(photo.len(), 320 * 240 * 4);
    mixed(Some(&photo));
}

fn frame_words(variable: &str, width: usize, height: usize) -> Vec<u32> {
    let bytes = std::fs::read(std::env::var(variable).unwrap()).unwrap();
    assert_eq!(bytes.len(), 8 * width * height);
    bytes
        .chunks_exact(4)
        .map(|word| u32::from_le_bytes(word.try_into().unwrap()))
        .collect()
}

fn paint_workload(
    kind: char,
    phase: usize,
    width: u32,
    height: u32,
    pixels: &mut [u32],
    frames: &[u32],
) {
    let mut canvas = Canvas::new(pixels, width, width, height);
    canvas.fill_rect(Rect::new(0, 0, width, height), Color(0xff161626));
    match kind {
        'B' | 'J' if phase != 0 => canvas.put_pixel(95, 100, Color(0xffc9deaf)),
        'C' => {
            let mut title = [0; 64];
            title[..8].copy_from_slice(if phase == 0 { b"Score 19" } else { b"Score 20" });
            draw_title(
                &mut canvas,
                &title,
                Rect::new(70, 70, 160, 28),
                Color(0xffffffff),
            );
        }
        'D' => sunlight_ui::widgets::solar_clock::draw_analog_face(
            &mut canvas,
            Rect::new(45, 35, 330, 330),
            &sunlight_ui::Theme::sunlight_dark(),
            (3735 + phase as u64) * 1_000_000_000,
        ),
        'E' if phase != 0 => canvas.fill_rect(Rect::new(80, 75, 32, 32), Color(0xff59abd7)),
        'F' | 'G' => {
            let count = (width * height) as usize;
            canvas
                .pixels
                .copy_from_slice(&frames[phase * count..(phase + 1) * count]);
        }
        _ => {}
    }
}

#[test]
#[ignore = "paired release benchmark; supply DAMAGE_MAIN and DAMAGE_WIDE fixtures"]
fn ten_workloads_paired() {
    use std::time::Instant;
    let (width, height) = (1280, 800);
    let main = frame_words("DAMAGE_MAIN", 320, 240);
    let wide = frame_words("DAMAGE_WIDE", 640, 360);
    for (kind, w, h) in [
        ('A', 420, 448),
        ('B', 420, 448),
        ('C', 420, 448),
        ('D', 420, 448),
        ('E', 420, 448),
        ('F', 320, 240),
        ('G', 640, 360),
        ('H', 420, 448),
        ('I', 420, 448),
        ('J', 420, 448),
    ] {
        let new_w = if kind == 'I' { 497 } else { w };
        let mut before = vec![0; (w * h) as usize];
        let mut after = vec![0; (new_w * h) as usize];
        let mut background: Vec<u32> = (0..width * height)
            .map(|index| 0xff404040 | ((index % 127) << 16) | (index / width % 120))
            .collect();
        let mut cover = vec![0xff556645; 260 * 240];
        let mut front = vec![0; (width * height) as usize];
        let mut expected = front.clone();
        let frames = if kind == 'F' { &main } else { &wide };
        paint_workload(kind, 0, w, h, &mut before, frames);
        paint_workload(kind, 1, new_w, h, &mut after, frames);
        let mut root = client(1, Rect::new(0, 0, width, height), &mut background);
        root.config.window_type = WindowType::Desktop;
        root.config.border = BorderStyle::None;
        root.config.state = WindowState::Fullscreen;
        let mut state = test_state(vec![
            root,
            client(2, Rect::new(130, 100, w, h), &mut before),
        ]);
        if kind == 'J' {
            state
                .windows
                .push(client(3, Rect::new(200, 145, 260, 240), &mut cover));
        }
        attach(&mut state, width, height, width, &mut front);
        state.hw_cursor_active = true;
        mark_dirty_full(&mut state);
        redraw_scene(&mut state);
        let initial = state.back_buffer.to_vec();
        if kind == 'A' {
            std::println!("D03_IDLE 0");
            continue;
        }
        let old = window_scene_bounds(&state, &state.windows[1]);
        let x = if kind == 'H' { 237 } else { 130 };
        state.windows[1] = client(2, Rect::new(x, 100, new_w, h), &mut after);
        let new = window_scene_bounds(&state, &state.windows[1]);
        let commit = !matches!(kind, 'H' | 'I');
        let mut before_transfer = dirty::DirtyList::new();
        if commit {
            let (x, y, w, h) = state.windows[1].chrome_rect(width, height);
            before_transfer.mark(clip_to_screen(
                Rect::new(x as i32, y as i32, w, h),
                width,
                height,
            ));
        } else {
            before_transfer.mark_full();
        }
        for sample in 0..64 {
            for full in [sample % 2 == 0, sample % 2 != 0] {
                state.back_buffer.copy_from_slice(&initial);
                front.copy_from_slice(&initial);
                #[cfg(feature = "display-latency")]
                latency::witness_start();
                if commit {
                    assert!(mark_surface_commit(&mut state, 1, false));
                } else {
                    mark_decoration_transition_damage(&mut state, Some(old), Some(new));
                }
                let registered = state.dirty;
                if full {
                    mark_dirty_full(&mut state);
                }
                let start = Instant::now();
                let effective = compose_pending_damage(&mut state);
                let compose = start.elapsed().as_nanos();
                let sent = if full { &before_transfer } else { &effective };
                let start = Instant::now();
                present_damage(&mut state, sent);
                let present = start.elapsed().as_nanos();
                let pixels = |damage: &dirty::DirtyList| {
                    if damage.full {
                        u64::from(width * height)
                    } else {
                        damage.pixels()
                    }
                };
                #[cfg(feature = "display-latency")]
                let (work, row) = latency::witness_result();
                #[cfg(not(feature = "display-latency"))]
                let (work, row) = ([0u64; 9], [0u64; 30]);
                compare_desktop(&mut state, &front, &mut expected, sample);
                if sample == 0 {
                    let source = if kind == 'I' {
                        -1
                    } else {
                        before.iter().zip(&after).filter(|(a, b)| a != b).count() as i64
                    };
                    let changed = initial
                        .iter()
                        .zip(state.back_buffer.iter())
                        .filter(|(a, b)| a != b)
                        .count();
                    std::println!(
                        "D03_WORK {kind} {} [{source}, {changed}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}]",
                        u8::from(full), if commit { new_w * h } else { 0 }, registered.count,
                        pixels(&registered), effective.count + usize::from(effective.full),
                        pixels(&effective), sent.count + usize::from(sent.full), pixels(sent),
                        row[16], work[4], work[6], work[5], row[23], row[28], row[29],
                    );
                }
                std::println!(
                    "D03_TIME {kind} {} {sample} {compose} {present}",
                    u8::from(full)
                );
            }
        }
    }
}

#[test]
#[ignore = "release timing sweep"]
fn area_crossover() {
    use std::time::Instant;
    let (width, height) = (1280, 800);
    let mut backdrop = textured_surface(None, width, height);
    let mut client_pixels = vec![0x9f22_4455; 640 * 360];
    let mut root = client(1, Rect::new(0, 0, width, height), &mut backdrop);
    root.config.window_type = WindowType::Desktop;
    root.config.state = WindowState::Fullscreen;
    root.config.border = BorderStyle::None;
    let mut foreground = client(2, Rect::new(275, 190, 640, 360), &mut client_pixels);
    foreground.config.surface_material = SurfaceMaterial::WindowGlassStraightArgb;
    let mut state = test_state(vec![root, foreground]);
    let mut front = vec![0; (width * height) as usize];
    attach(&mut state, width, height, width, &mut front);
    let screen = screen_rect(&state);
    let mut pixels = vec![0; (width * height) as usize];
    for coverage in [20, 40, 50, 60, 70, 80, 90, 100] {
        let clip_height = height * coverage / 100;
        let clip = Rect::new(0, ((height - clip_height) / 2) as i32, width, clip_height);
        for sample in 0..48 {
            for full in [sample % 2 == 0, sample % 2 != 0] {
                let start = Instant::now();
                paint_scene_region(&state, &mut pixels, if full { screen } else { clip });
                let compose_ns = start.elapsed().as_nanos();
                std::hint::black_box(&pixels);
                std::println!("D03_AREA {coverage} {} {compose_ns}", u8::from(full));
            }
        }
    }
}
