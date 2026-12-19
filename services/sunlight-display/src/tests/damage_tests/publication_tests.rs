use super::*;
use sunlight_ui::damage::DamageRegion;

fn request(win: &Window, damage: DamageRegion) -> IpcMsg {
    let mut msg = damage.publication(win.id, win.surface_generation).unwrap();
    msg.badge = win.owner_pid;
    msg
}

#[test]
fn publication_boundaries() {
    let mut pixels = vec![0; 180 * 120];
    let mut win = client(2, Rect::new(0, 0, 180, 120), &mut pixels);
    let mut damage = DamageRegion::default();
    damage.insert(Rect::new(179, 119, 1, 1));
    let msg = request(&win, damage);
    assert!(publication::decode(&win, &msg).is_none());
    assert!(
        publication::decode(&win, &request(&win, DamageRegion::full()))
            .unwrap()
            .is_full()
    );
    win.damage_initialized = true;
    assert!(publication::decode(&win, &msg).is_some());
    for (field, value) in [
        (0, 3),
        (1, 0),
        (2, u64::MAX),
        (3, u64::MAX),
        (3, 0),
        (3, 2 | (1 << 32)),
    ] {
        assert!(publication::decode(&win, &msg.word(field, value)).is_none());
    }
    let mut invalid = msg;
    invalid.word_count = 9;
    assert!(publication::decode(&win, &invalid).is_none());
    invalid = msg;
    invalid.badge ^= 1;
    assert!(publication::decode(&win, &invalid).is_none());
}

#[test]
fn three_way_publications() {
    let mut surfaces = [vec![0xff123456; 180 * 120], vec![0xff987654; 180 * 120]];
    let mut fronts = [vec![GUARD; 336 * 250], vec![GUARD; 336 * 250]];
    let mut reference_pixels = fronts[0].clone();
    let mut states = fronts.each_mut().map(|front| {
        let mut state = test_state(vec![
            client(2, Rect::new(12, 40, 180, 120), &mut surfaces[0]),
            client(3, Rect::new(80, 60, 180, 120), &mut surfaces[1]),
        ]);
        attach(&mut state, 330, 250, 336, front);
        mark_dirty_full(&mut state);
        redraw_scene(&mut state);
        state
    });
    let mut seed = 173u32;
    for step in 0..4000 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let phase = step % 32;
        let index = if phase >= 22 {
            0
        } else {
            (seed >> 31) as usize
        };
        let mut damage = DamageRegion::default();
        let width = states[0].windows[index].width;
        for offset in 0..match phase {
            4 => 4,
            5 => 3,
            _ => 1,
        } {
            let column = (seed % 30 + offset * 40) as usize;
            let row = ((seed >> 8) % 120) as usize;
            surfaces[index][row * width as usize + column] ^= 0x00112233;
            damage.insert(Rect::new(column as i32, row as i32, 1, 1));
            if phase == 3 {
                damage.insert(Rect::new(column as i32, row as i32, 4, 1));
            }
        }
        if phase == 4 {
            assert!(damage.is_full());
        }
        let before = fronts[1].clone();
        for (arm, state) in states.iter_mut().enumerate() {
            if arm == 0 {
                mark_surface_commit(state, index, false);
            } else {
                let win = &mut state.windows[index];
                let mut msg = request(win, damage);
                if phase == 8 {
                    msg.words[1] ^= 1;
                }
                let region = publication::decode(win, &msg).unwrap_or_else(|| {
                    assert!(!win.damage_initialized || phase == 8);
                    publication::decode(win, &request(win, DamageRegion::full())).unwrap()
                });
                win.damage_initialized = true;
                publication::mark(state, index, region);
            }
            match phase {
                10 | 18 | 22 | 25 | 28 => {
                    let old = window_scene_bounds(state, &state.windows[1]);
                    let win = &mut state.windows[1];
                    match phase {
                        10 | 18 => win.x = if phase == 10 { 250 } else { 12 },
                        22 => win.config.state = WindowState::Minimized,
                        25 => win.config.state = WindowState::Normal,
                        _ => {
                            win.surface_generation += 1;
                            win.damage_initialized = false;
                            win.width = if win.width == 180 { 168 } else { 180 };
                            win.surface_width_pixels = win.width;
                            win.surface_stride_bytes = win.width as usize * 4;
                        }
                    }
                    let new = window_scene_bounds(state, &state.windows[1]);
                    mark_decoration_transition_damage(state, Some(old), Some(new));
                    if matches!(phase, 22 | 25) {
                        mark_dirty_full(state);
                    }
                }
                29 => {
                    state.windows.pop();
                    mark_dirty_full(state);
                }
                30 => {
                    state.windows.push(client(
                        100 + step as u64,
                        Rect::new(80, 60, 180, 120),
                        &mut surfaces[1],
                    ));
                    mark_dirty_full(state);
                }
                _ => {}
            }
            if !matches!(phase, 1 | 2 | 9 | 27) && !state.dirty.is_empty() {
                redraw_scene(state);
            }
        }
        if matches!(phase, 1 | 2 | 9 | 27) {
            continue;
        }
        compare_desktop(&mut states[0], &fronts[0], &mut reference_pixels, step);
        compare_desktop(&mut states[1], &fronts[1], &mut reference_pixels, step);
        assert!(fronts[0] == fronts[1], "step {step}");
        if phase == 7 {
            let origin = window_content_rect(&states[1], &states[1].windows[index]);
            let changed = (origin.y as usize + ((seed >> 8) % 120) as usize) * 336
                + origin.x as usize
                + (seed % 30) as usize;
            assert!(before
                .iter()
                .zip(&fronts[1])
                .enumerate()
                .all(|(position, (old, new))| old == new || position == changed));
        }
    }
}
