use crate::usb_mouse::{self, StorageDevice};
use sunlight_block::usb_msc::Error;
use sunlight_ipc::usb_storage::*;
use sunlight_ipc::{
    endpoint_create, ipc_recv_timeout, ipc_reply, monotonic_millis, nameserver_register,
    EndpointId, IpcMsg,
};

const CLIENTS: usize = 4;
const RESULT_MS: u64 = 10_000;

#[derive(Clone, Copy)]
struct Grant {
    id: u64,
    device: StorageDevice,
}

struct Request {
    id: u64,
    lba: u64,
    len: usize,
    outcome: u64,
    sense: u64,
    elapsed: u64,
    expires: u64,
}

struct Slot {
    owner: Client,
    grant: Grant,
    request: Option<Request>,
    data: [u8; MAX_BYTES],
}

pub struct Server {
    endpoint: EndpointId,
    slots: [Option<Slot>; CLIENTS],
    next_id: u64,
    active: Option<usize>,
    idle_sample: Option<(u64, u64)>,
    measured_idle: bool,
}

impl Server {
    pub fn register() -> Option<Self> {
        if !usb_mouse::runtime_supported() {
            return None;
        }
        let endpoint = endpoint_create();
        if !nameserver_register(ENDPOINT, endpoint) {
            return None;
        }
        crate::debug_log("[USB-BLK] runtime endpoint ready\n");
        Some(Self {
            endpoint,
            slots: [const { None }; CLIENTS],
            next_id: 1,
            active: None,
            idle_sample: None,
            measured_idle: false,
        })
    }

    pub fn idle_wait(&mut self) {
        if !self.measured_idle {
            let now = monotonic_millis();
            match self.idle_sample {
                None => self.idle_sample = owner_cpu_sample().map(|cpu| (now, cpu)),
                Some((start, cpu)) if now.saturating_sub(start) >= 2000 => {
                    if let Some(end) = owner_cpu_sample() {
                        super::usb_mouse::storage_evidence(format_args!(
                            "[USB-BLK] idle wall_ms={} owner_cpu_ns={}",
                            now - start,
                            end.saturating_sub(cpu)
                        ));
                        self.measured_idle = true;
                    }
                }
                _ => {}
            }
        }
        self.receive(10);
    }

    pub fn receive(&mut self, timeout: u64) {
        let msg = if timeout == 0 {
            sunlight_ipc::ipc_try_recv(self.endpoint)
        } else {
            ipc_recv_timeout(self.endpoint, timeout)
        };
        if let Some(msg) = msg {
            self.idle_sample = None;
            let response = self.handle(msg);
            ipc_reply(response);
        }
    }

    fn id(&mut self) -> Option<u64> {
        let id = self.next_id;
        self.next_id = id.checked_add(1)?;
        Some(id)
    }

    fn reap(&mut self) {
        let now = monotonic_millis();
        for (index, entry) in self.slots.iter_mut().enumerate() {
            if Some(index) == self.active {
                continue;
            }
            if let Some(slot) = entry {
                if !slot.owner.is_live() {
                    *entry = None;
                } else if slot
                    .request
                    .as_ref()
                    .is_some_and(|request| now >= request.expires)
                {
                    slot.request = None;
                }
            }
        }
    }

    fn handle(&mut self, msg: IpcMsg) -> IpcMsg {
        let Some(owner) = Client::current_call() else {
            return IpcMsg::with_label(DENIED);
        };
        let expected = match msg.label {
            LIST | INFO | STATUS | CANCEL | RELEASE => 1,
            CHUNK => 2,
            READ => 3,
            _ => return IpcMsg::with_label(INVALID),
        };
        if msg.word_count != expected || msg.cap_count != 0 {
            return IpcMsg::with_label(INVALID);
        }
        let [first, second, third, ..] = msg.words;
        if self.active.is_none() {
            self.reap();
        }
        let found = self
            .slots
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|s| s.owner == owner));
        if msg.label == LIST {
            if self.active.is_some() {
                return IpcMsg::with_label(BUSY);
            }
            let Some(device) = usize::try_from(first)
                .ok()
                .and_then(usb_mouse::storage_device)
            else {
                return IpcMsg::with_label(OFFLINE);
            };
            let Some(index) = found.or_else(|| self.slots.iter().position(Option::is_none)) else {
                return IpcMsg::with_label(BUSY);
            };
            if let Some(slot) = &self.slots[index] {
                if slot.grant.device == device {
                    return geometry(slot.grant);
                }
                if slot.request.is_some() {
                    return IpcMsg::with_label(BUSY);
                }
            }
            let Some(id) = self.id() else {
                return IpcMsg::with_label(BUSY);
            };
            let grant = Grant { id, device };
            self.slots[index] = Some(Slot {
                owner,
                grant,
                request: None,
                data: [0; MAX_BYTES],
            });
            return geometry(grant);
        }
        let Some(index) = found else {
            return IpcMsg::with_label(STALE);
        };
        let slot = self.slots[index].as_mut().unwrap();
        if matches!(msg.label, INFO | READ) {
            let grant = slot.grant;
            if first != grant.id {
                return IpcMsg::with_label(STALE);
            }
            if self.active.is_none()
                && usb_mouse::storage_device(usize::from(grant.device.port)) != Some(grant.device)
            {
                return IpcMsg::with_label(OFFLINE);
            }
            if msg.label == INFO {
                return if self.active.is_some() {
                    IpcMsg::with_label(BUSY)
                } else {
                    geometry(grant)
                };
            }
            if slot.request.is_some() {
                return IpcMsg::with_label(BUSY);
            }
            let Some(len) = third
                .checked_mul(u64::from(grant.device.block_size))
                .filter(|&n| n != 0 && n <= MAX_BYTES as u64)
            else {
                return IpcMsg::with_label(INVALID);
            };
            if second
                .checked_add(third)
                .is_none_or(|end| end > grant.device.blocks)
            {
                return IpcMsg::with_label(INVALID);
            }
            let Some(id) = self.id() else {
                return IpcMsg::with_label(BUSY);
            };
            self.slots[index].as_mut().unwrap().request = Some(Request {
                id,
                lba: second,
                len: len as usize,
                outcome: PENDING,
                sense: 0,
                elapsed: 0,
                expires: monotonic_millis().saturating_add(RESULT_MS),
            });
            return IpcMsg::with_label(OK).word(0, id);
        }

        let Some(request) = slot.request.as_mut().filter(|r| r.id == first) else {
            return IpcMsg::with_label(STALE);
        };
        if matches!(msg.label, STATUS | CHUNK) && request.outcome == OK {
            if self.active.is_some() {
                return IpcMsg::with_label(PENDING);
            }
            if usb_mouse::storage_device(usize::from(slot.grant.device.port))
                != Some(slot.grant.device)
            {
                request.outcome = OFFLINE;
            }
        }
        match msg.label {
            STATUS if self.active == Some(index) => IpcMsg::with_label(PENDING),
            STATUS => IpcMsg::with_label(request.outcome)
                .word(
                    0,
                    if request.outcome == OK {
                        request.len as u64
                    } else {
                        0
                    },
                )
                .word(1, request.elapsed)
                .word(2, request.sense),
            CANCEL if request.outcome == PENDING => {
                request.outcome = CANCELLED;
                IpcMsg::with_label(OK)
            }
            CANCEL => IpcMsg::with_label(STALE),
            RELEASE if request.outcome != PENDING && self.active != Some(index) => {
                slot.request = None;
                IpcMsg::with_label(OK)
            }
            RELEASE => IpcMsg::with_label(BUSY),
            CHUNK if request.outcome == OK => {
                if second % CHUNK_BYTES as u64 != 0 || second >= request.len as u64 {
                    return IpcMsg::with_label(INVALID);
                }
                let offset = second as usize;
                let data = &slot.data[offset..offset + CHUNK_BYTES];
                let mut reply = IpcMsg::with_label(OK);
                for (idx, word) in data.chunks_exact(8).enumerate() {
                    reply = reply.word(idx, u64::from_le_bytes(word.try_into().unwrap()));
                }
                reply
            }
            CHUNK => IpcMsg::with_label(request.outcome),
            _ => IpcMsg::with_label(INVALID),
        }
    }

    pub fn run_next(&mut self) {
        let Some(index) = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| {
                let request = slot.as_ref()?.request.as_ref()?;
                (request.outcome == PENDING).then_some((request.id, index))
            })
            .min()
            .map(|(_, index)| index)
        else {
            return;
        };
        let slot = self.slots[index].as_ref().unwrap();
        if !slot.owner.is_live() || slot.request.as_ref().unwrap().expires <= monotonic_millis() {
            self.slots[index] = None;
            return;
        }
        let device = slot.grant.device;
        let request = slot.request.as_ref().unwrap();
        let (lba, len) = (request.lba, request.len);
        let mut bytes = [0; MAX_BYTES];
        let start = monotonic_millis();
        self.active = Some(index);
        let result =
            usb_mouse::storage_read(device, lba, &mut bytes[..len], &mut || self.receive(2));
        self.active = None;
        let slot = self.slots[index].as_mut().unwrap();
        if !slot.owner.is_live() {
            self.slots[index] = None;
            super::usb_mouse::storage_evidence(format_args!(
                "[USB-BLK] client exited during request; result discarded"
            ));
            return;
        }
        let request = slot.request.as_mut().unwrap();
        request.elapsed = monotonic_millis().saturating_sub(start);
        request.expires = monotonic_millis().saturating_add(RESULT_MS);
        if request.outcome == CANCELLED {
            super::usb_mouse::storage_evidence(format_args!(
                "[USB-BLK] cancelled request={} transport={result:?}",
                request.id
            ));
            return;
        }
        (request.outcome, request.sense) = match result {
            Ok(()) => {
                slot.data[..len].copy_from_slice(&bytes[..len]);
                (OK, 0)
            }
            Err(Error::Offline) => (OFFLINE, 0),
            Err(Error::Timeout) => (TIMEOUT, 0),
            Err(Error::Sense(sense)) => (
                SCSI,
                u64::from(u32::from_be_bytes([0, sense.key, sense.asc, sense.ascq])),
            ),
            Err(Error::Failed) => (SCSI, 0),
            Err(_) => (TRANSPORT, 0),
        };
    }
}

fn geometry(grant: Grant) -> IpcMsg {
    let device = grant.device;
    IpcMsg::with_label(OK)
        .word(0, grant.id)
        .word(1, u64::from(device.port) | (u64::from(device.usb_id) << 8))
        .word(2, device.blocks)
        .word(3, u64::from(device.block_size))
}
