//! Built-in demonstration. Uses normal window composition and close handling.
use super::*;
use sunlight_ipc::gpu_3d::cube::{Layout, BYTES, MAX_AXIS, SIDE};

fn transform(ms: u64, width: u32, height: u32) -> [u32; 16] {
    // One turn in 6.4 seconds. The existing quarter-wave table has 256 steps.
    let phase = (((ms % 6400) * 256 / 6400) as u32) << 24;
    let sine = |p| sunlight_audio::pcm::sine_s16(p) as f32 / 32767.;
    let s = sine(phase);
    let c = sine(phase.wrapping_add(1 << 30));
    // Model = X tilt applied after Y spin. View translates
    // the camera back five units. Symmetric perspective, near 1, far 9.
    // Negate projected Y for the top-down readback.
    let (a, b) = (0.4, 0.9165151);
    let short = width.min(height) as f32;
    let horizontal = 2.4 * short / width as f32;
    let vertical = 2.4 * short / height as f32;
    let z = [-b * s, a, b * c];
    [
        horizontal * c,
        0.,
        horizontal * s,
        0.,
        -vertical * a * s,
        -vertical * b,
        vertical * a * c,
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

use sunlight_ipc::gpu_comp as gc;
use sunlight_ipc::CapabilityToken;
struct Stream {
    layout: Layout,
    endpoint: CapabilityToken,
    epoch: u64,
    handle: u64,
    mapping: Option<(CapabilityToken, *mut u8)>,
}
#[derive(Debug, PartialEq)]
enum Failure {
    Ipc(sunlight_ipc::IpcCallError),
    Fault { epoch: u64, code: u64 },
    Label(u64),
    Words(u32),
    Version(u64),
    Epoch(u64),
    Handle(u64),
    Submitted(u64),
    Sequence(u64),
    Mapping,
}

fn checked_reply(
    result: Result<sunlight_ipc::IpcMsg, sunlight_ipc::IpcCallError>,
    label: u64,
    epoch: u64,
    handle: u64,
) -> Result<u64, Failure> {
    let reply = result.map_err(Failure::Ipc)?;
    let [version, actual_epoch, actual_handle, value, ..] = reply.words;
    if reply.word_count != 4 {
        return Err(Failure::Words(reply.word_count));
    }
    if version != gc::VERSION {
        return Err(Failure::Version(version));
    }
    if reply.label == gc::ERROR {
        return Err(Failure::Fault {
            epoch: actual_epoch,
            code: value,
        });
    }
    if reply.label != label {
        return Err(Failure::Label(reply.label));
    }
    if actual_epoch != epoch {
        return Err(Failure::Epoch(actual_epoch));
    }
    if actual_handle != handle {
        return Err(Failure::Handle(actual_handle));
    }
    Ok(value)
}

fn deliver(
    seq: u64,
    mut call: impl FnMut(u64, u64) -> Result<u64, Failure>,
) -> Result<(), (&'static str, Failure)> {
    let state = call(gc::RENDER, gc::REPLY).map_err(|err| ("RENDER", err))?;
    if state != gc::State::Submitted as u64 {
        return Err(("RENDER", Failure::Submitted(state)));
    }
    let ready = call(gc::ACQUIRE, gc::FRAME_READY).map_err(|err| ("ACQUIRE", err))?;
    if ready != seq {
        return Err(("ACQUIRE", Failure::Sequence(ready)));
    }
    Ok(())
}

const CALL_MS: u64 = 500;
impl Stream {
    fn call(&self, op: u64, arg: u64, label: u64) -> Result<u64, Failure> {
        checked_reply(
            sunlight_ipc::ipc_call_timeout(
                self.endpoint,
                gc::request(op, self.epoch, self.handle, arg),
                CALL_MS,
            ),
            label,
            self.epoch,
            self.handle,
        )
    }
    fn open(layout: Layout) -> Option<Self> {
        let endpoint = sunlight_ipc::nameserver_lookup_timeout(gc::ENDPOINT, 500)?;
        let call = |op, epoch, arg| {
            sunlight_ipc::ipc_call_timeout(endpoint, gc::request(op, epoch, 0, arg), 500)
                .ok()
                .filter(|reply| reply.label == gc::REPLY && reply.words[0] == gc::VERSION)
        };
        let epoch = call(gc::HELLO, 0, 0)?.words[1];
        let created = call(gc::CREATE, epoch, gc::size(layout.width, layout.height))?;
        if created.words[1] != epoch || created.words[2] == 0 {
            return None;
        }
        let mut stream = Self {
            layout,
            endpoint,
            epoch,
            handle: created.words[2],
            mapping: None,
        };
        stream.call(gc::QUERY, 0, gc::REPLY).ok()?;
        let token = CapabilityToken(stream.call(gc::BIND_CUBE, gc::XRGB8888, gc::REPLY).ok()?);
        let (ptr, len) = sunlight_ipc::shm_map_sized(token).ok()?;
        stream.mapping = Some((token, ptr));
        (len == layout.pages * 4096).then_some(stream)
    }
    fn frame(
        &self,
        seq: u64,
        matrix: [u32; 16],
        mut submitting: impl FnMut(u64),
    ) -> Result<*const u32, (&'static str, Failure)> {
        let (_, ptr) = self.mapping.ok_or(("staging", Failure::Mapping))?;
        unsafe { ptr.cast::<[u32; 16]>().write(matrix) };
        deliver(seq, |op, label| {
            submitting(op);
            #[cfg(feature = "gpu-comp-test")]
            if seq == 1 && op == gc::ACQUIRE {
                for sample in 0..16 {
                    let dimensions = self.call(gc::QUERY, 1, gc::REPLY)?;
                    if dimensions != gc::size(self.layout.width,self.layout.height) {
                        return Err(Failure::Mapping);
                    }
                    debug_log(&alloc::format!("[05H] query returned epoch={} handle={} seq={seq} sample={sample} ms={}\n",self.epoch,self.handle,monotonic_millis()));
                }
            }
            self.call(op, seq, label)
        })?;
        Ok(ptr.cast())
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        let destroy = self.call(gc::DESTROY, 0, gc::REPLY);
        let release = self
            .mapping
            .take()
            .map(|(token, _)| sunlight_ipc::shm_free(token));
        if destroy != Ok(gc::State::Destroyed as u64) || matches!(release, Some(Err(_))) {
            debug_log(&alloc::format!(
                "[CUBE] cleanup epoch={} handle={} destroy={destroy:?} release={release:?}\n",
                self.epoch,
                self.handle
            ));
        }
    }
}
#[derive(Default)]
struct Stats {
    pending: Option<((u32, u32), u64)>,
    requested: u64,
    committed: u64,
    coalesced: u64,
    rejected: u64,
    stale: u64,
    submitted: u64,
    completed: u64,
    bytes: u64,
    peak: u64,
}
impl Stats {
    fn observe(&mut self, committed: (u32, u32), size: (u32, u32), now: u64) {
        if size == self.pending.map_or(committed, |p| p.0) {
            return;
        }
        self.requested += 1;
        if self.pending.is_some() {
            self.coalesced += 1;
        }
        self.pending = (size != committed).then_some((size, now));
    }
}
pub(super) struct Demo {
    stream: Stream,
    id: u64,
    start: u64,
    next: u64,
    rendered: u64,
    presented: u64,
    draw_ms: u64,
    stats: Stats,

    reconnect: bool,
    #[cfg(feature = "gpu-comp-test")]
    probe: u8,
}

impl Demo {
    pub(super) fn toggle(slot: &mut Option<Self>, state: &mut CompositorState, next_id: &mut u64) {
        if let Some(demo) = slot.take() {
            close_window(state, demo.id, None);
            redraw_scene(state);
            demo.report();
            return;
        }
        let Some(stream) = Stream::open(Layout::new(SIDE, SIDE).unwrap()) else {
            debug_log("[GPU-COMP] bind failed");
            return;
        };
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
        win.resize_floor_width = 160;
        win.size_hints = sunlight_ipc::sgp::SizeHints {
            min: [160, 120],
            max: [MAX_AXIS as i32; 2],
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
            stream,
            id,
            start: monotonic_millis(),
            next: 0,
            rendered: 0,
            presented: 0,
            draw_ms: 0,
            stats: Stats::default(),

            reconnect: false,
            #[cfg(feature = "gpu-comp-test")]
            probe: 0,
        });
    }
    fn report(&self) {
        let stats = &self.stats;
        debug_log(&alloc::format!("[CUBE] totals id={} requested={} committed={} coalesced={} rejected={} stale={} submitted={} completed={} delivered={} bytes={} peak={}\n",self.id,stats.requested,stats.committed,stats.coalesced,stats.rejected,stats.stale,stats.submitted,stats.completed,self.rendered,stats.bytes,stats.peak));
        debug_log(&alloc::format!(
            "[CUBE] closed id={} elapsed_ms={} rendered={} draw_ms={} presented={}\n",
            self.id,
            monotonic_millis() - self.start,
            self.rendered,
            self.draw_ms,
            self.presented
        ));
    }
    #[cfg(feature = "gpu-comp-test")]
    pub(super) fn arm(&mut self, probe: u8) {
        self.probe = probe;
        debug_log(&alloc::format!("[CUBE] armed probe={probe}\n"));
    }
    fn render(&mut self, win: &mut Window, now: u64) -> Result<(), (&'static str, Failure)> {
        let old = self.stream.layout;
        let ((width, height), requested) =
            self.stats.pending.unwrap_or(((old.width, old.height), now));
        let layout = Layout::new(width, height).ok_or(("layout", Failure::Mapping))?;
        let replacement = self.stats.pending.is_some() || self.reconnect;
        let candidate = if replacement {
            Some(Stream::open(layout).ok_or(("bind", Failure::Mapping))?)
        } else {
            None
        };
        let stream = candidate.as_ref().unwrap_or(&self.stream);
        let seq = self.stats.submitted + 1;
        self.stats.submitted = seq;
        #[cfg(feature = "gpu-comp-test")]
        let timing = (seq % 4 == 0).then(frame_clock);
        #[cfg(feature = "gpu-comp-test")]
        let probe = if self.stats.pending.is_some() {
            core::mem::take(&mut self.probe)
        } else {
            0
        };
        #[cfg(feature = "gpu-comp-test")]
        if probe != 0 {
            debug_log(&alloc::format!("[CUBE] probe={probe} pending id={} gen={} epoch={} handle={} requested={width}x{height}\n",self.id,win.surface_generation,stream.epoch,stream.handle));
            if probe == 2 || probe == 4 {
                let (_, ptr) = stream.mapping.ok_or(("mapping", Failure::Mapping))?;
                unsafe {
                    ptr.cast::<[u32; 16]>()
                        .write(transform(now - self.start, width, height))
                };
                let status = stream
                    .call(gc::RENDER, seq, gc::REPLY)
                    .map_err(|err| ("RENDER", err))?;
                if status != gc::State::Submitted as u64 {
                    return Err(("RENDER", Failure::Submitted(status)));
                }
                if probe == 4 {
                    return Err(("close-test", Failure::Mapping));
                }
                let result = sunlight_ipc::ipc_call_timeout(
                    stream.endpoint,
                    gc::request(gc::DISCONNECT, stream.epoch, 0, 0),
                    CALL_MS,
                );
                checked_reply(result, gc::REPLY, stream.epoch, 0)
                    .map_err(|err| ("disconnect", err))?;
                return Err(("disconnect-test", Failure::Mapping));
            }
        }
        #[cfg(feature = "gpu-comp-test")]
        let seq = if probe == 3 { u64::MAX } else { seq };
        #[cfg(feature = "gpu-comp-test")]
        let mut acquire_ms = None;
        #[cfg(feature = "gpu-comp-test")]
        let mut acquire_cycle = 0;
        let ptr = stream.frame(seq, transform(now - self.start, width, height), |op| {
            #[cfg(feature = "gpu-comp-test")]
            if op == gc::ACQUIRE {
                acquire_ms = Some(monotonic_millis());
                if timing.is_some() {
                    acquire_cycle = frame_clock();
                }
            }
            let _ = op;
        });
        #[cfg(feature = "gpu-comp-test")]
        let reply_cycle = timing.map(|_| frame_clock());
        #[cfg(feature = "gpu-comp-test")]
        if seq == 1 || (ptr.is_err() && self.stats.rejected.is_power_of_two()) || (ptr.is_err() && self.stats.rejected == 0) {
            debug_log(&alloc::format!(
                "[ACQ05A] pid={} win={} front_gen={} candidate={} key={}/{}/{} start={} acquire={:?} end={} result={:?} retiring=false\n",
                sunlight_ipc::getpid(), self.id, win.surface_generation, replacement,
                stream.epoch, stream.handle, seq, now, acquire_ms, monotonic_millis(), ptr.as_ref().err()
            ));
        }
        let ptr = ptr?;
        self.stats.completed += 1;
        self.stats.bytes += layout.bytes as u64;
        self.stats.peak = self
            .stats
            .peak
            .max((layout.pages * 3 + if replacement { old.pages * 2 } else { 0 }) as u64 * 4096);
        if win.id != self.id
            || win.owner_pid != sunlight_ipc::getpid()
            || (
                win.surface_width_pixels,
                win.surface_height_rows,
                win.surface_stride_bytes,
                win.surface_len_bytes,
            ) != (old.width, old.height, old.stride, old.bytes)
            || win.buffer.is_null()
        {
            return Err(("ownership", Failure::Mapping));
        }
        #[cfg(feature = "gpu-comp-test")]
        if probe == 1 {
            return Err(("front-allocation-test", Failure::Mapping));
        }
        if !replace_client_surface(win, width, height) {
            return Err(("front", Failure::Mapping));
        }
        unsafe { core::ptr::copy_nonoverlapping(ptr, win.buffer, layout.bytes / 4) };
        #[cfg(feature = "gpu-comp-test")]
        if let Some(start) = timing {
            let end = frame_clock();
            debug_log(&alloc::format!(
                "[05I-FRAME] key={}/{}/{seq} win={} gen={} size={width}x{height} replacement={} tick={now} draw_tick={} start={start} acquire={acquire_cycle} reply={} end={end}\n",
                stream.epoch, stream.handle, self.id, win.surface_generation, replacement,
                monotonic_millis()-now, reply_cycle.unwrap_or_default()
            ));
        }
        if let Some(candidate) = candidate {
            self.stream = candidate;
            if self.stats.pending.take().is_some() {
                self.stats.committed += 1;
            }
            self.reconnect = false;
            if self.stats.committed <= 256 || self.stats.committed.is_power_of_two() {
                debug_log(&alloc::format!("[CUBE] commit id={} gen={} epoch={} handle={} seq={seq} old={}x{} size={width}x{height} latency_ms={} draw_ms={}\n",self.id,win.surface_generation,self.stream.epoch,self.stream.handle,old.width,old.height,monotonic_millis()-requested,monotonic_millis()-now));
            }
        }
        Ok(())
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
        let size = win.desired_client_size(state.fb_width, state.fb_height);
        if size.0 == 0 || size.1 == 0 {
            return None;
        }
        demo.stats.observe(
            (demo.stream.layout.width, demo.stream.layout.height),
            size,
            now,
        );
        if now >= demo.next {
            let damage = window_decoration_damage_bounds(state, win);
            let win = state.windows.iter_mut().find(|w| w.id == demo.id)?;
            if let Err((op, status)) = demo.render(win, now) {
                #[cfg(feature = "gpu-comp-test")]
                if op == "close-test" {
                    close_window(state, demo.id, None);
                    redraw_scene(state);
                    demo.report();
                    *slot = None;
                    return None;
                }
                demo.stats.rejected += 1;
                if matches!(
                    status,
                    Failure::Sequence(_) | Failure::Epoch(_) | Failure::Handle(_)
                ) {
                    demo.stats.stale += 1;
                }
                if demo.stats.rejected.is_power_of_two() {
                    debug_log(&alloc::format!("[CUBE] frame failed op={op} seq={} id={} epoch={} handle={} status={status:?} call_ms={CALL_MS} frame_ms={} requested={size:?}\n",demo.stats.submitted,demo.id,demo.stream.epoch,demo.stream.handle,monotonic_millis().saturating_sub(now)));
                }
                demo.reconnect = true;
                demo.next = monotonic_millis() + 250;
                return Some(250);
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

#[cfg(feature = "gpu-comp-test")]
#[inline]
fn frame_clock() -> u64 {
    unsafe {
        core::arch::asm!("lfence", options(nostack, preserves_flags));
        core::arch::x86_64::_rdtsc()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_failure_stops_before_acquire() {
        use sunlight_ipc::IpcCallError::*;
        for status in [Timeout, QueueFull, PeerClosed, Cancelled, Unknown(91)] {
            let mut calls = 0;
            let result = deliver(10, |op, label| {
                calls += 1;
                assert_eq!(op, gc::RENDER);
                checked_reply(Err(status), label, 3, 4)
            });
            assert_eq!(calls, 1);
            assert_eq!(result, Err(("RENDER", Failure::Ipc(status))));
        }
    }

    #[test]
    fn failed_acquire_does_not_replay_submitted_frame() {
        use sunlight_ipc::IpcCallError::*;
        for status in [Timeout, Cancelled, PeerClosed, QueueFull] {
            let mut calls = [gc::RENDER, gc::ACQUIRE].into_iter();
            let result = deliver(129, |op, label| {
                assert_eq!(calls.next(), Some(op));
                let reply = if op == gc::RENDER {
                    Ok(gc::request(gc::REPLY, 94, 2, gc::State::Submitted as u64))
                } else {
                    Err(status)
                };
                checked_reply(reply, label, 94, 2)
            });
            assert_eq!(calls.next(), None);
            assert_eq!(result, Err(("ACQUIRE", Failure::Ipc(status))));
        }
    }

    #[test]
    fn acquire_retains_fault_before_handle_validation() {
        let code = gc::Fault::Stale as u64;
        let result = deliver(10, |op, label| {
            let reply = if op == gc::RENDER {
                gc::request(gc::REPLY, 3, 4, gc::State::Submitted as u64)
            } else {
                gc::request(gc::ERROR, 5, 0, code)
            };
            checked_reply(Ok(reply), label, 3, 4)
        });
        assert_eq!(result, Err(("ACQUIRE", Failure::Fault { epoch: 5, code })));
    }

    #[test]
    fn only_matching_ready_completes_once() {
        for (ready, expected) in [(10, Ok(())), (9, Err(("ACQUIRE", Failure::Sequence(9))))] {
            let mut calls = alloc::vec::Vec::new();
            let result = deliver(10, |op, label| {
                calls.push((op, label));
                Ok(if op == gc::RENDER {
                    gc::State::Submitted as u64
                } else {
                    ready
                })
            });
            assert_eq!(
                calls,
                [(gc::RENDER, gc::REPLY), (gc::ACQUIRE, gc::FRAME_READY)]
            );
            assert_eq!(result, expected);
        }
    }

    #[test]
    fn latest_resize_wins_and_return_to_front_cancels() {
        let mut stats = Stats::default();
        let front = (320, 320);
        stats.observe(front, front, 1);
        assert_eq!(stats.requested, 0);
        for width in 321..=640 {
            stats.observe(front, (width, 480), width as u64);
        }
        stats.observe(front, (640, 480), 700);
        assert_eq!(stats.pending, Some(((640, 480), 640)));
        assert_eq!((stats.requested, stats.coalesced), (320, 319));
        stats.observe(front, front, 701);
        assert!(stats.pending.is_none());
        assert_eq!(stats.coalesced, 320);
    }

    #[test]
    fn rectangular_projection_preserves_pixel_scale() {
        for (width, height) in [(320, 480), (960, 540), (513, 377)] {
            let matrix = transform(0, width, height).map(f32::from_bits);
            assert!(
                (matrix[0] * width as f32 + matrix[5] * height as f32 / 0.9165151).abs() < 0.001
            );
        }
    }

    #[test]
    fn perspective_preserves_near_order_and_rotates() {
        let project = |ms, z: f32| {
            let m = transform(ms, SIDE, SIDE).map(f32::from_bits);
            let w = m[14] * z + m[15];
            ((m[2] * z + m[3]) / w, (m[10] * z + m[11]) / w)
        };
        let front = project(0, 1.0);
        let back = project(0, -1.0);
        assert!(front.1 < back.1 && front.1 > -1.0 && back.1 < 1.0);
        assert!(project(1600, 1.0).0 > 0.4);
        assert_eq!(front, project(3200, -1.0));
        assert_eq!(transform(0, SIDE, SIDE), transform(6400, SIDE, SIDE));
    }
}
