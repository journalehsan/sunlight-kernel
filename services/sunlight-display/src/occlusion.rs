//! Per-damage visibility plan. Only destination-independent writes may subtract
//! coverage. The painter applies the plan in its original back-to-front order.

use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Mode {
    Damage,
    Forced,
    Adaptive,
}

impl Mode {
    const fn configured(value: Option<&str>) -> Self {
        match value {
            Some(value) if matches!(value.as_bytes(), b"1" | b"forced") => Self::Forced,
            Some(value) if matches!(value.as_bytes(), b"adaptive") => Self::Adaptive,
            _ => Self::Damage,
        }
    }
}

pub(super) const MODE: Mode = Mode::configured(option_env!("SUNLIGHT_DISPLAY_OCCLUSION"));
const MAX_LAYERS: usize = 32;
const MAX_REGIONS: usize = 16;
const MAX_DRAWS: usize = 96;
const EMPTY: Rect = Rect::new(0, 0, 0, 0);
const BACKGROUND: usize = usize::MAX;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Fallback {
    UnsupportedScene,
    InvalidGeometry,
    LayerLimit,
    FragmentLimit,
    DrawLimit,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Decision {
    Attempt,
    TooFewLayers,
    NoOverlap,
    UnprovenOpacity,
}

struct Layer {
    index: usize,
    bounds: Rect,
    no_chrome: bool,
    opaque: Option<Option<Rect>>,
}

impl Layer {
    fn inspect(state: &CompositorState, index: usize, win: &Window, clip: Rect)
        -> Result<Option<Self>, Fallback>
    {
        #[cfg(feature = "display-latency")]
        let _traversal = latency::stage(latency::Stage::Layers);
        let no_chrome = win.config.state == WindowState::Fullscreen
            || win.config.border == BorderStyle::None;
        if win.x > (i32::MAX / 2) as u32
            || win.y > (i32::MAX / 2) as u32
            || win.width > surface::MAX_SURFACE_DIM
            || win.height > surface::MAX_SURFACE_DIM
        {
            return Err(Fallback::InvalidGeometry);
        }
        let bounds = if no_chrome {
            window_content_rect(state, win)
        } else {
            window_scene_bounds(state, win)
        };
        Ok(bounds.intersect(clip).map(|bounds| Self { index, bounds, no_chrome, opaque: None }))
    }
}

struct Regions {
    rects: [Rect; MAX_REGIONS],
    len: usize,
}

impl Regions {
    fn new(rect: Rect) -> Self {
        let mut rects = [EMPTY; MAX_REGIONS];
        rects[0] = rect;
        Self { rects, len: 1 }
    }

    fn as_slice(&self) -> &[Rect] {
        &self.rects[..self.len]
    }

    fn subtract(&mut self, opaque: Rect) -> Result<(), Fallback> {
        let mut next = Self {
            rects: [EMPTY; MAX_REGIONS],
            len: 0,
        };
        for &rect in self.as_slice() {
            let hit = {
                #[cfg(feature = "display-latency")]
                let _intersection = latency::stage(latency::Stage::Intersection);
                rect.intersect(opaque)
            };
            if let Some(hit) = hit {
                #[cfg(feature = "display-latency")]
                let partition = latency::stage(latency::Stage::Subtraction);
                let pieces = [
                    Rect::new(rect.x, rect.y, rect.w, (hit.y - rect.y) as u32),
                    Rect::new(
                        rect.x,
                        hit.bottom(),
                        rect.w,
                        (rect.bottom() - hit.bottom()) as u32,
                    ),
                    Rect::new(rect.x, hit.y, (hit.x - rect.x) as u32, hit.h),
                    Rect::new(
                        hit.right(),
                        hit.y,
                        (rect.right() - hit.right()) as u32,
                        hit.h,
                    ),
                ];
                #[cfg(feature = "display-latency")]
                drop(partition);
                #[cfg(feature = "display-latency")]
                let _fragments = latency::stage(latency::Stage::Fragmentation);
                for piece in pieces {
                    next.push(piece)?;
                }
            } else {
                next.push(rect)?;
            }
        }
        *self = next;
        Ok(())
    }

    fn push(&mut self, rect: Rect) -> Result<(), Fallback> {
        if rect.w != 0 && rect.h != 0 {
            *self
                .rects
                .get_mut(self.len)
                .ok_or(Fallback::FragmentLimit)? = rect;
            self.len += 1;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Draw {
    index: usize,
    clip: Rect,
}

pub(super) struct Plan {
    draws: [Draw; MAX_DRAWS],
    len: usize,
    used: bool,
    #[cfg(any(test, feature = "display-latency"))]
    pub(super) stats: Stats,
}

#[cfg(any(test, feature = "display-latency"))]
#[derive(Default)]
pub(super) struct Stats {
    pub skipped: u64,
    pub clipped: u64,
    pub opaque_area: u64,
    pub max_fragments: u64,
    pub unknown_opacity: u64,
    pub unknown_buffer: u64,
    pub avoided_footprint: u64,
}

impl Plan {
    #[cfg(test)]
    pub(super) fn prepare(
        state: &CompositorState,
        clip: Rect,
        replace_background: bool,
    ) -> Result<Option<Self>, Fallback> {
        Self::prepare_using(state, clip, replace_background, Mode::Forced, &mut Decision::Attempt)
    }

    pub(super) fn prepare_using(
        state: &CompositorState,
        clip: Rect,
        replace_background: bool,
        mode: Mode,
        decision: &mut Decision,
    ) -> Result<Option<Self>, Fallback> {
        if state.lock_generation != 0
            || state.window_switch.is_some()
            || !state.notifications.is_empty()
            || state.presentation_uncertain
            || state.mode_transaction.is_some()
            || matches!(
                state.display_backend,
                backend::DisplayBackend::VmwareSvga { .. }
            )
        {
            return Err(Fallback::UnsupportedScene);
        }
        if state.windows.len() <= 1 {
            *decision = Decision::TooFewLayers;
            return Ok(None);
        }
        if state.windows.len() > MAX_LAYERS {
            return Err(Fallback::LayerLimit);
        }
        if state.fb_width > surface::MAX_SURFACE_DIM || state.fb_height > surface::MAX_SURFACE_DIM {
            return Err(Fallback::InvalidGeometry);
        }
        #[cfg(feature = "display-latency")]
        let mut visited = 0;
        let mut layers = state.windows.iter().enumerate().rev().filter_map(|(index, win)| {
            if !is_window_visible(state, win) || win.buffer.is_null() {
                return None;
            }
            #[cfg(feature = "display-latency")]
            { visited += 1; }
            Layer::inspect(state, index, win, clip).transpose()
        });
        let mut prefix = [None, None, None];
        if mode == Mode::Adaptive {
            let backdrop = |layer: &Layer| replace_background
                && state.windows[layer.index].config.window_type == WindowType::Desktop;
            let Some(mut upper) = layers.next().transpose()? else {
                *decision = Decision::TooFewLayers;
                return Ok(None);
            };
            let Some(lower) = layers.next().transpose()?.filter(|layer| !backdrop(layer)) else {
                *decision = Decision::TooFewLayers;
                return Ok(None);
            };
            let opaque = opaque_rect(state, &state.windows[upper.index], upper.no_chrome);
            upper.opaque = Some(opaque);
            if !opaque.is_some_and(|rect| rect.intersect(lower.bounds).is_some()) {
                let third = layers.next().transpose()?;
                if third.as_ref().is_none_or(backdrop) {
                    *decision = if opaque.is_none() { Decision::UnprovenOpacity } else { Decision::NoOverlap };
                    return Ok(None);
                }
                prefix[2] = third;
            }
            prefix[0] = Some(upper);
            prefix[1] = Some(lower);
        }
        let (plan, stats_regions) = Self::for_clip(
            state, clip, replace_background, prefix.into_iter().flatten().map(Ok).chain(layers),
        )?;
        #[cfg(feature = "display-latency")]
        latency::occlusion_plan(&plan.stats, visited, plan.len, stats_regions);
        #[cfg(not(feature = "display-latency"))]
        let _ = stats_regions;
        Ok(plan.used.then_some(plan))
    }

    fn for_clip(
        state: &CompositorState,
        clip: Rect,
        replace_background: bool,
        layers: impl Iterator<Item = Result<Layer, Fallback>>,
    ) -> Result<(Self, usize), Fallback> {
        let mut plan = Self {
            draws: [Draw {
                index: BACKGROUND,
                clip: EMPTY,
            }; MAX_DRAWS],
            len: 0,
            used: false,
            #[cfg(any(test, feature = "display-latency"))]
            stats: Stats {
                max_fragments: 1,
                ..Stats::default()
            },
        };
        let mut remaining = Regions::new(clip);
        for layer in layers {
            let Layer { index, bounds, no_chrome, opaque } = layer?;
            let win = &state.windows[index];
            let before = plan.len;
            let mut visible = 0;
            #[cfg(feature = "display-latency")]
            let intersection = latency::stage(latency::Stage::Intersection);
            for &region in remaining.as_slice() {
                if let Some(part) = bounds.intersect(region) {
                    visible += dirty::area(part);
                    plan.push(index, part)?;
                }
            }
            #[cfg(feature = "display-latency")]
            drop(intersection);
            if visible == dirty::area(bounds) {
                plan.len = before;
                plan.push(index, clip)?;
            } else {
                plan.used = true;
                #[cfg(any(test, feature = "display-latency"))]
                {
                    plan.stats.avoided_footprint += dirty::area(bounds) - visible;
                    if visible == 0 {
                        plan.stats.skipped += 1;
                    } else {
                        plan.stats.clipped += 1;
                    }
                }
            }

            if visible == 0 || (index == 0 && replace_background) {
                continue;
            }
            if let Some(opaque) = opaque.unwrap_or_else(|| opaque_rect(state, win, no_chrome)) {
                #[cfg(feature = "display-latency")]
                let _coverage = latency::stage(latency::Stage::Coverage);
                remaining.subtract(opaque)?;
                #[cfg(any(test, feature = "display-latency"))]
                {
                    plan.stats.max_fragments = plan.stats.max_fragments.max(remaining.len as u64);
                }
            } else {
                #[cfg(any(test, feature = "display-latency"))]
                if win.config.surface_material != SurfaceMaterial::OpaqueXrgb
                    || (win.rolled_up && win.config.state == WindowState::Normal)
                {
                    plan.stats.unknown_opacity += 1;
                } else {
                    plan.stats.unknown_buffer += 1;
                }
            }
        }
        let uncovered: u64 = remaining.as_slice().iter().copied().map(dirty::area).sum();
        #[cfg(any(test, feature = "display-latency"))]
        {
            plan.stats.opaque_area = dirty::area(clip) - uncovered;
        }
        if !replace_background {
            plan.used |= uncovered != dirty::area(clip);
            for &region in remaining.as_slice() {
                plan.push(BACKGROUND, region)?;
            }
        }
        Ok((plan, remaining.len))
    }

    fn push(&mut self, index: usize, clip: Rect) -> Result<(), Fallback> {
        *self.draws.get_mut(self.len).ok_or(Fallback::DrawLimit)? = Draw { index, clip };
        self.len += 1;
        Ok(())
    }

    pub(super) fn paint(
        &self,
        state: &CompositorState,
        pixels: &mut [u32],
        focused: Option<usize>,
    ) {
        for draw in self.draws[..self.len].iter().rev() {
            if draw.index == BACKGROUND {
                fill_scene_background(state, pixels, draw.clip);
            } else {
                composite_window_in(
                    state,
                    pixels,
                    &state.windows[draw.index],
                    focused == Some(draw.index),
                    draw.clip,
                );
            }
        }
    }
}

fn opaque_rect(state: &CompositorState, win: &Window, no_chrome: bool) -> Option<Rect> {
    #[cfg(feature = "display-latency")]
    let _opacity = latency::stage(latency::Stage::Opacity);
    if !no_chrome {
        let (x, y, width, height) = win.chrome_rect(state.fb_width, state.fb_height);
        let trim = if win.config.state == WindowState::Maximized {
            0
        } else {
            CHROME_RADIUS.min(width / 2).min(height / 2)
        };
        // Every outer chrome span in this middle band begins with a solid
        // fill, before any title, controls or client blending. Exclude both
        // rounded ends, even where some of their rows are also solid.
        return Some(Rect::new(
            x as i32,
            (y + trim) as i32,
            width,
            height - 2 * trim,
        ));
    }
    if win.config.surface_material != SurfaceMaterial::OpaqueXrgb
        || (win.rolled_up && win.config.state == WindowState::Normal)
    {
        return None;
    }
    let layout = surface::SurfaceLayout::validate(
        win.surface_width_pixels,
        win.surface_height_rows,
        win.surface_stride_bytes,
        win.surface_len_bytes,
    )
    .ok()?;
    let content = window_content_rect(state, win);
    let source = layout.readable_rect(0, 0, content.w, content.h).ok()?;
    Some(Rect::new(content.x, content.y, source.width, source.height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn randomized_visibility_matches_bitmap() {
        const WIDTH: usize = 53;
        const HEIGHT: usize = 41;
        let screen = Rect::new(0, 0, WIDTH as u32, HEIGHT as u32);
        let mut seed = 0x7421_512du32;
        let mut rand = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 12
        };
        let mut overflows = 0;
        for _ in 0..400 {
            let mut regions = Regions::new(screen);
            let mut expected = [true; WIDTH * HEIGHT];
            for _ in 0..32 {
                let opaque = Rect::new(
                    (rand() % 65) as i32 - 9,
                    (rand() % 53) as i32 - 8,
                    rand() % 29,
                    rand() % 24,
                );
                if regions.subtract(opaque).is_err() {
                    overflows += 1;
                    break;
                }
                if let Some(hit) = screen.intersect(opaque) {
                    for y in hit.y..hit.bottom() {
                        for x in hit.x..hit.right() {
                            expected[y as usize * WIDTH + x as usize] = false;
                        }
                    }
                }
                let mut actual = [false; WIDTH * HEIGHT];
                for rect in regions.as_slice() {
                    for y in rect.y..rect.bottom() {
                        for x in rect.x..rect.right() {
                            let cell = &mut actual[y as usize * WIDTH + x as usize];
                            assert!(!*cell, "repeated coverage");
                            *cell = true;
                        }
                    }
                }
                assert_eq!(actual, expected);
            }
        }
        assert!(overflows > 0);
        std::println!("visibility oracle: 400 batches, {overflows} fragment fallbacks");
    }
}
