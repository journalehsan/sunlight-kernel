use super::*;

const GUARD: u32 = 0xa159_4206;
const PITCH_PAD: u32 = 7;

fn window(id: u64, x: u32, y: u32, w: u32, h: u32, pixels: &mut [u32]) -> Window {
    let mut win = test_window(
        id,
        x,
        y,
        w,
        h,
        WindowType::Normal,
        WindowState::Normal,
        ZIndexType::Normal,
    );
    win.buffer = pixels.as_mut_ptr();
    win
}

fn borderless(win: &mut Window) {
    win.config.border = BorderStyle::None;
}

fn desktop(width: u32, height: u32, pixels: &mut [u32]) -> Window {
    let mut win = window(1, 0, 0, width, height, pixels);
    win.config.window_type = WindowType::Desktop;
    win.config.state = WindowState::Fullscreen;
    borderless(&mut win);
    win
}

fn setup(width: u32, height: u32, windows: Vec<Window>) -> CompositorState {
    let mut state = test_state(windows);
    state.fb_width = width;
    state.fb_height = height;
    state.fb_pitch = (width + PITCH_PAD) * 4;
    state.back_buffer = alloc_page_aligned_pixels((fb_stride(&state) * height as usize) + 8, GUARD);
    state
}

fn stable_pixels(size: usize, mut seed: u32) -> Vec<u32> {
    (0..size).map(|_| next(&mut seed)).collect()
}

fn next(seed: &mut u32) -> u32 {
    *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
    *seed
}

struct Differential {
    other: PixelBuffer,
    cursor: SoftwareCursorState,
    adaptive: PixelBuffer,
    adaptive_cursor: SoftwareCursorState,
    full: Vec<u32>,
    count: usize,
}

impl Differential {
    fn new(state: &CompositorState) -> Self {
        Self {
            other: alloc_page_aligned_pixels(state.back_buffer.len(), GUARD),
            cursor: state.software_cursor,
            adaptive: alloc_page_aligned_pixels(state.back_buffer.len(), GUARD),
            adaptive_cursor: state.software_cursor,
            full: vec![GUARD; state.back_buffer.len()],
            count: 0,
        }
    }

    fn compare(&mut self, state: &mut CompositorState) {
        self.count += 1;
        let damage = state.dirty;
        let baseline = compose_pending_damage_using(state, occlusion::Mode::Damage);
        let baseline_cursor = state.software_cursor;
        core::mem::swap(&mut state.back_buffer, &mut self.other);
        state.dirty = damage;
        state.software_cursor = self.cursor;
        let candidate = compose_pending_damage_using(state, occlusion::Mode::Forced);
        self.cursor = state.software_cursor;
        assert_eq!(
            (candidate.full, candidate.as_slice()),
            (baseline.full, baseline.as_slice())
        );
        core::mem::swap(&mut state.back_buffer, &mut self.other);
        core::mem::swap(&mut state.back_buffer, &mut self.adaptive);
        state.dirty = damage;
        state.software_cursor = self.adaptive_cursor;
        let adaptive = compose_pending_damage_using(state, occlusion::Mode::Adaptive);
        self.adaptive_cursor = state.software_cursor;
        assert_eq!(
            (adaptive.full, adaptive.as_slice()),
            (baseline.full, baseline.as_slice())
        );
        core::mem::swap(&mut state.back_buffer, &mut self.adaptive);

        let screen = screen_rect(state);
        fill_scene_background(state, &mut self.full, screen);
        paint_scene_region(state, &mut self.full, screen);
        draw_cursor(state, &mut self.full);
        state.software_cursor = baseline_cursor;
        for (name, pixels) in [
            ("damage", &*state.back_buffer),
            ("forced", &*self.other),
            ("adaptive", &*self.adaptive),
        ] {
            if let Some(index) = pixels.iter().zip(&self.full).position(|(a, b)| a != b) {
                let stride = fb_stride(state);
                panic!(
                    "{name} mismatch at step {}, ({},{}): {:08x} != {:08x}",
                    self.count,
                    index % stride,
                    index / stride,
                    pixels[index],
                    self.full[index],
                );
            }
        }
    }
}

#[test]
fn mixed_operations_match_full_and_qualified_damage_renderers() {
    let mut count = 0;
    for (width, height, mut seed) in [(319, 243, 3001), (463, 311, 4201), (527, 379, 5101)] {
        const W: u32 = 173;
        const H: u32 = 117;
        let mut background = stable_pixels((width * height) as usize, seed);
        let mut sources = (0..5)
            .map(|index| stable_pixels((W * H) as usize, seed + index + 1))
            .collect::<Vec<_>>();
        let mut windows = vec![desktop(width, height, &mut background)];
        for (index, source) in sources.iter_mut().enumerate() {
            let mut win = window(
                (index + 2) as u64,
                43 + index as u32 * 19,
                60 + index as u32 * 14,
                W,
                H,
                source,
            );
            if index == 1 || index == 4 {
                win.config.surface_material = SurfaceMaterial::WindowGlassStraightArgb;
            }
            if index >= 3 {
                borderless(&mut win);
            }
            let title = b"Long title with glyphs near the dirty boundaries";
            win.config.title[..title.len()].copy_from_slice(title);
            windows.push(win);
        }
        let mut state = setup(width, height, windows);
        let mut oracle = Differential::new(&state);
        mark_dirty_full(&mut state);
        oracle.compare(&mut state);
        for step in 0..1100 {
            let choice = next(&mut seed);
            let index = 1 + ((choice >> 16) as usize % 5);
            match step % 23 {
                0..=4 => {
                    let old = footprint(&state, &state.windows[index]);
                    let win = &mut state.windows[index];
                    if step % 23 <= 2 {
                        win.x = (choice >> 4) % (width + 31);
                        win.y = (choice >> 12) % (height + 37);
                    } else {
                        win.width = 5 + (choice >> 11) % (W + 53);
                        win.height = 4 + (choice >> 18) % (H + 41);
                    }
                    let new = footprint(&state, &state.windows[index]);
                    mark_decoration_transition_damage(&mut state, Some(old), Some(new));
                }
                5..=9 => {
                    let source = &mut sources[(state.windows[index].id - 2) as usize];
                    for _ in 0..10 {
                        let pixel = (next(&mut seed) >> 3) as usize % source.len();
                        source[pixel] ^= next(&mut seed);
                    }
                    mark_surface_commit(&mut state, index, false);
                }
                10 => {
                    state.windows.swap(index, 5);
                    mark_dirty_full(&mut state);
                }
                11..=13 => {
                    state.windows[index].config.state = match step % 23 {
                        11 => WindowState::Minimized,
                        12 => WindowState::Maximized,
                        _ => WindowState::Normal,
                    };
                    mark_dirty_full(&mut state);
                }
                14 => {
                    state.windows[index].hidden ^= true;
                    mark_dirty_full(&mut state);
                }
                15 => {
                    state.active_workspace_id ^= 1;
                    mark_dirty_full(&mut state);
                }
                16 => {
                    state.windows[index].workspace_id ^= 1;
                    mark_dirty_full(&mut state);
                }
                17 => {
                    let pixel = (choice as usize) % background.len();
                    background[pixel] = choice;
                    state.windows[0].desktop_overlays[0] =
                        (choice & 256 != 0).then_some(Rect::new(42, 60, 121, 79));
                    assert!(mark_surface_commit(&mut state, 0, false));
                }
                18 => {
                    let mut win = state.windows.remove(index);
                    mark_dirty_full(&mut state);
                    oracle.compare(&mut state);
                    win.has_presented_frame = false;
                    state.windows.insert(index, win);
                    oracle.compare(&mut state);
                    state.windows[index].has_presented_frame = true;
                    mark_surface_commit(&mut state, index, true);
                }
                19 => {
                    let win = &mut state.windows[index];
                    win.rolled_up ^= true;
                    mark_dirty_full(&mut state);
                }
                20 => {
                    let win = &mut state.windows[index];
                    win.surface_width_pixels = 1 + ((choice >> 15) % W);
                    win.surface_height_rows = 1 + ((choice >> 23) % H);
                    win.config.surface_material = if choice & 1 != 0 {
                        SurfaceMaterial::WindowGlassStraightArgb
                    } else {
                        SurfaceMaterial::OpaqueXrgb
                    };
                    mark_dirty_full(&mut state);
                }
                21 => {
                    let old = (state.mouse_x as u32, state.mouse_y as u32);
                    let new = ((choice >> 5) % width, (choice >> 19) % height);
                    state.mouse_x = new.0 as u16;
                    state.mouse_y = new.1 as u16;
                    state.prev_buttons ^= 1;
                    mark_all_control_transitions(&mut state, old, new, true);
                }
                _ => {
                    for x in (0..51).step_by(3) {
                        mark_dirty_rect(&mut state, Rect::new(x, 111, 1, 1));
                    }
                    assert!(state.dirty.overflowed);
                }
            }
            oracle.compare(&mut state);
        }
        count += oracle.count;
    }
    assert_eq!(count, 3591);
    std::println!("mixed occlusion oracle: {count} complete pixel comparisons");
}

fn footprint(state: &CompositorState, win: &Window) -> Rect {
    if win.config.border == BorderStyle::None || win.config.state == WindowState::Fullscreen {
        window_content_rect(state, win)
    } else {
        window_scene_bounds(state, win)
    }
}

#[test]
fn two_opaque_surfaces_cover_one_client_except_one_pixel() {
    let mut wallpaper = vec![0xdead_beef; 320 * 240];
    let mut lower = vec![0x1234_5678; 80 * 60];
    let mut left = vec![0x00aa_bbcc; 40 * 60];
    let mut right = vec![0x00dd_eeff; 40 * 60];
    let mut windows = vec![
        desktop(320, 240, &mut wallpaper),
        window(2, 32, 64, 80, 60, &mut lower),
        window(3, 32, 64, 40, 60, &mut left),
        window(4, 72, 64, 40, 60, &mut right),
    ];
    for win in &mut windows {
        borderless(win);
    }
    let mut state = setup(320, 240, windows);
    let mut oracle = Differential::new(&state);
    mark_dirty_full(&mut state);
    oracle.compare(&mut state);
    let region = window_content_rect(&state, &state.windows[1]);
    let plan = occlusion::Plan::prepare(&state, region, true)
        .unwrap()
        .unwrap();
    assert_eq!(plan.stats.skipped, 2); // client and wallpaper
    assert_eq!(plan.stats.opaque_area, dirty::area(region));
    for color in [0x00f0_ba33, 0xa032_da41, 0xffbd_ae80] {
        lower.fill(color);
        assert!(mark_surface_commit(&mut state, 1, false));
        oracle.compare(&mut state);
    }
    // The upper right surface has a one-column opening on its old left edge.
    // Reduce the damaged clip to one pixel at the intersection as well.
    let old = window_content_rect(&state, &state.windows[3]);
    state.windows[3].x += 1;
    let new = window_content_rect(&state, &state.windows[3]);
    mark_decoration_transition_damage(&mut state, Some(old), Some(new));
    oracle.compare(&mut state);
    let pixel = Rect::new(region.x + 40, region.y + 5, 1, 1);
    lower[5 * 80 + 40] = 0x999a_321f;
    mark_dirty_rect(&mut state, pixel);
    oracle.compare(&mut state);
    assert_eq!(
        state.back_buffer[pixel.y as usize * fb_stride(&state) + pixel.x as usize],
        0x999a_321f
    );
}

#[test]
fn fragmentation_and_unknown_surface_fall_back_conservatively() {
    let mut wallpaper = vec![0x5574_8132; 320 * 240];
    let mut source = vec![0x00a3_b5c1; 8 * 8];
    let mut windows = vec![desktop(320, 240, &mut wallpaper)];
    for index in 0..19 {
        let mut win = window(index + 2, 20 + index as u32 * 14, 80, 8, 8, &mut source);
        borderless(&mut win);
        windows.push(win);
    }
    let mut state = setup(320, 240, windows);
    assert!(matches!(
        occlusion::Plan::prepare(&state, screen_rect(&state), true),
        Err(occlusion::Fallback::FragmentLimit)
    ));
    assert!(matches!(
        occlusion::Plan::prepare_using(
            &state, screen_rect(&state), true, occlusion::Mode::Adaptive,
            &mut occlusion::Decision::Attempt,
        ),
        Err(occlusion::Fallback::FragmentLimit)
    ));
    let mut oracle = Differential::new(&state);
    mark_dirty_full(&mut state);
    oracle.compare(&mut state);
    state.windows.truncate(3);
    state.windows[1].surface_stride_bytes = 1;
    state.windows[2].config.surface_material = SurfaceMaterial::WindowGlassStraightArgb;
    assert!(occlusion::Plan::prepare(&state, screen_rect(&state), true)
        .unwrap()
        .is_none());
    mark_dirty_full(&mut state);
    oracle.compare(&mut state);
}

#[test]
fn adaptive_selects_only_proven_two_layer_overlap() {
    use occlusion::{Decision, Fallback, Mode, Plan};
    let mut wallpaper = vec![0x1234_5678; 320 * 240];
    let mut lower_pixels = vec![0xfeab_cdef; 40 * 40];
    let mut upper_pixels = vec![0x7f98_7654; 40 * 40];
    let mut lower = window(2, 40, 80, 40, 40, &mut lower_pixels);
    let mut upper = window(3, 80, 80, 40, 40, &mut upper_pixels);
    borderless(&mut lower);
    borderless(&mut upper);
    let mut state = setup(320, 240, vec![desktop(320, 240, &mut wallpaper), lower, upper]);
    let mut oracle = Differential::new(&state);
    let check = |state: &CompositorState, clip| {
        let mut decision = Decision::Attempt;
        let plan = Plan::prepare_using(state, clip, true, Mode::Adaptive, &mut decision);
        (decision, plan.map(|candidate| candidate.is_some()))
    };
    let screen = screen_rect(&state);
    let lower_clip = window_content_rect(&state, &state.windows[1]);
    assert_eq!(check(&state, lower_clip), (Decision::TooFewLayers, Ok(false)));
    assert_eq!(check(&state, screen), (Decision::NoOverlap, Ok(false)));
    mark_dirty_full(&mut state);
    oracle.compare(&mut state);

    state.windows[2].x -= 1;
    state.windows[2].config.surface_material = SurfaceMaterial::WindowGlassStraightArgb;
    assert_eq!(check(&state, lower_clip), (Decision::UnprovenOpacity, Ok(false)));
    mark_dirty_full(&mut state);
    oracle.compare(&mut state);

    state.windows[2].config.surface_material = SurfaceMaterial::OpaqueXrgb;
    let overlap = lower_clip.intersect(window_content_rect(&state, &state.windows[2])).unwrap();
    assert_eq!(check(&state, Rect::new(overlap.x, overlap.y, 1, 1)), (Decision::Attempt, Ok(true)));
    mark_dirty_full(&mut state);
    oracle.compare(&mut state);

    state.presentation_uncertain = true;
    assert_eq!(check(&state, screen).1, Err(Fallback::UnsupportedScene));
    oracle.compare(&mut state);
    state.presentation_uncertain = false;

    for id in 4..34 {
        let mut extra = window(id, 81, 120, 40, 40, &mut upper_pixels);
        borderless(&mut extra);
        state.windows.push(extra);
    }
    assert_eq!(check(&state, screen).1, Err(Fallback::LayerLimit));
    mark_dirty_full(&mut state);
    oracle.compare(&mut state);
}

#[test]
#[ignore = "paired software composition benchmark; run separately in release"]
fn paired_occlusion_matrix() {
    use std::time::Instant;

    const WIDTH: u32 = 1280;
    const HEIGHT: u32 = 800;
    const SAMPLES: usize = 48;
    let arrangements: [(&str, &[(u32, u32, u32, u32)]); 14] = [
        ("A", &[(150, 150, 320, 240)]),
        ("B", &[(150, 150, 320, 240), (690, 150, 320, 240)]),
        ("C", &[(150, 150, 320, 240), (390, 150, 320, 240)]),
        ("D", &[(150, 150, 320, 240), (310, 150, 320, 240)]),
        ("E", &[(150, 150, 320, 240), (230, 150, 320, 240)]),
        ("F", &[(150, 150, 320, 240), (104, 104, 440, 350)]),
        (
            "G",
            &[
                (150, 150, 320, 240),
                (240, 160, 340, 260),
                (310, 140, 380, 280),
            ],
        ),
        ("H", &[(150, 150, 320, 240); 5]),
        ("I", &[(150, 150, 320, 240); 10]),
        (
            "J",
            &[
                (150, 150, 320, 240),
                (190, 200, 360, 240),
                (0, 0, 1276, 740),
            ],
        ),
        ("K", &[(150, 150, 320, 240), (104, 104, 440, 350)]),
        ("L", &[(150, 150, 320, 240), (120, 104, 440, 350)]),
        ("M", &[(150, 150, 320, 240), (200, 160, 320, 240)]),
        ("N", &[(150, 150, 320, 240); 21]),
    ];
    for (case, positions) in arrangements {
        let mut background = stable_pixels((WIDTH * HEIGHT) as usize, 2005);
        let mut surfaces = positions
            .iter()
            .enumerate()
            .map(|(index, &(_, _, w, h))| stable_pixels((w * h) as usize, 2009 + index as u32))
            .collect::<Vec<_>>();
        let mut windows = vec![desktop(WIDTH, HEIGHT, &mut background)];
        for (index, (&(mut x, mut y, mut w, mut h), surface)) in
            positions.iter().zip(&mut surfaces).enumerate()
        {
            if matches!(case, "H" | "I") {
                x += 8 * index as u32;
                y += 3 * index as u32;
            }
            if case == "N" && index > 0 {
                x += 9 * index as u32;
                y += 70;
                w = 4;
                h = 17;
            }
            let mut win = window(index as u64 + 2, x, y, w, h, surface);
            if case == "J" && index == 2 {
                win.config.state = WindowState::Maximized;
            }
            if (case == "M" || case == "N") && index > 0 {
                borderless(&mut win);
            }
            if case == "M" && index == 1 {
                win.config.surface_material = SurfaceMaterial::WindowGlassStraightArgb;
            }
            windows.push(win);
        }
        let mut state = setup(WIDTH, HEIGHT, windows);
        let modes = [occlusion::Mode::Damage, occlusion::Mode::Forced, occlusion::Mode::Adaptive];
        mark_dirty_full(&mut state);
        let _ = compose_pending_damage_using(&mut state, occlusion::Mode::Damage);
        let mut backings = modes.map(|_| {
            let mut pixels = alloc_page_aligned_pixels(state.back_buffer.len(), GUARD);
            pixels.copy_from_slice(&state.back_buffer);
            pixels
        });
        let mut cursors = [state.software_cursor; 3];
        for sample in 0..SAMPLES + 4 {
            let top = state.windows.len() - 1;
            if case == "K" || case == "L" {
                let old = footprint(&state, &state.windows[top]);
                if case == "K" {
                    state.windows[top].x = 104 + (sample * 23 % 177) as u32;
                } else {
                    state.windows[top].width = 340 + (sample * 29 % 145) as u32;
                }
                let new = footprint(&state, &state.windows[top]);
                mark_decoration_transition_damage(&mut state, Some(old), Some(new));
            } else {
                let changing = if matches!(case, "F" | "J" | "N") {
                    1
                } else {
                    1 + sample % top
                };
                let source = &mut surfaces[changing - 1];
                let offset = (sample * 8191) % source.len();
                source[offset] ^= 0x007a_302c;
                assert!(mark_surface_commit(&mut state, changing, false));
            }
            let dirty = state.dirty;
            let mut areas = [0; 3];
            for index in (0..3).map(|offset| (sample + offset) % 3) {
                state.dirty = dirty;
                core::mem::swap(&mut state.back_buffer, &mut backings[index]);
                core::mem::swap(&mut state.software_cursor, &mut cursors[index]);
                #[cfg(feature = "display-latency")]
                latency::witness_start();
                let start = Instant::now();
                let damage = compose_pending_damage_using(&mut state, modes[index]);
                let elapsed = start.elapsed().as_nanos();
                areas[index] = if damage.full {
                    u64::from(WIDTH) * u64::from(HEIGHT)
                } else {
                    damage.pixels()
                };
                if sample >= 4 {
                    #[cfg(feature = "display-latency")]
                    {
                        let (work, row) = latency::witness_result();
                        std::println!(
                            "OCCBENCH {case} {sample} {index} {elapsed} {} {:?} {:?}",
                            areas[index],
                            [row[16], row[25], row[29], work[4], work[6], work[5]],
                            latency::occlusion_witness(),
                        );
                    }
                    #[cfg(not(feature = "display-latency"))]
                    std::println!(
                        "OCCBENCH {case} {sample} {index} {elapsed} {}",
                        areas[index]
                    );
                }
                core::mem::swap(&mut state.back_buffer, &mut backings[index]);
                core::mem::swap(&mut state.software_cursor, &mut cursors[index]);
            }
            for index in 1..3 {
                assert_eq!(areas[0], areas[index]);
                assert!(
                    backings[0].iter().eq(backings[index].iter()),
                    "case {case}, sample {sample}, mode {index}"
                );
            }
        }
    }
}
