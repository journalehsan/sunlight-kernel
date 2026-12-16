#![no_std]
use sunlight_ipc::{gpu_comp::*, IpcMsg};
pub type Owner = (u64, u64);
use sunlight_ipc::gpu_3d::cube::{draw, BYTES, SIDE};
struct Frame(*mut u8, sunlight_ipc::CapabilityToken);
impl Drop for Frame {
    fn drop(&mut self) {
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
}
fn dimensions(value: u64) -> Result<u64, Fault> {
    if (1..=8192).contains(&(value >> 32)) && (1..=8192).contains(&(value as u32)) {
        Ok(value)
    } else {
        Err(Fault::Malformed)
    }
}
impl Service {
    pub fn new(epoch: u64) -> Self {
        assert_ne!(epoch, 0);
        Self {
            epoch,
            next: 0,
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
                if arg != XRGB8888 || surface.dimensions != size(SIDE, SIDE) {
                    return Err(Fault::Unsupported);
                }
                if surface.state != Ready || surface.frame.is_some() {
                    return Err(Fault::Transition);
                }
                let (ptr, token) = sunlight_ipc::shm_create(BYTES, 0).map_err(|_| Fault::Limit)?;
                surface.frame = Some(Frame(ptr, token));
                return Ok(request(REPLY, epoch, handle, token.0));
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

    pub fn render(&mut self, handle: u64) {
        let Some(surface) = self
            .slots
            .iter_mut()
            .flatten()
            .find(|surface| surface.handle == handle && surface.state == State::Submitted)
        else {
            return;
        };
        let Some(frame) = &surface.frame else { return };
        surface.state = State::InFlight;
        let matrix = unsafe { frame.0.cast::<[u32; 16]>().read() };
        let pixels = unsafe { core::slice::from_raw_parts_mut(frame.0.cast(), BYTES / 4) };
        surface.state = if draw(&matrix, pixels).is_ok() {
            State::Completed
        } else {
            State::Cancelled
        };
    }
}
