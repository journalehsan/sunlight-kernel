//! Display-owned deterministic benchmark. Enabled only in dedicated images.
use super::*;
use alloc::vec;

const SIZE: (u32, u32) = (1280, 800);
const SEED: u32 = 0x04b1_2800;
const WARMUP: u32 = 8;
const FRAMES: u32 = 108;
const MODES: [occlusion::Mode; 3] = [
    occlusion::Mode::Damage,
    occlusion::Mode::Forced,
    occlusion::Mode::Adaptive,
];
const CASES: [&str; 13] = [
    "single",
    "separated",
    "cover25",
    "cover50",
    "cover75",
    "cover100",
    "alpha",
    "mixed",
    "drag",
    "resize",
    "fragments",
    "animated",
    "alpha-stack",
];

#[derive(Clone, Copy)]
struct Layer {
    rect: [u32; 4],
    alpha: u8,
    chrome: bool,
}

fn opaque(rect: [u32; 4]) -> Layer {
    Layer {
        rect,
        alpha: 255,
        chrome: false,
    }
}

fn translucent(rect: [u32; 4], alpha: u8) -> Layer {
    Layer {
        alpha,
        ..opaque(rect)
    }
}

fn layout(case: &str) -> Vec<Layer> {
    let lower = opaque([160, 140, 320, 240]);
    let cover = |offset: u32| opaque([160 + offset, 140, 320, 240]);
    match case {
        "single" => vec![Layer {
            chrome: true,
            ..lower
        }],
        "separated" => vec![lower, opaque([700, 140, 320, 240])],
        "cover25" => vec![lower, cover(240)],
        "cover50" => vec![lower, cover(160)],
        "cover75" => vec![lower, cover(80)],
        "cover100" => vec![lower, cover(0)],
        "alpha" => vec![lower, translucent([216, 170, 320, 240], 112)],
        "mixed" => vec![lower, cover(80), translucent([216, 170, 320, 240], 112)],
        "alpha-stack" => vec![
            lower,
            translucent([190, 150, 320, 240], 72),
            translucent([216, 170, 320, 240], 112),
        ],
        "drag" | "resize" => vec![
            lower,
            Layer {
                chrome: true,
                ..opaque([224, 140, 440, 350])
            },
        ],
        "fragments" => core::iter::once(lower)
            .chain((0..20).map(|index| opaque([165 + index * 12, 180, 4, 100])))
            .collect(),
        "animated" => (0..5)
            .map(|index| Layer {
                chrome: true,
                ..opaque([160 + index * 45, 140 + index * 20, 320, 240])
            })
            .collect(),
        _ => unreachable!(),
    }
}

#[derive(Clone, Copy)]
struct Identity(u64);

impl Identity {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn add(&mut self, word: u64) {
        self.0 = (self.0 ^ word).wrapping_mul(0x100_0000_01b3);
    }

    fn rect(&mut self, rect: Rect) {
        for word in [rect.x as u32, rect.y as u32, rect.w, rect.h] {
            self.add(u64::from(word));
        }
    }

    fn damage(&mut self, damage: &dirty::DirtyList) {
        self.add(u64::from(damage.full));
        self.add(u64::from(damage.overflowed));
        self.add(damage.as_slice().len() as u64);
        for &rect in damage.as_slice() {
            self.rect(rect);
        }
    }

    fn pixels(&mut self, pixels: &[u32]) {
        self.add(pixels.len() as u64);
        for &pixel in pixels {
            self.add(u64::from(pixel));
        }
    }
}

fn now() -> u64 {
    sunlight_ipc::monotonic_now_ns().expect("display replay requires the monotonic clock")
}

fn pattern(size: usize, id: u64, alpha: u8) -> Vec<u32> {
    let mut seed = SEED ^ id as u32;
    (0..size)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            u32::from(alpha) << 24 | seed >> 8
        })
        .collect()
}

fn add_layer(state: &mut CompositorState, id: u64, layer: Layer, pixels: &mut [u32]) {
    let [x, y, width, height] = layer.rect;
    let desktop = id == 1;
    let mut win = basic_window(
        id,
        x,
        y,
        width,
        height,
        if desktop {
            WindowType::Desktop
        } else {
            WindowType::Normal
        },
        if desktop {
            WindowState::Fullscreen
        } else {
            WindowState::Normal
        },
        ZIndexType::Normal,
    );
    win.buffer = pixels.as_mut_ptr();
    if !layer.chrome {
        win.config.border = BorderStyle::None;
    }
    if layer.alpha != 255 {
        win.config.surface_material = SurfaceMaterial::WindowGlassStraightArgb;
    }
    state.windows.push(win);
}

fn advance(state: &mut CompositorState, sources: &mut [Vec<u32>], case: &str, seq: u32) {
    if matches!(case, "drag" | "resize") {
        let index = state.windows.len() - 1;
        let old = window_scene_bounds(state, &state.windows[index]);
        let triangle = 32 - seq.abs_diff((seq / 64) * 64 + 32);
        let win = &mut state.windows[index];
        if case == "drag" {
            win.x = 160 + 7 * triangle;
            win.y = 140 + triangle;
        } else {
            win.width = 184 + 8 * triangle;
            win.height = 190 + 5 * triangle;
        }
        let new = window_scene_bounds(state, &state.windows[index]);
        mark_decoration_transition_damage(state, Some(old), Some(new));
    } else {
        let last = if matches!(case, "separated" | "animated") {
            sources.len()
        } else {
            2
        };
        for (index, source) in sources.iter_mut().enumerate().take(last).skip(1) {
            let offset = (seq as usize * 8191 + index * 13) % source.len();
            source[offset] ^= 0x007a_302c;
            assert!(mark_surface_commit(state, index, false));
        }
    }
}

fn scene(
    state: &CompositorState,
    sources: &[Vec<u32>],
    case_id: usize,
    seq: u32,
    submitted: &dirty::DirtyList,
) -> u64 {
    let mut id = Identity::new();
    for word in [
        SEED as u64,
        case_id as u64,
        seq as u64,
        state.fb_width as u64,
        state.fb_height as u64,
        state.fb_pitch as u64,
        state.mouse_x as u64,
        state.mouse_y as u64,
        state.windows.len() as u64,
    ] {
        id.add(word);
    }
    for (win, source) in state.windows.iter().zip(sources) {
        for word in [
            win.id,
            win.config.state as u64,
            win.config.border as u64,
            win.config.surface_material as u64,
            win.surface_stride_bytes as u64,
            win.surface_width_pixels as u64,
            win.surface_height_rows as u64,
        ] {
            id.add(word);
        }
        id.rect(window_content_rect(state, win));
        id.rect(window_scene_bounds(state, win));
        assert_eq!(win.buffer.cast_const(), source.as_ptr());
        id.pixels(source);
    }
    id.damage(submitted);
    id.0
}

fn arm(state: &mut CompositorState, case_id: usize, trial: usize, position: usize, mode_id: usize) {
    let case = CASES[case_id];
    let mode = MODES[mode_id];
    let mut layers = vec![opaque([0, 0, SIZE.0, SIZE.1])];
    layers.extend(layout(case));
    let mut sources = Vec::with_capacity(layers.len());
    for (index, layer) in layers.into_iter().enumerate() {
        let id = index as u64 + 1;
        let mut pixels = pattern((layer.rect[2] * layer.rect[3]) as usize, id, layer.alpha);
        add_layer(state, id, layer, &mut pixels);
        sources.push(pixels);
    }
    state.software_cursor = SoftwareCursorState::new();
    mark_dirty_full(state);
    let initial = compose_pending_damage_using(state, occlusion::Mode::Damage);
    present_damage(state, &initial);
    assert!(!state.presentation_uncertain);
    let mut rows = Vec::with_capacity((FRAMES - WARMUP) as usize);
    for seq in 0..FRAMES {
        advance(state, &mut sources, case, seq);
        let submitted = state.dirty;
        #[cfg(feature = "display-latency")]
        latency::witness_start();
        let start = now();
        let damage = compose_pending_damage_using(state, mode);
        let composed = now();
        present_damage(state, &damage);
        let presented = now();
        assert!(!state.presentation_uncertain);
        #[cfg(feature = "display-latency")]
        let (counters, paint, stage) = {
            let counters = latency::occlusion_witness();
            let (_, paint) = latency::witness_result();
            (counters, paint, latency::finish_replay())
        };
        if seq >= WARMUP {
            let scene = scene(state, &sources, case_id, seq, &submitted);
            let mut output = Identity::new();
            output.pixels(&state.back_buffer);
            let pixels = output.0;
            let mut effective = Identity::new();
            effective.damage(&damage);
            let row = [
                seq as u64,
                scene,
                effective.0,
                pixels,
                composed - start,
                presented - composed,
            ];
            #[cfg(feature = "display-latency")]
            let row = (
                row,
                [
                    counters[0],
                    stage[super::latency::Stage::Coverage as usize],
                    counters[16],
                    counters[17],
                    counters[12],
                    counters[1],
                    counters[20],
                    counters[21],
                    counters[22],
                    counters[23],
                    paint[25],
                    paint[29],
                    counters[14],
                    counters[15],
                    counters[13],
                    counters[11],
                ],
            );
            rows.push(row);
        }
    }
    let source_bytes: usize = sources.iter().map(|pixels| pixels.capacity() * 4).sum();
    debug_log(&alloc::format!(
        "DL04B ARM {case} {trial} {position} {mode_id} {source_bytes}\n"
    ));
    for row in rows {
        #[cfg(feature = "display-latency")]
        let (row, counters) = row;
        #[cfg(feature = "display-latency")]
        debug_log(&alloc::format!("DL04B FRAME {row:?} {counters:?}\n"));
        #[cfg(not(feature = "display-latency"))]
        debug_log(&alloc::format!("DL04B FRAME {row:?}\n"));
    }
    state.windows.clear();
}

pub(super) fn run(state: &mut CompositorState) {
    if !state.virtio_scanout_enabled
        || (state.fb_width, state.fb_height) != SIZE
        || state.fb_pitch != SIZE.0 * 4
        || state
            .windows
            .iter()
            .any(|window| window.config.window_type != WindowType::Desktop)
        || state.presentation_uncertain
        || state.lock_generation != 0
    {
        debug_log("DL04B REJECT fixture preconditions\n");
        return;
    }
    let desktop = core::mem::take(&mut state.windows);
    let dirty = core::mem::take(&mut state.dirty);
    let mouse = (state.mouse_x, state.mouse_y);
    state.mouse_x = 1260;
    state.mouse_y = 780;
    debug_log(&alloc::format!(
        "DL04B BEGIN {SEED} {} {} {} {WARMUP} {FRAMES}\n",
        SIZE.0,
        SIZE.1,
        cfg!(feature = "display-latency")
    ));
    for trial in 0..2 {
        for case_id in 0..CASES.len() {
            let order = if trial == 0 { [0, 1, 2] } else { [2, 1, 0] };
            for (position, offset) in order.into_iter().enumerate() {
                arm(
                    state,
                    case_id,
                    trial,
                    position,
                    (case_id + offset) % MODES.len(),
                );
            }
        }
    }
    (state.mouse_x, state.mouse_y) = mouse;
    state.software_cursor = SoftwareCursorState::new();
    state.windows = desktop;
    state.dirty = dirty;
    debug_log("DL04B END\n");
}
