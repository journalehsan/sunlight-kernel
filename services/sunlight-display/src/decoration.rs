use super::*;

#[cfg(test)]
std::thread_local! {
    pub(super) static REFERENCE: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

const fn mask<const SIDE: usize>(radius: u32, peak: u8) -> [[u8; SIDE]; SIDE] {
    let mut table = [[0; SIDE]; SIDE];
    let mut dy = 0;
    while dy < SIDE {
        let mut dx = 0;
        while dx < SIDE {
            let distance = integer_sqrt((dx * dx + dy * dy) as u32).saturating_sub(CHROME_RADIUS);
            table[dy][dx] = solar_falloff_alpha(distance, radius, peak);
            dx += 1;
        }
        dy += 1;
    }
    table
}

const SHADOW: u32 = SOLAR_DECORATION.ambient_shadow_radius_dip;
const GLOW: u32 = SOLAR_DECORATION.active_glow_radius_dip;
const SIDE: usize = (CHROME_RADIUS + SHADOW + 1) as usize;
const SMALL: usize = (CHROME_RADIUS + GLOW + 1) as usize;
static AMBIENT: [[u8; SIDE]; SIDE] = mask(SHADOW, SOLAR_DECORATION.ambient_shadow_peak_alpha);
static FOCUS: [[u8; SMALL]; SMALL] = mask(GLOW, SOLAR_DECORATION.active_glow_peak_alpha);

#[cfg(test)]
pub(super) fn halo(
    state: &CompositorState,
    pixels: &mut [u32],
    shape: Rect,
    corner: u32,
    radius: u32,
    rgb: u32,
    peak: u8,
) {
    halo_in(state, pixels, shape, corner, radius, rgb, peak, screen_rect(state));
}

pub(super) fn halo_in(
    state: &CompositorState,
    pixels: &mut [u32],
    shape: Rect,
    corner: u32,
    radius: u32,
    rgb: u32,
    peak: u8,
    clip: Rect,
) {
    #[cfg(test)]
    if REFERENCE.get() {
        return reference_halo(state, pixels, shape, corner, radius, rgb, peak);
    }
    if shape.w == 0 || shape.h == 0 || radius == 0 || peak == 0 {
        return;
    }
    let Some(bounds) = clipped_effect_bounds(state, shape, radius, radius, radius, radius)
        .intersect(clip)
    else {
        return;
    };
    let corner = corner.min((shape.w - 1) / 2).min((shape.h - 1) / 2);
    let left = shape.x + corner as i32;
    let right = shape.right() - 1 - corner as i32;
    let top = shape.y + corner as i32;
    let bottom = shape.bottom() - 1 - corner as i32;
    let table: Option<(&[u8], usize)> = match (corner, radius, peak) {
        (CHROME_RADIUS, SHADOW, value) if value == SOLAR_DECORATION.ambient_shadow_peak_alpha => {
            Some((AMBIENT.as_flattened(), SIDE))
        }
        (CHROME_RADIUS, GLOW, value) if value == SOLAR_DECORATION.active_glow_peak_alpha => {
            Some((FOCUS.as_flattened(), SMALL))
        }
        _ => None,
    };
    #[cfg(feature = "display-latency")]
    let (mut candidates, mut blends) = (0u64, 0u64);
    for y in bounds.y..bounds.bottom() {
        let dy = y.abs_diff(y.clamp(top, bottom));
        let mut paint = |start: i32, end: i32| {
            for x in start..end {
                let dx = x.abs_diff(x.clamp(left, right));
                let alpha = if let Some((mask, stride)) = table {
                    mask[dy as usize * stride + dx as usize]
                } else {
                    solar_falloff_alpha(
                        distance_outside_rounded_rect(x, y, shape, corner),
                        radius,
                        peak,
                    )
                };
                #[cfg(feature = "display-latency")]
                {
                    candidates += 1;
                    blends += u64::from(alpha != 0);
                }
                blend_decoration_pixel(state, pixels, x, y, rgb, alpha);
            }
        };
        if dy > corner {
            paint(bounds.x, bounds.right());
        } else {
            paint(bounds.x, bounds.right().min(left));
            paint(bounds.x.max(right + 1), bounds.right());
        }
    }
    #[cfg(feature = "display-latency")]
    {
        let expanded = (u64::from(shape.w) + 2 * u64::from(radius))
            * (u64::from(shape.h) + 2 * u64::from(radius));
        latency::halo(table.is_some(), candidates, blends, expanded - u64::from(bounds.w) * u64::from(bounds.h));
    }
}

const COUNT: usize = CHROME_RADIUS as usize + 1;
static TRIM: [[u8; COUNT]; COUNT] = {
    let mut rows = [[0; COUNT]; COUNT];
    let mut radius = 1;
    while radius < COUNT {
        let mut row = 0;
        while row < radius {
            let dy = radius - 1 - row;
            let mut dx = radius - 1;
            while dx * dx + dy * dy >= radius * radius {
                dx -= 1;
            }
            rows[radius][row] = (radius - 1 - dx) as u8;
            row += 1;
        }
        radius += 1;
    }
    rows
};

fn span(rect: Rect, radius: u32, y: i32, top_only: bool) -> (i32, i32) {
    let radius = radius.min(rect.w / 2).min(rect.h / 2) as usize;
    let mut row = y - rect.y;
    if !top_only {
        row = row.min(rect.bottom() - 1 - y);
    }
    let trim = TRIM[radius][radius.min(row as usize)] as i32;
    (rect.x + trim, rect.right() - trim)
}

pub(super) fn chrome(canvas: &mut Canvas<'_>, outer: Rect, radius: u32, title: Option<Color>) {
    let inner = outer.inset(BORDER_W as i32);
    #[cfg(test)]
    if REFERENCE.get() {
        let inner_radius = radius.saturating_sub(BORDER_W);
        canvas.fill_rounded_rect(outer, radius, Color(SOLAR_DECORATION.structural_outer));
        canvas.fill_rounded_rect(inner, inner_radius, Color(WINDOW_BODY_OPAQUE));
        if let Some(color) = title {
            canvas.fill_top_rounded_rect(inner, inner_radius, color);
        }
        return draw_structural_rim(canvas, outer, radius);
    }
    let rim_inner = outer.inset(1);
    let width = canvas.width as i32;
    #[cfg(feature = "display-latency")]
    let mut stores = 0u64;
    for y in outer.y.max(0)..outer.bottom().min(canvas.height as i32) {
        let offset = y as usize * canvas.stride as usize;
        let mut fill = |left: i32, right: i32, color: u32| {
            let start = left.max(0);
            let end = right.min(width);
            if start < end {
                #[cfg(feature = "display-latency")]
                {
                    stores += (end - start) as u64;
                }
                canvas.pixels[offset + start as usize..offset + end as usize].fill(color);
            }
        };
        let (left, right) = span(outer, radius, y, false);
        fill(left, right, SOLAR_DECORATION.structural_outer);
        if y >= inner.y && y < inner.bottom() {
            let (start, end) = span(inner, radius.saturating_sub(BORDER_W), y, title.is_some());
            fill(
                start,
                end,
                title.map_or(WINDOW_BODY_OPAQUE, |color| color.0),
            );
        }
        if outer.w < 2 || outer.h < 2 {
            continue;
        }
        let rim = SOLAR_DECORATION.structural_outer | 0xff000000;
        if y >= rim_inner.y && y < rim_inner.bottom() {
            let (start, end) = span(rim_inner, radius.saturating_sub(1), y, false);
            fill(left, right.min(start), rim);
            fill(left.max(end), right, rim);
        } else {
            fill(left, right, rim);
        }
        if y == outer.y {
            let corner = radius.min(outer.w / 2).min(outer.h / 2) as i32;
            fill(
                outer.x + corner,
                outer.right() - corner,
                SOLAR_DECORATION.structural_light | 0xff000000,
            );
        }
    }
    #[cfg(feature = "display-latency")]
    {
        let visible_w = (outer.right().min(width) - outer.x.max(0)).max(0) as u64;
        let visible_h = (outer.bottom().min(canvas.height as i32) - outer.y.max(0)).max(0) as u64;
        latency::geometry(radius <= CHROME_RADIUS, stores, u64::from(outer.w) * u64::from(outer.h) - visible_w * visible_h);
    }
}
