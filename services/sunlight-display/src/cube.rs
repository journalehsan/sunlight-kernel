//! Built-in demonstration. Uses normal window composition and close handling.
use super::*;
use sunlight_ipc::gpu_3d::cube::{draw, BYTES, SIDE};

fn transform(ms: u64) -> [u32; 16] {
    // One turn in 6.4 seconds. The existing quarter-wave table has 256 steps.
    let phase = (((ms % 6400) * 256 / 6400) as u32) << 24;
    let sine = |p| sunlight_audio::pcm::sine_s16(p) as f32 / 32767.;
    let s = sine(phase);
    let c = sine(phase.wrapping_add(1 << 30));
    // Model = X tilt applied after Y spin. View translates
    // the camera back five units. Symmetric perspective, near 1, far 9.
    // Negate projected Y for the top-down readback.
    let (a, b) = (0.4, 0.9165151);
    let z = [-b * s, a, b * c];
    [
        2.4 * c,
        0.,
        2.4 * s,
        0.,
        -2.4 * a * s,
        -2.4 * b,
        2.4 * a * c,
        0.,
        -1.25 * z[0],
        -1.25 * z[1],
        -1.25 * z[2],
        4.,
        -z[0],
        -z[1],
        -z[2],
        5.,
    ]
    .map(f32::to_bits)
}

pub(super) struct Demo {
    id: u64,
    start: u64,
    next: u64,
    rendered: u64,
    presented: u64,
    draw_ms: u64,
}

impl Demo {
    pub(super) fn toggle(slot: &mut Option<Self>, state: &mut CompositorState, next_id: &mut u64) {
        if let Some(demo) = slot.take() {
            close_window(state, demo.id, None);
            redraw_scene(state);
            demo.report();
            return;
        }
        let Ok((buf, cap)) = sunlight_ipc::shm_create(BYTES, 0) else {
            return;
        };
        let id = *next_id;
        *next_id += 1;
        let mut win = basic_window(
            id,
            state.fb_width.saturating_sub(SIDE) / 2,
            state.fb_height.saturating_sub(SIDE) / 2,
            SIDE,
            SIDE,
            WindowType::Normal,
            WindowState::Normal,
            ZIndexType::Normal,
        );
        win.owner_pid = sunlight_ipc::getpid();
        win.config.pid = win.owner_pid as _;
        win.size_hints = sunlight_ipc::sgp::SizeHints {
            min: [SIDE as i32; 2],
            max: [SIDE as i32; 2],
        };
        win.workspace_id = state.active_workspace_id;
        win.shm_cap = cap;
        win.buffer = buf.cast();
        win.config.decoration = WindowDecoration::CompactClose;
        let title = b"Sunlight 3D  /  VirGL";
        win.config.title[..title.len()].copy_from_slice(title);
        let pos = state
            .windows
            .iter()
            .position(|w| w.config.z_index_type == ZIndexType::OnTop)
            .unwrap_or(state.windows.len());
        state.windows.insert(pos, win);
        mark_dirty_full(state);
        debug_log(&alloc::format!("[CUBE] open id={id}\n"));
        *slot = Some(Self {
            id,
            start: monotonic_millis(),
            next: 0,
            rendered: 0,
            presented: 0,
            draw_ms: 0,
        });
    }
    fn report(&self) {
        debug_log(&alloc::format!(
            "[CUBE] closed id={} elapsed_ms={} rendered={} draw_ms={} presented={}\n",
            self.id,
            monotonic_millis() - self.start,
            self.rendered,
            self.draw_ms,
            self.presented
        ));
    }
    pub(super) fn poll(slot: &mut Option<Self>, state: &mut CompositorState) -> Option<u64> {
        let demo = slot.as_mut()?;
        let Some(win) = state.windows.iter().find(|w| w.id == demo.id) else {
            demo.report();
            *slot = None;
            return None;
        };
        if !state.session_active
            || state.lock_generation != 0
            || !is_window_visible(state, win)
            || win.rolled_up
        {
            return None;
        }
        let now = monotonic_millis();
        if now >= demo.next {
            let damage = window_decoration_damage_bounds(state, win);
            // Only this internal window owns the mapping. Never retain a pointer across events.
            let ok = win.surface_len_bytes == BYTES
                && win.surface_width_pixels == SIDE
                && win.surface_height_rows == SIDE
                && draw(&transform(now - demo.start), unsafe {
                    core::slice::from_raw_parts_mut(win.buffer, BYTES / 4)
                })
                .is_ok();
            if !ok {
                debug_log("[CUBE] frame failed\n");
                close_window(state, demo.id, None);
                redraw_scene(state);
                demo.report();
                *slot = None;
                return None;
            }
            demo.draw_ms += monotonic_millis() - now;
            demo.rendered += 1;
            mark_dirty_rect(state, damage);
            let before = state.debug_counters.gpu_flushes;
            redraw_scene(state);
            if state.debug_counters.gpu_flushes > before {
                demo.presented += 1;
            }
            demo.next = now + 33;
        }
        Some(demo.next.saturating_sub(monotonic_millis()).max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perspective_preserves_near_order_and_rotates() {
        let project = |ms, z: f32| {
            let m = transform(ms).map(f32::from_bits);
            let w = m[14] * z + m[15];
            ((m[2] * z + m[3]) / w, (m[10] * z + m[11]) / w)
        };
        let front = project(0, 1.0);
        let back = project(0, -1.0);
        assert!(front.1 < back.1 && front.1 > -1.0 && back.1 < 1.0);
        assert!(project(1600, 1.0).0 > 0.4);
        assert_eq!(front, project(3200, -1.0));
        assert_eq!(transform(0), transform(6400));
    }
}
