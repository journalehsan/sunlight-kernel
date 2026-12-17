#![no_std]
use sunlight_ipc::{gpu_comp::*, IpcMsg};
pub type Owner = (u64, u64);
#[derive(Clone, Copy, PartialEq, Eq)]
struct DrawKey {
    epoch: u64,
    owner: Owner,
    handle: u64,
    sequence: u64,
    binding: u64,
}
use sunlight_ipc::gpu_3d::cube::{self, FrameStep, Layout};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Receive {
    Idle,
    Try,
    PendingTimeout,
}

#[derive(Default)]
pub struct WaitPolicy {
    misses: u32,
}

pub const ADVANCE_BUDGET: usize = 4;
const PENDING_CHECK_BUDGET: u32 = 128;

impl WaitPolicy {
    pub fn after_advance(&mut self, active: bool, last: FrameStep, steps: usize) -> Receive {
        if !active {
            self.misses = 0;
            return Receive::Idle;
        }
        if last != FrameStep::Pending {
            self.misses = 0;
            return Receive::Try;
        }
        if steps > 1 {
            self.misses = 0;
        }
        self.misses += 1;
        if self.misses == PENDING_CHECK_BUDGET {
            self.misses = 0;
            Receive::PendingTimeout
        } else {
            Receive::Try
        }
    }
}

pub fn advance_burst(mut step: impl FnMut() -> FrameStep) -> (FrameStep, usize) {
    for count in 1..=ADVANCE_BUDGET {
        let state = step();
        if state != FrameStep::Submitted {
            return (state, count);
        }
    }
    (FrameStep::Submitted, ADVANCE_BUDGET)
}
struct Transaction {
    key: DrawKey,
    id: u64,
    waiter: Option<u64>,
}
struct Frame(*mut u8, sunlight_ipc::CapabilityToken, Layout);
impl Drop for Frame {
    fn drop(&mut self) {
        #[cfg(not(test))]
        let _ = sunlight_ipc::shm_free(self.1);
    }
}
struct Surface {
    owner: Owner,
    handle: u64,
    dimensions: u64,
    sequence: u64,
    state: State,
    frame: Option<Frame>,
}
pub struct Service {
    epoch: u64,
    next: u64,
    slots: [Option<Surface>; 32],
    transaction: Option<Transaction>,
    serial: u64,
}
fn dimensions(value: u64) -> Result<u64, Fault> {
    if (1..=8192).contains(&(value >> 32)) && (1..=8192).contains(&(value as u32)) {
        Ok(value)
    } else {
        Err(Fault::Malformed)
    }
}
impl Service {
    #[cfg(feature = "gpu-comp-test")]
    pub fn occupancy(&self) -> (usize, usize, usize) {
        let mut free = self.slots.len();
        let mut bound = 0;
        let mut busy = 0;
        for surface in self.slots.iter().flatten() {
            free -= 1;
            bound += usize::from(surface.frame.is_some());
            busy += usize::from(matches!(surface.state, State::Submitted | State::InFlight));
        }
        (free, bound, busy)
    }

    pub fn new(epoch: u64) -> Self {
        assert_ne!(epoch, 0);
        Self {
            epoch,
            next: 0,
            transaction: None,
            serial: 0,
            slots: [const { None }; 32],
        }
    }
    pub fn reap(&mut self, mut alive: impl FnMut(Owner) -> bool) {
        for slot in &mut self.slots {
            if slot.as_ref().is_some_and(|surface| !alive(surface.owner)) {
                *slot = None;
            }
        }
    }
    pub fn dispatch(&mut self, msg: IpcMsg, incarnation: u64) -> IpcMsg {
        self.execute(msg, (msg.badge, incarnation))
            .unwrap_or_else(|fault| request(ERROR, self.epoch, 0, fault as u64))
    }
    fn execute(&mut self, msg: IpcMsg, owner: Owner) -> Result<IpcMsg, Fault> {
        use State::*;
        if owner.0 == 0 || owner.1 == 0 {
            return Err(Fault::Denied);
        }
        if msg.word_count != 4 || msg.cap_count != 0 {
            return Err(Fault::Malformed);
        }
        let [version, epoch, handle, arg, ..] = msg.words;
        if version != VERSION {
            return Err(Fault::Version);
        }
        if msg.label == HELLO && (epoch, handle, arg) == (0, 0, 0) {
            return Ok(request(REPLY, self.epoch, 0, 0));
        }
        if epoch != self.epoch {
            return Err(Fault::Stale);
        }
        match msg.label {
            CREATE => {
                let dimensions = dimensions(arg)?;
                if handle != 0 {
                    return Err(Fault::Malformed);
                }
                if self
                    .slots
                    .iter()
                    .flatten()
                    .filter(|surface| surface.owner == owner)
                    .count()
                    >= 8
                {
                    return Err(Fault::Limit);
                }
                let slot = self
                    .slots
                    .iter_mut()
                    .find(|slot| slot.is_none())
                    .ok_or(Fault::Limit)?;
                self.next = self.next.checked_add(1).ok_or(Fault::Limit)?;
                *slot = Some(Surface {
                    owner,
                    handle: self.next,
                    dimensions,
                    sequence: 0,
                    state: Created,
                    frame: None,
                });
                return Ok(request(REPLY, epoch, self.next, Created as u64));
            }
            DISCONNECT if handle == 0 && arg == 0 => {
                self.reap(|peer| peer != owner);
                return Ok(request(REPLY, epoch, 0, 0));
            }
            DESTROY | RESIZE | QUERY | SUBMIT | POLL | CANCEL | RENDER | BIND_CUBE | ACQUIRE => {}
            _ => return Err(Fault::Unsupported),
        }
        let slot = self
            .slots
            .iter_mut()
            .find(|slot| {
                slot.as_ref()
                    .is_some_and(|surface| surface.handle == handle)
            })
            .ok_or(Fault::Stale)?;
        let surface = slot.as_mut().ok_or(Fault::Stale)?;
        if surface.owner != owner {
            return Err(Fault::Denied);
        }
        let busy = matches!(surface.state, Submitted | InFlight);
        match msg.label {
            BIND_CUBE => {
                if arg != XRGB8888 {
                    return Err(Fault::Unsupported);
                }
                if surface.state != Ready || surface.frame.is_some() {
                    return Err(Fault::Transition);
                }
                let layout = Layout::unpack(surface.dimensions).ok_or(Fault::Unsupported)?;
                let (ptr, token) =
                    sunlight_ipc::shm_create(layout.bytes, 0).map_err(|_| Fault::Limit)?;
                surface.frame = Some(Frame(ptr, token, layout));
                return Ok(request(REPLY, epoch, handle, token.0));
            }
            RENDER if self.transaction.is_some() || self.serial == u64::MAX => {
                return Err(Fault::Busy)
            }
            RENDER if surface.frame.is_some() && !busy => {
                if arg <= surface.sequence {
                    return Err(Fault::Sequence);
                }
                surface.sequence = arg;
                surface.state = Submitted;
            }
            ACQUIRE
                if surface.frame.is_some()
                    && surface.state == Completed
                    && surface.sequence == arg =>
            {
                return Ok(request(FRAME_READY, epoch, handle, arg))
            }
            SUBMIT | POLL if surface.frame.is_some() => return Err(Fault::Transition),
            CANCEL if surface.frame.is_some() && arg != 0 && surface.sequence == arg => {
                surface.state = Cancelled
            }
            DESTROY if arg == 0 => {
                *slot = None;
                return Ok(request(REPLY, epoch, handle, Destroyed as u64));
            }
            QUERY if arg == 0 => {
                if surface.state == Created {
                    surface.state = Ready
                }
            }
            QUERY if arg == 1 => return Ok(request(REPLY, epoch, handle, surface.dimensions)),
            RESIZE | SUBMIT if busy => return Err(Fault::Busy),
            RESIZE => {
                surface.dimensions = dimensions(arg)?;
                surface.frame = None;
                surface.state = Ready
            }
            SUBMIT => {
                if surface.state == Created {
                    return Err(Fault::Transition);
                }
                if arg <= surface.sequence {
                    return Err(Fault::Sequence);
                }
                surface.sequence = arg;
                surface.state = Submitted;
            }
            POLL | CANCEL if arg == 0 || arg != surface.sequence => return Err(Fault::Sequence),
            CANCEL if busy || surface.state == Cancelled => surface.state = Cancelled,
            POLL if surface.state == Submitted => surface.state = InFlight,
            POLL if matches!(surface.state, InFlight | Completed) => {
                surface.state = Completed;
                return Ok(request(COMPLETE, epoch, handle, arg));
            }
            CANCEL | POLL => return Err(Fault::Transition),
            _ => return Err(Fault::Malformed),
        }
        Ok(request(REPLY, epoch, handle, surface.state as u64))
    }

    fn begin_draw(&mut self, handle: u64) -> Option<(DrawKey, &Frame)> {
        let surface = self
            .slots
            .iter_mut()
            .flatten()
            .find(|surface| surface.handle == handle && surface.state == State::Submitted)?;
        let frame = surface.frame.as_ref()?;
        surface.state = State::InFlight;
        let key = DrawKey {
            epoch: self.epoch,
            owner: surface.owner,
            handle,
            sequence: surface.sequence,
            binding: (frame.1).0,
        };
        Some((key, frame))
    }

    fn finish_draw(&mut self, key: DrawKey, result: Result<(), u32>) -> bool {
        let Some(surface) = self.slots.iter_mut().flatten().find(|surface| {
            self.epoch == key.epoch
                && surface.owner == key.owner
                && surface.handle == key.handle
                && surface.sequence == key.sequence
                && surface.state == State::InFlight
                && surface
                    .frame
                    .as_ref()
                    .is_some_and(|frame| (frame.1).0 == key.binding)
        }) else {
            return false;
        };
        surface.state = match result {
            Ok(()) => State::Completed,
            Err(code) => {
                failure(format_args!(
                    "[GPU-COMP] draw failed epoch={} handle={} seq={} code={code}\n",
                    key.epoch, key.handle, key.sequence
                ));
                State::Cancelled
            }
        };
        true
    }

    fn live_frame(&self, key: DrawKey) -> Option<&Frame> {
        self.slots
            .iter()
            .flatten()
            .find(|surface| {
                self.epoch == key.epoch
                    && surface.owner == key.owner
                    && surface.handle == key.handle
                    && surface.sequence == key.sequence
                    && surface.state == State::InFlight
            })?
            .frame
            .as_ref()
            .filter(|frame| frame.1 .0 == key.binding)
    }
    pub fn active(&self) -> bool {
        self.transaction.is_some()
    }
    pub fn defer_acquire(
        &mut self,
        msg: &IpcMsg,
        generation: u64,
        defer: impl FnOnce() -> Option<u64>,
    ) -> bool {
        let Some(tx) = self.transaction.as_ref() else {
            return false;
        };
        let key = tx.key;
        if msg.label != ACQUIRE
            || msg.word_count != 4
            || msg.cap_count != 0
            || msg.words[..4] != [VERSION, key.epoch, key.handle, key.sequence]
            || (msg.badge, generation) != key.owner
            || tx.waiter.is_some()
            || self.live_frame(key).is_none()
        {
            return false;
        }
        let Some(token) = defer() else { return false };
        self.transaction.as_mut().unwrap().waiter = Some(token);
        true
    }
    pub fn start(&mut self, handle: u64) {
        let Some((key, frame)) = self.begin_draw(handle) else {
            return;
        };
        let matrix = unsafe { frame.0.cast::<[u32; 16]>().read() };
        let dimensions = size(frame.2.width, frame.2.height);
        self.serial += 1;
        match cube::frame_step(cube::BEGIN, self.serial, Some(&matrix), dimensions, None) {
            Ok(FrameStep::Pending | FrameStep::Submitted) => {
                self.transaction = Some(Transaction {
                    key,
                    id: self.serial,
                    waiter: None,
                })
            }
            result => {
                self.finish_draw(key, result.map(|_| ()));
            }
        }
    }
    pub fn advance(&mut self) -> (FrameStep, Option<(u64, IpcMsg)>) {
        self.advance_once(sunlight_ipc::ipc_deferred_reply_is_live, |id, frame| {
            let pixels = frame.map(|frame| unsafe {
                core::slice::from_raw_parts_mut(frame.0.cast(), frame.2.bytes / 4)
            });
            cube::frame_step(cube::ADVANCE, id, None, 0, pixels)
        })
    }
    fn advance_once(
        &mut self,
        alive: impl FnOnce(u64) -> bool,
        check: impl FnOnce(u64, Option<&Frame>) -> Result<FrameStep, u32>,
    ) -> (FrameStep, Option<(u64, IpcMsg)>) {
        let Some(mut tx) = self.transaction.take() else {
            return (FrameStep::Complete, None);
        };
        let key = tx.key;
        if tx.waiter.is_some_and(|token| !alive(token)) {
            tx.waiter = None;
            if self.live_frame(key).is_some() {
                self.dispatch(
                    IpcMsg {
                        badge: key.owner.0,
                        ..request(CANCEL, key.epoch, key.handle, key.sequence)
                    },
                    key.owner.1,
                );
            }
        }
        let frame = self.live_frame(key);
        let mut reply = None;
        if frame.is_none() {
            reply = tx
                .waiter
                .take()
                .map(|token| (token, request(ERROR, key.epoch, 0, Fault::Stale as u64)));
        }
        let result = check(tx.id, frame);
        if let Ok(state @ (FrameStep::Pending | FrameStep::Submitted)) = result {
            self.transaction = Some(tx);
            return (state, reply);
        }
        let delivered = self.finish_draw(key, result.map(|_| ())) && result.is_ok();
        if let Some(token) = tx.waiter {
            let msg = if delivered {
                request(FRAME_READY, key.epoch, key.handle, key.sequence)
            } else {
                request(ERROR, key.epoch, 0, Fault::Transition as u64)
            };
            reply = Some((token, msg));
        }
        (FrameStep::Complete, reply)
    }

    #[cfg(test)]
    fn step(
        &mut self,
        alive: impl FnOnce(u64) -> bool,
        check: impl FnOnce(u64, Option<&Frame>) -> Result<bool, u32>,
    ) -> Option<(u64, IpcMsg)> {
        self.advance_once(alive, |id, frame| {
            check(id, frame).map(|done| if done { FrameStep::Complete } else { FrameStep::Pending })
        }).1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn burst_stops_on_external_dependency_or_terminal_transition() {
        let mut steps = [FrameStep::Submitted, FrameStep::Submitted, FrameStep::Pending].into_iter();
        assert_eq!(advance_burst(|| steps.next().unwrap()), (FrameStep::Pending, 3));
        let mut steps = [FrameStep::Submitted, FrameStep::Complete].into_iter();
        assert_eq!(advance_burst(|| steps.next().unwrap()), (FrameStep::Complete, 2));
    }

    #[test]
    fn ipc_gets_a_turn_even_with_continuously_ready_gpu() {
        let mut checks = 0;
        let mut received = 0;
        for _ in 0..64 {
            let (state, count) = advance_burst(|| {
                checks += 1;
                FrameStep::Submitted
            });
            assert_eq!((state, count), (FrameStep::Submitted, ADVANCE_BUDGET));
            received += 1;
            assert_eq!(checks, received * ADVANCE_BUDGET);
        }
    }

    #[test]
    fn cumulative_pending_checks_do_not_force_a_sleep_after_submission() {
        let mut wait = WaitPolicy::default();
        for _ in 0..22 {
            for _ in 1..PENDING_CHECK_BUDGET {
                assert_eq!(wait.after_advance(true, FrameStep::Pending, 1), Receive::Try);
            }
            assert_eq!(wait.after_advance(true, FrameStep::Submitted, ADVANCE_BUDGET), Receive::Try);
        }
    }

    #[test]
    fn progress_then_pending_in_the_same_burst_resets_the_backoff() {
        let mut wait = WaitPolicy::default();
        for _ in 1..PENDING_CHECK_BUDGET {
            assert_eq!(wait.after_advance(true, FrameStep::Pending, 1), Receive::Try);
        }
        let mut steps = [FrameStep::Submitted, FrameStep::Pending].into_iter();
        let (state, count) = advance_burst(|| steps.next().unwrap());
        assert_eq!(wait.after_advance(true, state, count), Receive::Try);
        for _ in 2..PENDING_CHECK_BUDGET {
            assert_eq!(wait.after_advance(true, FrameStep::Pending, 1), Receive::Try);
        }
        assert_eq!(wait.after_advance(true, FrameStep::Pending, 1), Receive::PendingTimeout);
    }

    #[test]
    fn a_stalled_device_backs_off_and_idle_always_blocks() {
        let mut wait = WaitPolicy::default();
        for _ in 0..2 {
            for _ in 1..PENDING_CHECK_BUDGET {
                assert_eq!(wait.after_advance(true, FrameStep::Pending, 1), Receive::Try);
            }
            assert_eq!(wait.after_advance(true, FrameStep::Pending, 1), Receive::PendingTimeout);
        }
        assert_eq!(wait.after_advance(false, FrameStep::Complete, 1), Receive::Idle);
        assert_eq!(wait.after_advance(true, FrameStep::Submitted, ADVANCE_BUDGET), Receive::Try);
    }
    fn send(service: &mut Service, op: u64, handle: u64, arg: u64) -> IpcMsg {
        let mut message = request(op, 11, handle, arg);
        message.badge = 3;
        service.dispatch(message, 7)
    }
    #[test]
    fn pending_turns_allow_queries_but_never_an_early_grant() {
        let (mut service, handle, msg) = pending();
        assert!(!service.defer_acquire(&msg, 8, || panic!()));
        assert!(service.defer_acquire(&msg, 7, || Some(50)));
        assert!(!service.defer_acquire(&msg, 7, || panic!()));
        let other = send(&mut service, CREATE, 0, size(200, 200)).words[2];
        for _ in 0..256 {
            assert!(service
                .step(
                    |token| token == 50,
                    |id, frame| {
                        assert_eq!(id, 1);
                        assert!(frame.is_some());
                        Ok(false)
                    }
                )
                .is_none());
            assert_eq!(send(&mut service, QUERY, other, 1).words[3], size(200, 200));
            assert_eq!(send(&mut service, ACQUIRE, handle, 1).label, ERROR);
            assert_eq!(
                send(&mut service, RENDER, handle, 2).words[3],
                Fault::Busy as u64
            );
        }
        let (token, reply) = service.step(|_| true, |_, _| Ok(true)).unwrap();
        assert_eq!((token, reply.label, reply.words[3]), (50, FRAME_READY, 1));
        assert!(service.step(|_| panic!(), |_, _| panic!()).is_none());
    }

    fn pending() -> (Service, u64, IpcMsg) {
        let mut service = Service::new(11);
        let handle = send(&mut service, CREATE, 0, size(320, 320)).words[2];
        service.slots[0].as_mut().unwrap().frame = Some(Frame(
            core::ptr::null_mut(),
            sunlight_ipc::CapabilityToken(42),
            Layout::new(320, 320).unwrap(),
        ));
        assert_eq!(send(&mut service, RENDER, handle, 1).label, REPLY);
        let key = service.begin_draw(handle).unwrap().0;
        service.transaction = Some(Transaction {
            key,
            id: 1,
            waiter: None,
        });
        let mut msg = request(ACQUIRE, 11, handle, 1);
        msg.badge = 3;
        (service, handle, msg)
    }

    #[test]
    fn invalidation_suppresses_copy_and_late_reply() {
        for op in [CANCEL, DESTROY, DISCONNECT, RESIZE] {
            let (mut service, handle, msg) = pending();
            assert!(service.defer_acquire(&msg, 7, || Some(51)));
            if op == RESIZE {
                assert_eq!(
                    send(&mut service, RESIZE, handle, size(200, 200)).words[3],
                    Fault::Busy as u64
                );
                send(&mut service, CANCEL, handle, 1);
            }
            let arg = match op {
                RESIZE => size(200, 200),
                CANCEL => 1,
                _ => 0,
            };
            assert_eq!(
                send(
                    &mut service,
                    op,
                    if op == DISCONNECT { 0 } else { handle },
                    arg
                )
                .label,
                REPLY
            );
            assert_eq!(
                service
                    .step(
                        |_| true,
                        |_, frame| {
                            assert!(frame.is_none());
                            Ok(false)
                        }
                    )
                    .unwrap()
                    .1
                    .label,
                ERROR
            );
            assert!(service.active());
            assert!(service
                .step(
                    |_| panic!(),
                    |_, frame| {
                        assert!(frame.is_none());
                        Ok(true)
                    }
                )
                .is_none());
            assert!(!service.active());
            assert_eq!(send(&mut service, ACQUIRE, handle, 1).label, ERROR);
        }
    }

    #[test]
    fn expired_caller_cannot_receive_late_pixels() {
        let (mut service, handle, msg) = pending();
        assert!(service.defer_acquire(&msg, 7, || Some(77)));
        assert!(service
            .step(
                |token| {
                    assert_eq!(token, 77);
                    false
                },
                |_, frame| {
                    assert!(frame.is_none());
                    Ok(true)
                }
            )
            .is_none());
        assert_eq!(send(&mut service, ACQUIRE, handle, 1).label, ERROR);
    }

    #[test]
    fn delayed_completion_requires_exact_live_binding() {
        let mut service = core::mem::ManuallyDrop::new(Service::new(11));
        let handle = send(&mut service, CREATE, 0, size(320, 320)).words[2];
        let surface = service.slots[0].as_mut().unwrap();
        surface.frame = Some(Frame(
            core::ptr::null_mut(),
            sunlight_ipc::CapabilityToken(42),
            Layout::new(320, 320).unwrap(),
        ));
        assert_eq!(send(&mut service, RENDER, handle, 1).label, REPLY);
        let first = service.begin_draw(handle).unwrap().0;
        assert_eq!(send(&mut service, CANCEL, handle, 1).label, REPLY);
        assert!(!service.finish_draw(first, Ok(())));
        assert_eq!(send(&mut service, RENDER, handle, 2).label, REPLY);
        let current = service.begin_draw(handle).unwrap().0;
        for stale in [
            first,
            DrawKey {
                epoch: 10,
                ..current
            },
            DrawKey {
                binding: 41,
                ..current
            },
            DrawKey {
                owner: (3, 6),
                ..current
            },
        ] {
            assert!(!service.finish_draw(stale, Ok(())));
        }
        assert_eq!(send(&mut service, ACQUIRE, handle, 2).label, ERROR);
        assert!(service.finish_draw(current, Ok(())));
        assert!(!service.finish_draw(current, Ok(())));
        assert_eq!(send(&mut service, ACQUIRE, handle, 2).label, FRAME_READY);
    }

    #[test]
    fn pending_draw_allows_independent_dispatch() {
        let mut service = core::mem::ManuallyDrop::new(Service::new(11));
        let handle = send(&mut service, CREATE, 0, size(320, 320)).words[2];
        let other = send(&mut service, CREATE, 0, size(480, 320)).words[2];
        service.slots[0].as_mut().unwrap().frame = Some(Frame(
            core::ptr::null_mut(),
            sunlight_ipc::CapabilityToken(42),
            Layout::new(320, 320).unwrap(),
        ));
        for sequence in 1..=128 {
            assert_eq!(send(&mut service, RENDER, handle, sequence).label, REPLY);
            let key = service.begin_draw(handle).unwrap().0;
            assert!(service.begin_draw(handle).is_none());
            assert_eq!(send(&mut service, QUERY, other, 1).words[3], size(480, 320));
            assert_eq!(
                send(&mut service, RESIZE, handle, size(480, 320)).words[3],
                Fault::Busy as u64
            );
            assert!(service.finish_draw(key, Ok(())));
            assert_eq!(
                send(&mut service, ACQUIRE, handle, sequence).label,
                FRAME_READY
            );
        }
    }

    #[test]
    fn acquire_requires_own_completed_sequence() {
        let mut service = core::mem::ManuallyDrop::new(Service::new(11));
        let first = send(&mut service, CREATE, 0, size(320, 320)).words[2];
        let second = send(&mut service, CREATE, 0, size(320, 320)).words[2];
        for surface in service.slots.iter_mut().flatten() {
            surface.frame = Some(Frame(
                core::ptr::null_mut(),
                sunlight_ipc::CapabilityToken(0),
                Layout::new(320, 320).unwrap(),
            ));
            surface.sequence = 7;
            surface.state = State::Completed;
        }
        for state in [State::Submitted, State::InFlight] {
            service.slots[0].as_mut().unwrap().state = state;
            assert_eq!(send(&mut service, ACQUIRE, first, 7).label, ERROR);
            assert_eq!(send(&mut service, ACQUIRE, second, 7).label, FRAME_READY);
            assert_eq!(
                send(&mut service, RESIZE, first, size(480, 320)).words[3],
                Fault::Busy as u64
            );
        }
        assert_eq!(send(&mut service, CANCEL, first, 7).label, REPLY);
        assert_eq!(send(&mut service, ACQUIRE, first, 7).label, ERROR);
        assert_eq!(send(&mut service, ACQUIRE, second, 6).label, ERROR);
        let mut stale = request(ACQUIRE, 10, second, 7);
        stale.badge = 3;
        assert_eq!(service.dispatch(stale, 7).label, ERROR);
    }
    #[test]
    fn surface_limit_recovers_after_owner_disconnect() {
        let mut service = Service::new(11);
        for _ in 0..8 {
            assert_eq!(send(&mut service, CREATE, 0, size(320, 320)).label, REPLY);
        }
        assert_eq!(send(&mut service, CREATE, 0, size(320, 320)).label, ERROR);
        assert_eq!(send(&mut service, DISCONNECT, 0, 0).label, REPLY);
        assert_eq!(send(&mut service, CREATE, 0, size(320, 320)).label, REPLY);
    }
    #[test]
    fn busy_resize_cancel_and_disconnect() {
        let mut service = Service::new(11);
        let handle = send(&mut service, CREATE, 0, size(320, 320)).words[2];
        send(&mut service, QUERY, handle, 0);
        send(&mut service, SUBMIT, handle, 1);
        assert_eq!(
            send(&mut service, RESIZE, handle, size(480, 320)).words[3],
            Fault::Busy as u64
        );
        assert_eq!(
            send(&mut service, CANCEL, handle, 1).words[3],
            State::Cancelled as u64
        );
        assert_eq!(
            send(&mut service, RESIZE, handle, size(480, 320)).label,
            REPLY
        );
        assert_eq!(send(&mut service, SUBMIT, handle, 1).label, ERROR);
        send(&mut service, DISCONNECT, 0, 0);
        assert!(service.slots.iter().all(Option::is_none));
    }
    #[test]
    fn independent_handles_and_reused_slot() {
        let mut service = Service::new(11);
        let first = send(&mut service, CREATE, 0, size(320, 320)).words[2];
        let second = send(&mut service, CREATE, 0, size(640, 480)).words[2];
        send(&mut service, DESTROY, first, 0);
        let third = send(&mut service, CREATE, 0, size(513, 377)).words[2];
        assert_ne!(first, third);
        assert_eq!(
            send(&mut service, ACQUIRE, first, 1).words[3],
            Fault::Stale as u64
        );
        assert_eq!(
            send(&mut service, QUERY, second, 1).words[3],
            size(640, 480)
        );
        service.reap(|_| false);
        assert!(service.slots.iter().all(Option::is_none));
    }
}

#[cold]
pub fn failure(args: core::fmt::Arguments<'_>) {
    use core::fmt::Write;
    struct Line([u8; 192], usize);
    impl Write for Line {
        fn write_str(&mut self, value: &str) -> core::fmt::Result {
            let end = self.1 + value.len();
            self.0
                .get_mut(self.1..end)
                .ok_or(core::fmt::Error)?
                .copy_from_slice(value.as_bytes());
            self.1 = end;
            Ok(())
        }
    }
    let mut line = Line([0; 192], 0);
    let _ = line.write_fmt(args);
    if let Ok(text) = core::str::from_utf8(&line.0[..line.1]) {
        sunlight_ipc::debug_log(text);
    }
}
