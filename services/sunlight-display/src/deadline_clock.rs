//! Single-window diagnostic readiness subscription. Only the owner may enroll a relay.
use super::*;

pub const REGISTER: u64 = 0x485206b0;
pub const WAIT: u64 = REGISTER + 1;

#[derive(PartialEq)]
struct Snapshot {
    pointer: Option<(u16, u16)>,
    captured: bool,
    focused: bool,
    visible: bool,
    geometry: (u32, u32, u32, u32),
}

pub struct Subscription {
    window: u64,
    relay: u64,
    baseline: Option<Snapshot>,
    waiter: Option<u64>,
    armed: bool,
}

impl Subscription {
    pub fn register(state: &CompositorState, msg: &IpcMsg) -> Option<Self> {
        state
            .windows
            .iter()
            .find(|w| w.id == msg.words[0] && w.owner_pid == msg.badge)?;
        Some(Self {
            window: msg.words[0],
            relay: msg.words[1],
            baseline: None,
            waiter: None,
            armed: true,
        })
    }

    pub fn wait(&mut self, msg: &IpcMsg) -> bool {
        if msg.badge != self.relay || self.waiter.is_some() {
            return false;
        }
        self.waiter = sunlight_ipc::ipc_defer_reply().ok();
        self.waiter.is_some()
    }

    fn snapshot(&self, state: &CompositorState, win: &Window) -> Snapshot {
        let eligible = state.lock_generation == 0 || state.lock_presenter_window == win.id;
        let captured = eligible && state.client_pointer_capture == Some(win.id);
        let owned = captured
            || (eligible
                && topmost_window_id_at(state, state.mouse_x.into(), state.mouse_y.into())
                    == Some(win.id));
        Snapshot {
            pointer: owned.then_some((state.mouse_x, state.mouse_y)),
            captured,
            focused: focused_window_id(state) == Some(win.id),
            visible: is_window_visible(state, win) && !win.rolled_up && eligible,
            geometry: (win.x, win.y, win.width, win.height),
        }
    }

    pub fn polled(&mut self, state: &CompositorState, index: usize) {
        let win = &state.windows[index];
        if win.id == self.window {
            self.armed = true;
        }
    }

    pub fn service(&mut self, state: &CompositorState) -> bool {
        let win = state.windows.iter().find(|w| w.id == self.window);
        let Some(token) = self.waiter else {
            return win.is_some();
        };
        let mut visible = false;
        if let Some(win) = win {
            let snapshot = self.snapshot(state, win);
            visible = snapshot.visible;
            let queued = win.pending_keys.len != 0
                || !win.pending_pointer_buttons.events.is_empty()
                || !win.pending_pointer_wheels.events.is_empty()
                || win.close_requested;
            if !self.armed || (!queued && self.baseline.as_ref() == Some(&snapshot)) {
                return true;
            }
            self.baseline = Some(snapshot);
        }
        let reply = IpcMsg::with_label(WAIT)
            .word(0, win.is_some() as u64)
            .word(1, visible as u64);
        self.waiter = None;
        self.armed = false;
        sunlight_ipc::ipc_complete_deferred_reply(token, reply).is_ok() && win.is_some()
    }
}
