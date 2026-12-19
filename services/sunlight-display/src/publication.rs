use super::*;
use sunlight_ui::damage::DamageRegion;

pub(super) fn decode(win: &Window, msg: &IpcMsg) -> Option<DamageRegion> {
    if win.owner_pid != msg.badge
        || win.id != msg.words[0]
        || win.surface_generation != msg.words[1]
        || win.config.window_type == WindowType::Desktop
        || msg.cap_count != 0
        || !matches!(msg.word_count, 2..=4)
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
    if msg.word_count == 2 {
        return Some(DamageRegion::full());
    }
    if !win.damage_initialized {
        return None;
    }
    let mut region = DamageRegion::default();
    for &packed in &msg.words[2..msg.word_count as usize] {
        let rect = Rect::new(
            packed as u16 as i32,
            (packed >> 16) as u16 as i32,
            (packed >> 32) as u16 as u32,
            (packed >> 48) as u32,
        );
        if rect.w == 0
            || rect.h == 0
            || u32::try_from(rect.x).ok()?.checked_add(rect.w)? > layout.width
            || u32::try_from(rect.y).ok()?.checked_add(rect.h)? > layout.height
        {
            return None;
        }
        region.insert(rect);
    }
    Some(region)
}

pub(super) fn mark(state: &mut CompositorState, index: usize, region: DamageRegion) -> bool {
    let win = &state.windows[index];
    if region.is_full() || state.lock_generation != 0 {
        return mark_surface_commit(state, index, false);
    }
    if !is_window_visible(state, win) || (win.rolled_up && win.config.state == WindowState::Normal)
    {
        return !state.dirty.is_empty();
    }
    let content = window_content_rect(state, win);
    if (content.w, content.h) != (win.surface_width_pixels, win.surface_height_rows) {
        mark_dirty_full(state);
        return true;
    }
    for rect in region.rects() {
        let (Some(left), Some(top)) =
            (content.x.checked_add(rect.x), content.y.checked_add(rect.y))
        else {
            mark_dirty_full(state);
            return true;
        };
        mark_dirty_rect(state, Rect::new(left, top, rect.w, rect.h));
    }
    !state.dirty.is_empty()
}
