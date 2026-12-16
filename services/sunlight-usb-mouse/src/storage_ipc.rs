use crate::usb_mouse::{self, StorageDevice};
use sunlight_block::contract::{Operation, Submission};
use sunlight_block::usb_msc::Error;
use sunlight_usb_mouse::request_outcome::Outcome;
use sunlight_ipc::usb_storage::*;
use sunlight_ipc::{block_grant as auth, CapabilityToken};
use sunlight_ipc::{
    endpoint_create, ipc_recv_timeout, ipc_reply_result, monotonic_millis, nameserver_register,
    EndpointId, IpcMsg,
};

const CLIENTS: usize = 4;
const RESULT_MS: u64 = 10_000;
const PREFLIGHT: bool = matches!(option_env!("SUNLIGHT_USB_VFS_PREFLIGHT"), Some(value) if value.as_bytes().len() == 1 && value.as_bytes()[0] == b'1');
const WRITABLE_FAT: bool = WRITABLE_FAT_PROFILE && PREFLIGHT && cfg!(feature = "usb_write_test");
pub(crate) static ACTION_EDGE: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

#[derive(Clone, Copy)]
struct Grant {
    vfs_read: bool,
    id: u64,
    device: StorageDevice,
    issuer: auth::Peer,
    endpoint: CapabilityToken,
    generation: u64,
    scope: auth::Scope,
}

fn authority_call(endpoint: CapabilityToken, op: u64, generation: u64, device: StorageDevice) -> Option<IpcMsg> {
    let scoped = matches!(op, auth::ISSUE_WRITE | auth::ISSUE_FLUSH | auth::ISSUE_ATTACHMENT_WRITE | auth::ISSUE_ATTACHMENT_FLUSH);
    let (generation, key) = if scoped {
        (u64::from(u32::try_from(device.blocks).ok()?) << 32 | u64::from(device.block_size),
         u64::from(device.usb_id) << 8 | u64::from(device.port))
    } else if op == auth::ISSUE_VFS_READ {
        (device.blocks, u64::from(device.port))
    } else { (generation, u64::from(device.port)) };
    let (connection, controller) = if scoped {
        (u64::from(u32::try_from(device.controller_generation).ok()?) << 32 |
            u64::from(u32::try_from(device.generation).ok()?), device.serial_number?)
    } else { (device.generation, device.controller_generation) };
    let message = IpcMsg::with_label(op).word(0, generation).word(1, key)
        .word(2, connection).word(3, controller);
    sunlight_ipc::ipc_call_timeout(endpoint, message, 1000).ok()
        .filter(|reply| reply.label == auth::GRANTED && reply.word_count == 4 && reply.cap_count == 0)
}

struct Request {
    id: u64,
    lba: u64,
    len: usize,
    outcome: u64,
    sense: u64,
    elapsed: u64,
    expires: u64,
    #[cfg(feature = "usb_write_test")]
    write: Option<(Outcome, Submission)>,
}

impl Request {
    fn is_write(&self) -> bool {
        #[cfg(feature = "usb_write_test")]
        { self.write.is_some() }
        #[cfg(not(feature = "usb_write_test"))]
        { false }
    }

    fn dma_pending(&self) -> bool {
        #[cfg(feature = "usb_write_test")]
        { self.write.is_some_and(|(state, _)| !state.dma_settled()) }
        #[cfg(not(feature = "usb_write_test"))]
        { false }
    }

    fn submitted(&self) -> u64 {
        #[cfg(feature = "usb_write_test")]
        { u64::from(self.write.is_some_and(|(_, submitted)| submitted == Submission::PossiblySubmitted)) }
        #[cfg(not(feature = "usb_write_test"))]
        { 0 }
    }
}

struct Slot {
    exclusive: Option<u64>,
    owner: Client,
    grant: Grant,
    request: Option<Request>,
    data: [u8; MAX_BYTES],
    #[cfg(feature = "usb_write_test")]
    staged: usize,
}

pub struct Server {
    retired_attachment: Option<(Client, Grant, u64)>,
    unclean_request: Option<Request>,
    checked_scopes: u64,
    writable_fat: bool,
    issued_scopes: [u64; 2],
    fence: sunlight_usb_mouse::lease::Fence,
    mutation_closed: bool,
    quarantined: bool,
    published: Option<(u64, u64)>,
    endpoint: EndpointId,
    slots: [Option<Slot>; CLIENTS],
    next_id: u64,
    active: Option<usize>,
    idle_sample: Option<(u64, u64)>,
    measured_idle: bool,
    authority: Option<(CapabilityToken, auth::Peer)>,
}

impl Server {
    fn compatible(&self, op: u64, owner: Client, device: StorageDevice) -> Result<(), u64> {
        use sunlight_usb_mouse::lease::Attachment;
        let caller = self.slots.iter().flatten()
            .find(|slot| slot.owner == owner && slot.grant.device == device)
            .and_then(|slot| Some((slot.grant.id, slot.exclusive?)));
        let result = self.fence.admit(op, caller, self.active.is_some(), self.mutation_closed,
            self.quarantined,
            self.slots.iter().flatten().filter(|s| s.grant.device == device).map(|s| Attachment {
                own: s.owner == owner, exclusive: s.exclusive.is_some(),
                filesystem: s.grant.vfs_read, outstanding: s.request.is_some(),
            }));
        if option_env!("SUNLIGHT_USB_VFS_FAULT_PROBES") == Some("1")
            && self.retired_attachment.is_some() && self.quarantined
            && usb_mouse::storage_device(usize::from(device.port)) == Some(device)
        {
            usb_mouse::storage_evidence(format_args!(
                "[USB-ATTACH] retired online client={:?} op={op} admission={result:?} fence={:?}",
                owner.process_identity(), self.fence.check(op, caller)
            ));
        }
        result
    }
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
            retired_attachment: None,
            unclean_request: None,
            issued_scopes: [0; 2],
            checked_scopes: 0,
            writable_fat: false,
            fence: Default::default(),
            mutation_closed: false,
            quarantined: false,
            published: None,
            endpoint,
            slots: [const { None }; CLIENTS],
            next_id: 1,
            active: None,
            idle_sample: None,
            measured_idle: false,
            authority: None,
        })
    }

    pub fn idle_wait(&mut self) {
        if auth::VFS_READ_PROFILE {
            let device = usb_mouse::storage_device(3).filter(|dev| dev.block_size == 512
                && (dev.write_protected == Some(true)
                    || (PREFLIGHT && dev.write_protected == Some(false))));
            if let Some((generation, id)) = self.published {
                if device.is_none_or(|dev| dev.generation != generation)
                    && inventory_change(generation, 0) == Some(id)
                {
                    self.published = None;
                    if self.writable_fat && self.slots.iter().flatten().any(|slot| {
                        slot.grant.vfs_read && slot.exclusive.is_some()
                            && slot.grant.device.generation == generation
                            && slot.grant.device.write_protected == Some(false)
                    }) {
                        self.quarantined = true;
                    }
                    usb_mouse::storage_evidence(format_args!("[USB-INVENTORY] removed source={id} connection={generation}"));
                }
            } else if let Some(dev) = device {
                if let Some(id) = inventory_change(dev.generation, dev.blocks) {
                    self.published = Some((dev.generation, id));
                    usb_mouse::storage_evidence(format_args!("[USB-INVENTORY] source={id} connection={} blocks={}", dev.generation, dev.blocks));
                }
            }
        }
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
            let _ = ipc_reply_result(response);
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
                if slot.request.as_ref().is_some_and(Request::dma_pending) {
                    continue;
                }
                if slot.exclusive.is_some() && slot.request.is_none()
                    && usb_mouse::storage_device(usize::from(slot.grant.device.port)) != Some(slot.grant.device)
                {
                    if self.writable_fat && slot.grant.vfs_read && slot.grant.device.write_protected == Some(false) {
                        // Retirement still authenticates this exact reservation.
                        self.quarantined = true;
                    } else {
                        slot.exclusive = None;
                    }
                }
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

    fn retire_unclean(&mut self, owner: Client, key: (u64, u64), status_only: bool) -> IpcMsg {
        if let Some((client, grant, lease)) = self.retired_attachment {
            if self.fence.unclean_receipt(key, (client, grant.id, lease), (owner, key.0, key.1)) {
                return if owner.is_live() && auth::issuer(grant.endpoint) == Some(grant.issuer) {
                    IpcMsg::with_label(OK).word(0, u64::from(self.unclean_request.as_ref().is_some_and(Request::dma_pending)))
                } else {
                    IpcMsg::with_label(DENIED)
                };
            }
        }
        if status_only {
            return IpcMsg::with_label(STALE);
        }
        let Some(index) = self.slots.iter().position(|slot| slot.as_ref().is_some_and(|slot| {
            slot.owner == owner && slot.grant.id == key.0 && slot.exclusive == Some(key.1)
        })) else { return IpcMsg::with_label(STALE) };
        let slot = self.slots[index].as_ref().unwrap();
        let grant = slot.grant;
        if !self.writable_fat || !grant.vfs_read || !self.quarantined
            || self.checked_scopes != auth::WRITE | auth::FLUSH
            || self.fence.check_unclean_retirement(key).is_err()
            || !owner.is_live() || auth::issuer(grant.endpoint) != Some(grant.issuer)
        {
            return IpcMsg::with_label(DENIED);
        }
        if self.active.is_some() || slot.request.as_ref().is_some_and(|request| request.outcome == PENDING) {
            return IpcMsg::with_label(BUSY);
        }
        #[cfg(feature = "usb_write_test")]
        let retain_dma = match slot.request.as_ref().and_then(|request| request.write) {
            Some((state, _)) => {
                let transfer_closed = self.mutation_closed
                    && usb_mouse::storage_device(usize::from(grant.device.port)) != Some(grant.device);
                match state.unclean_retirement(transfer_closed) {
                    Ok(retain_dma) => retain_dma,
                    Err(status) => return IpcMsg::with_label(status),
                }
            }
            None => false,
        };
        #[cfg(not(feature = "usb_write_test"))]
        let retain_dma = false;

        // The manager revokes the parent and both children in one transaction.
        if authority_call(grant.endpoint, auth::REVOKE_UNCLEAN_ATTACHMENT, grant.generation, grant.device).is_none() {
            usb_mouse::storage_evidence(format_args!(
                "[USB-ATTACH] unclean blocked grant={} lease={} manager revocation unconfirmed", key.0, key.1
            ));
            return IpcMsg::with_label(DENIED);
        }
        self.fence.retire_unclean(key).expect("checked unclean reservation");
        self.retired_attachment = Some((owner, grant, key.1));
        let slot = self.slots[index].take().unwrap();
        self.unclean_request = slot.request;
        usb_mouse::storage_evidence(format_args!(
            "[USB-ATTACH] unclean grant={} lease={} client={:?} controller={} connection={} fence=retained dma_retained={retain_dma}",
            key.0, key.1, owner.process_identity(), grant.device.controller_generation, grant.device.generation
        ));
        #[cfg(feature = "usb_write_test")]
        if retain_dma {
            if let Some((state, Submission::PossiblySubmitted)) =
                self.unclean_request.as_mut().and_then(|r| r.write.as_mut())
            {
                usb_mouse::terminal_shutdown(state);
            }
        }
        // First reply and duplicate status both report outstanding DMA,
        // independently of the permanent grant pin and original result.
        IpcMsg::with_label(OK).word(0, u64::from(self.unclean_request.as_ref().is_some_and(Request::dma_pending)))
    }

    fn handle(&mut self, msg: IpcMsg) -> IpcMsg {
        let Some(owner) = Client::current_call() else {
            return IpcMsg::with_label(DENIED);
        };
        let expected = match msg.label {
            ACQUIRE_EXCLUSIVE | RELEASE_EXCLUSIVE | LIST | REQUEST_WRITE | REQUEST_FLUSH | REQUEST_VFS_READ | INFO | STATUS | CANCEL | RELEASE | CAPABILITIES | FLUSH | REVOKE_GRANT => 1,
            CHUNK | BIND_VFS_ATTACHMENT | QUARANTINE_ATTACHMENT | COMPLETE_READONLY_PREFLIGHT | PREFLIGHT_WITHDRAWAL_STATUS
                | SEAL_WRITABLE_ATTACHMENT | COMPLETE_WRITABLE_ATTACHMENT | WRITABLE_WITHDRAWAL_STATUS
                | CLEAR_WRITABLE_ATTACHMENT | WRITABLE_CLEARANCE_STATUS
                | RETIRE_UNCLEAN_ATTACHMENT | UNCLEAN_WITHDRAWAL_STATUS => 2,
            READ | WRITE => 3,
            CHECK_ATTACHMENT_SCOPE => 4,
            #[cfg(feature = "usb_write_test")]
            WRITE_PAYLOAD => 4,
            _ => return IpcMsg::with_label(INVALID),
        };
        if msg.word_count != expected || msg.cap_count != 0 {
            return IpcMsg::with_label(INVALID);
        }
        let [first, second, third, ..] = msg.words;
        if matches!(msg.label, COMPLETE_READONLY_PREFLIGHT | PREFLIGHT_WITHDRAWAL_STATUS
            | COMPLETE_WRITABLE_ATTACHMENT | WRITABLE_WITHDRAWAL_STATUS
            | CLEAR_WRITABLE_ATTACHMENT | WRITABLE_CLEARANCE_STATUS) {
            let clearance = matches!(msg.label, CLEAR_WRITABLE_ATTACHMENT | WRITABLE_CLEARANCE_STATUS);
            let writable = matches!(msg.label, COMPLETE_WRITABLE_ATTACHMENT | WRITABLE_WITHDRAWAL_STATUS);
            let status_only = matches!(msg.label, PREFLIGHT_WITHDRAWAL_STATUS | WRITABLE_WITHDRAWAL_STATUS
                | WRITABLE_CLEARANCE_STATUS);
            let Some((client, grant, lease)) = self.retired_attachment else {
                usb_mouse::storage_evidence(format_args!("[USB-ATTACH] stale withdrawal grant={first} lease={second}"));
                return IpcMsg::with_label(STALE);
            };
            let live = (|| Some((owner, first, second, auth::issuer(grant.endpoint)?,
                usb_mouse::storage_device(usize::from(grant.device.port))?)))();
            let settled = !self.quarantined && !self.mutation_closed && self.active.is_none()
                && !self.slots.iter().flatten().any(|slot| slot.request.as_ref().is_some_and(Request::is_write));
            let identity = (client, grant.id, lease, grant.issuer, grant.device);
            let live = live.filter(|_| owner.is_live());
            let outcome = if clearance {
                self.fence.clear_writable((first, second), identity, live, settled, status_only)
            } else if writable {
                self.fence.withdraw_writable((first, second), identity, live, settled, status_only)
            } else {
                self.fence.withdraw((first, second), identity, live, settled, status_only)
            };
            return match outcome {
                Ok(committed) => {
                    let action = if clearance { "clear" } else { "clean" };
                    usb_mouse::storage_evidence(format_args!("[USB-ATTACH] {action} grant={first} lease={second} committed={committed}"));
                    IpcMsg::with_label(OK)
                }
                Err(status) => IpcMsg::with_label(status),
            };
        }
        if matches!(msg.label, RETIRE_UNCLEAN_ATTACHMENT | UNCLEAN_WITHDRAWAL_STATUS) {
            return self.retire_unclean(owner, (first, second), msg.label == UNCLEAN_WITHDRAWAL_STATUS);
        }
        if self.active.is_none() {
            self.reap();
        }
        let found = self
            .slots
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|s| s.owner == owner));
        if matches!(msg.label, LIST | REQUEST_WRITE | REQUEST_FLUSH | REQUEST_VFS_READ) {
            if self.active.is_some() {
                return IpcMsg::with_label(BUSY);
            }
            let Some(device) = usize::try_from(first)
                .ok()
                .and_then(usb_mouse::storage_device)
            else {
                return IpcMsg::with_label(OFFLINE);
            };
            // The read-only VFS profile normally requires a write-protected
            // medium. The preflight qualification profile may instead attach a
            // writable disposable fixture; the registered VFS still mounts it
            // read-only and any independent writable grant is checked against
            // the committed attachment lease.
            let vfs_readable = device.write_protected == Some(true)
                || (option_env!("SUNLIGHT_USB_VFS_PREFLIGHT") == Some("1")
                    && device.write_protected == Some(false));
            if msg.label == REQUEST_VFS_READ && (!auth::VFS_READ_PROFILE
                || device.port != 3 || device.block_size != 512 || !vfs_readable)
            {
                return IpcMsg::with_label(DENIED);
            }
            let Some(index) = found.or_else(|| self.slots.iter().position(Option::is_none)) else {
                return IpcMsg::with_label(BUSY);
            };
            if let Some(slot) = &self.slots[index] {
                if slot.exclusive.is_some() {
                    return IpcMsg::with_label(BUSY);
                }
                if slot.request.is_some() && (slot.grant.device != device || msg.label != LIST) {
                    return IpcMsg::with_label(BUSY);
                }
            }
            if let Err(status) = self.compatible(msg.label, owner, device) {
                return IpcMsg::with_label(status);
            }
            let Some((endpoint, issuer)) = self.authority.filter(|(ep, peer)| auth::issuer(*ep) == Some(*peer))
                .or_else(|| {
                    let ep = sunlight_ipc::nameserver_lookup_timeout("sm", 1000)?;
                    Some((ep, auth::issuer(ep)?))
                }) else { return IpcMsg::with_label(DENIED); };
            self.authority = Some((endpoint, issuer));
            let op = match msg.label { REQUEST_WRITE => auth::ISSUE_WRITE, REQUEST_FLUSH => auth::ISSUE_FLUSH,
                REQUEST_VFS_READ => auth::ISSUE_VFS_READ, _ => auth::ISSUE };
            if matches!(op, auth::ISSUE_WRITE | auth::ISSUE_FLUSH) {
                match device.write_protected {
                    Some(false) => {},
                    Some(true) => return IpcMsg::with_label(READ_ONLY),
                    None => return IpcMsg::with_label(DENIED),
                }
            }
            let Some(reply) = authority_call(endpoint, op, 0, device) else { return IpcMsg::with_label(DENIED); };
            let [generation, rights, blocks, max_bytes, ..] = reply.words;
            if let Some(slot) = &self.slots[index] {
                if slot.grant.issuer == issuer && slot.grant.generation == generation && slot.grant.device == device {
                    return geometry(slot.grant);
                }
                if slot.request.is_some() { return IpcMsg::with_label(BUSY); }
            }
            let Some(id) = self.id() else {
                return IpcMsg::with_label(BUSY);
            };
            let grant = Grant { vfs_read: msg.label == REQUEST_VFS_READ, id, device, issuer, endpoint, generation, scope: auth::Scope { rights, first: blocks >> 32, blocks: blocks & 0xffff_ffff, max_bytes } };
            self.slots[index] = Some(Slot {
                exclusive: None,
                owner,
                grant,
                request: None,
                data: [0; MAX_BYTES],
                #[cfg(feature = "usb_write_test")]
                staged: 0,
            });
            return geometry(grant);
        }
        let Some(index) = found else {
            return IpcMsg::with_label(STALE);
        };
        let current = self.slots[index].as_ref().unwrap();
        let device = current.grant.device;
        if msg.label == SEAL_WRITABLE_ATTACHMENT {
            let grant = current.grant;
            if !self.writable_fat || !grant.vfs_read || grant.id != first
                || current.exclusive != Some(second) || self.active.is_some()
                || current.request.is_some() || self.quarantined || self.mutation_closed
                || usb_mouse::storage_device(usize::from(device.port)) != Some(device)
                || auth::issuer(grant.endpoint) != Some(grant.issuer)
                || authority_call(grant.endpoint, auth::CHECK, self.issued_scopes[1], device).is_none()
            {
                return IpcMsg::with_label(DENIED);
            }
            return match self.fence.seal((first, second)) {
                Ok(()) => {
                    usb_mouse::storage_evidence(format_args!("[USB-ATTACH] sealed grant={first} lease={second}"));
                    IpcMsg::with_label(OK)
                }
                Err(status) => IpcMsg::with_label(status),
            };
        }
        if msg.label == CHECK_ATTACHMENT_SCOPE {
            let grant = current.grant;
            if !grant.vfs_read || current.exclusive != Some(second) || first == grant.generation
                || !matches!(third, auth::WRITE | auth::FLUSH) || self.mutation_closed
                || self.quarantined
                || usb_mouse::storage_device(usize::from(device.port)) != Some(device)
                || auth::issuer(grant.endpoint) != Some(grant.issuer) {
                return IpcMsg::with_label(DENIED);
            }
            let Some(reply) = authority_call(grant.endpoint, auth::CHECK, first, device) else {
                return IpcMsg::with_label(DENIED);
            };
            let [id, rights, range, max_bytes, ..] = reply.words;
            let scope = auth::Scope { rights, first: range >> 32, blocks: range & 0xffff_ffff, max_bytes };
            let (count, bytes) = if third == auth::WRITE { (1, u64::from(device.block_size)) } else { (0, 0) };
            if id != first || id != self.issued_scopes[usize::from(third == auth::FLUSH)] || rights != auth::INFORMATION | third
                || !scope.permits(third, msg.words[3], count, bytes)
                || (third == auth::FLUSH && (scope.first != 0 || scope.blocks != device.blocks)) {
                return IpcMsg::with_label(DENIED);
            }
            self.checked_scopes |= third;
            usb_mouse::storage_evidence(format_args!("[USB-ATTACH] committed preflight lease={second} generation={id} right={third}"));
            return IpcMsg::with_label(OK);
        }
        if msg.label == BIND_VFS_ATTACHMENT {
            if self.fence.check(REQUEST_VFS_READ, None).is_err() {
                return IpcMsg::with_label(DENIED);
            }
            let grant = current.grant;
            if !grant.vfs_read || first != grant.id || second == 0 || current.exclusive.is_some()
                || self.quarantined
                || usb_mouse::storage_device(usize::from(device.port)) != Some(device)
                || auth::issuer(grant.endpoint) != Some(grant.issuer) {
                return IpcMsg::with_label(DENIED);
            }
            if self.active.is_some() || self.slots.iter().flatten().any(|slot| slot.grant.device == device
                && (slot.request.is_some() || slot.exclusive.is_some() || (slot.owner != owner && slot.grant.vfs_read))) {
                return IpcMsg::with_label(BUSY);
            }
            let query = IpcMsg::with_label(auth::BIND_VFS_ATTACHMENT).word(0, grant.generation)
                .word(1, second).word(2, device.generation).word(3, device.controller_generation);
            if !sunlight_ipc::ipc_call_timeout(grant.endpoint, query, 1000).is_ok_and(|reply|
                reply.label == auth::GRANTED && reply.word_count == 0 && reply.cap_count == 0) {
                return IpcMsg::with_label(DENIED);
            }
            self.slots[index].as_mut().unwrap().exclusive = Some(second);
            usb_mouse::storage_evidence(format_args!("[USB-ATTACH] reserved lease={second} grant={first} client={:?} connection={}", owner.process_identity(), device.generation));
            if option_env!("SUNLIGHT_USB_VFS_PREFLIGHT") == Some("1") {
                self.checked_scopes = 0;
                self.writable_fat = false;
                self.retired_attachment = None;
                let fenced = device.write_protected != Some(true);
                if fenced && self.fence.reserve(grant.id, second).is_err() {
                    return IpcMsg::with_label(DENIED);
                }
                let mut ids = [0; 2];
                for (index, (op, right)) in [(auth::ISSUE_ATTACHMENT_WRITE, auth::WRITE),
                    (auth::ISSUE_ATTACHMENT_FLUSH, auth::FLUSH)].into_iter().enumerate() {
                    let Some(reply) = authority_call(grant.endpoint, op, 0, device) else { return IpcMsg::with_label(DENIED); };
                    let [id, rights, range, max, ..] = reply.words;
                    if id == 0 || id == grant.generation || ids.contains(&id) || rights != auth::INFORMATION | right
                        || max < u64::from(device.block_size) || max > MAX_BYTES as u64
                        || ((right == auth::FLUSH || (WRITABLE_FAT && fenced)) && range != device.blocks) {
                        return IpcMsg::with_label(DENIED);
                    }
                    ids[index] = id;
                    usb_mouse::storage_evidence(format_args!("[USB-ATTACH] preflight lease={second} right={right} generation={id} first={} blocks={} max={max}", range >> 32, range & 0xffff_ffff));
                }
                self.issued_scopes = ids;
                self.writable_fat = WRITABLE_FAT && fenced && device.write_protected == Some(false);
                let access = if self.writable_fat { 2 } else { u64::from(fenced) };
                return IpcMsg::with_label(OK).word(0, ids[0]).word(1, ids[1]).word(2, access);
            }
            return IpcMsg::with_label(OK);
        }
        if msg.label == QUARANTINE_ATTACHMENT {
            let grant = current.grant;
            if !grant.vfs_read || first != grant.id || second == 0
                || current.exclusive != Some(second)
                || auth::issuer(grant.endpoint) != Some(grant.issuer)
            {
                return IpcMsg::with_label(DENIED);
            }
            self.quarantined = true;
            usb_mouse::storage_evidence(format_args!(
                "[USB-ATTACH] quarantined lease={second} grant={first} client={:?} connection={}",
                owner.process_identity(), device.generation
            ));
            return IpcMsg::with_label(OK);
        }
        let operation = if msg.label == WRITE_PAYLOAD { WRITE } else { msg.label };
        if let Err(status) = self.compatible(operation, owner, device) {
            if option_env!("SUNLIGHT_USB_VFS_FAULT_PROBES") == Some("1")
                && operation == ACQUIRE_EXCLUSIVE && status == DENIED && self.quarantined
                && self.retired_attachment.is_some()
                && usb_mouse::storage_device(usize::from(device.port)) == Some(device)
            {
                return IpcMsg::with_label(status).word(0, 1);
            }
            return IpcMsg::with_label(status);
        }
        let filesystem_mutation = current.grant.vfs_read && matches!(operation, WRITE | FLUSH);
        let mut io_grant = current.grant;
        if filesystem_mutation {
            let flushing = operation == FLUSH;
            let right = if flushing { auth::FLUSH } else { auth::WRITE };
            if !self.writable_fat || first != self.issued_scopes[usize::from(flushing)]
                || self.checked_scopes != auth::WRITE | auth::FLUSH
                || current.exclusive.is_none()
                || auth::issuer(io_grant.endpoint) != Some(io_grant.issuer)
                || usb_mouse::storage_device(usize::from(device.port)) != Some(device)
            {
                return IpcMsg::with_label(DENIED);
            }
            let mut max_bytes = 512;
            // Validate the child at submission. Payload staging cannot dispatch I/O.
            if msg.label != WRITE_PAYLOAD {
                let Some(reply) = authority_call(io_grant.endpoint, auth::CHECK, first, device) else {
                    return IpcMsg::with_label(DENIED);
                };
                if reply.words[..3] != [first, auth::INFORMATION | right, device.blocks]
                    || !(512..=MAX_BYTES as u64).contains(&reply.words[3])
                {
                    return IpcMsg::with_label(DENIED);
                }
                max_bytes = reply.words[3].min(512);
            }
            io_grant.id = first;
            io_grant.scope = auth::Scope {
                rights: auth::INFORMATION | right, first: 0, blocks: device.blocks, max_bytes,
            };
        }
        if msg.label == RELEASE_EXCLUSIVE {
            if current.grant.vfs_read { return IpcMsg::with_label(DENIED); }
            if current.exclusive != Some(first) {
                return IpcMsg::with_label(STALE);
            }
            if self.active.is_some() || current.request.is_some() {
                return IpcMsg::with_label(BUSY);
            }
            self.slots[index] = None;
            return IpcMsg::with_label(OK);
        }
        if msg.label == ACQUIRE_EXCLUSIVE {
            let grant = current.grant;
            if grant.id != first || grant.scope.rights & auth::WRITE == 0
                || device.write_protected != Some(false)
                || usb_mouse::storage_device(usize::from(device.port)) != Some(device)
                || auth::issuer(grant.endpoint) != Some(grant.issuer)
                || authority_call(grant.endpoint, auth::CHECK, grant.generation, device).is_none()
            {
                return IpcMsg::with_label(DENIED);
            }
            let Some(id) = self.id() else { return IpcMsg::with_label(BUSY); };
            self.slots[index].as_mut().unwrap().exclusive = Some(id);
            return IpcMsg::with_label(OK).word(0, id);
        }
        if msg.label == REVOKE_GRANT && current.exclusive.is_some() && !current.grant.vfs_read {
            return IpcMsg::with_label(BUSY);
        }
        let slot = self.slots[index].as_mut().unwrap();
        #[cfg(feature = "usb_write_test")]
        if msg.label == WRITE_PAYLOAD {
            if first != io_grant.id || io_grant.scope.rights & auth::WRITE == 0 {
                return IpcMsg::with_label(DENIED);
            }
            if self.active.is_some() || slot.request.is_some() {
                return IpcMsg::with_label(BUSY);
            }
            if second == 0 {
                slot.staged = 0;
            }
            if second != slot.staged as u64 || slot.staged >= MAX_BYTES
                || second + WRITE_PAYLOAD_BYTES as u64 > io_grant.scope.max_bytes
            {
                slot.staged = 0;
                return IpcMsg::with_label(INVALID);
            }
            slot.data[slot.staged..slot.staged + 8].copy_from_slice(&third.to_le_bytes());
            slot.data[slot.staged + 8..slot.staged + WRITE_PAYLOAD_BYTES]
                .copy_from_slice(&msg.words[3].to_le_bytes());
            slot.staged += WRITE_PAYLOAD_BYTES;
            return IpcMsg::with_label(OK);
        }
        if matches!(msg.label, INFO | READ | CAPABILITIES | WRITE | FLUSH | REVOKE_GRANT) {
            let grant = io_grant;
            if first != grant.id {
                return IpcMsg::with_label(STALE);
            }
            if self.active.is_some() { return IpcMsg::with_label(BUSY); }
            if msg.label == REVOKE_GRANT && slot.request.as_ref().is_some_and(|request| {
                request.dma_pending() || (request.is_write() && request.outcome == PENDING)
            }) {
                return IpcMsg::with_label(BUSY);
            }
            let retire_vfs = msg.label == REVOKE_GRANT && grant.vfs_read;
            if retire_vfs && slot.request.is_some() {
                return IpcMsg::with_label(BUSY);
            }
            if !retire_vfs && usb_mouse::storage_device(usize::from(grant.device.port)) != Some(grant.device) {
                return IpcMsg::with_label(OFFLINE);
            }
            let op = if msg.label == REVOKE_GRANT { auth::REVOKE } else { auth::CHECK };
            if auth::issuer(grant.endpoint) != Some(grant.issuer) ||
                authority_call(grant.endpoint, op, grant.generation, grant.device).is_none() {
                return IpcMsg::with_label(DENIED);
            }
            if msg.label == REVOKE_GRANT {
                if retire_vfs {
                    if let Some(lease) = slot.exclusive {
                        if self.fence.retire(grant.id, lease)
                            && self.checked_scopes == auth::WRITE | auth::FLUSH
                            && grant.scope.rights == auth::INFORMATION | auth::READ
                        {
                            self.retired_attachment = Some((owner, grant, lease));
                        }
                    }
                    self.slots[index] = None;
                }
                return IpcMsg::with_label(OK);
            }
            if matches!(msg.label, INFO | CAPABILITIES) && !grant.scope.permits(auth::INFORMATION, 0, 0, 0) {
                return IpcMsg::with_label(DENIED);
            }
            let writable = cfg!(feature = "usb_write_test")
                && option_env!("SUNLIGHT_USB_PROVISION") == Some("1");
            let flushable = writable && grant.scope.rights & auth::FLUSH != 0
                && grant.scope.first == 0 && grant.scope.blocks == grant.device.blocks;
            if msg.label == CAPABILITIES || (msg.label == FLUSH && !flushable)
                || (msg.label == WRITE && !writable)
            {
                if self.active.is_some() {
                    return IpcMsg::with_label(BUSY);
                }
                return match msg.label {
                    CAPABILITIES => IpcMsg::with_label(OK)
                        .word(0, (if grant.scope.rights & auth::READ != 0 { CAN_READ } else { 0 })
                            | if writable && grant.scope.rights & auth::WRITE != 0 { CAN_WRITE } else { 0 }
                            | if flushable { CAN_FLUSH } else { 0 })
                        .word(1, grant.device.controller_generation)
                        .word(2, grant.device.generation)
                        .word(3, MAX_BYTES as u64),
                    WRITE | FLUSH => {
                        let (right, size) = if msg.label == WRITE { (auth::WRITE,u64::from(grant.device.block_size)) } else { (auth::FLUSH,0) };
                        let result = if grant.scope.rights & right == 0 { DENIED }
                            else if !grant.scope.permits(right, second, third, size) { INVALID }
                            else { TRANSPORT_DISABLED };
                        IpcMsg::with_label(result)
                    }
                    _ => unreachable!(),
                };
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
            let writing = msg.label == WRITE;
            let flushing = msg.label == FLUSH;
            #[cfg(feature = "usb_write_test")]
            let staged = if writing { core::mem::take(&mut slot.staged) } else { 0 };
            let right = if writing { auth::WRITE } else if flushing { auth::FLUSH } else { auth::READ };
            if grant.scope.rights & right == 0 { return IpcMsg::with_label(DENIED); }
            if filesystem_mutation && writing && third != 1 { return IpcMsg::with_label(INVALID); }
            let size = if flushing { 0 } else { u64::from(grant.device.block_size) };
            if !grant.scope.permits(right, second, third, size) {
                return IpcMsg::with_label(INVALID);
            }
            let Some(len) = third.checked_mul(size)
                .filter(|&n| (flushing || n != 0) && n <= MAX_BYTES as u64)
            else {
                return IpcMsg::with_label(INVALID);
            };
            if second
                .checked_add(third)
                .is_none_or(|end| end > grant.device.blocks)
            {
                return IpcMsg::with_label(INVALID);
            }
            #[cfg(feature = "usb_write_test")]
            if writing && (staged as u64 != len || grant.device.write_protected != Some(false)
                || !matches!(grant.device.block_size, 512 | 4096)
                || second + third - 1 > u64::from(u32::MAX))
            {
                return IpcMsg::with_label(INVALID);
            }
            let Some(id) = self.id() else {
                return IpcMsg::with_label(BUSY);
            };
            if matches!(msg.label, WRITE | FLUSH) {
                self.fence.accepted_mutation();
            }
            self.slots[index].as_mut().unwrap().request = Some(Request {
                id,
                lba: second,
                len: len as usize,
                outcome: PENDING,
                sense: 0,
                elapsed: 0,
                expires: monotonic_millis().saturating_add(RESULT_MS),
                #[cfg(feature = "usb_write_test")]
                write: (writing || flushing).then(|| (
                    Outcome::new(if flushing { Operation::Flush } else { Operation::Write }),
                    Submission::NotSubmitted,
                )),
            });
            usb_mouse::storage_evidence(format_args!(
                "[USB-BLK] accepted request={} client={:?} controller={} connection={} grant={} lba={} bytes={}",
                id, owner.process_identity(), grant.device.controller_generation,
                grant.device.generation, grant.id, second, len
            ));
            return IpcMsg::with_label(OK).word(0, id);
        }

        let Some(request) = slot.request.as_mut().filter(|r| r.id == first) else {
            return IpcMsg::with_label(STALE);
        };
        match msg.label {
            STATUS if self.active == Some(index) => {
                let reply = IpcMsg::with_label(PENDING);
                if option_env!("SUNLIGHT_USB_ACTIVE_TEST") == Some("1") {
                    reply.word(0, ACTION_EDGE.load(core::sync::atomic::Ordering::Relaxed) as u64)
                } else {
                    reply
                }
            }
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
                .word(2, request.sense)
                .word(3, request.submitted()),
            CANCEL if request.outcome == PENDING => {
                usb_mouse::storage_evidence(format_args!(
                    "[USB-BLK] cancel receipt request={} active={}", request.id, self.active == Some(index)
                ));
                #[cfg(feature = "usb_write_test")]
                if let Some((state, _)) = &mut request.write {
                    state.cancel();
                    request.outcome = state.label();
                    return IpcMsg::with_label(OK);
                }
                request.outcome = CANCELLED;
                IpcMsg::with_label(OK)
            }
            CANCEL if request.outcome == CANCELLED => IpcMsg::with_label(OK),
            CANCEL => IpcMsg::with_label(STALE),
            RELEASE if request.outcome != PENDING && self.active != Some(index) && !request.dma_pending() => {
                slot.request = None;
                IpcMsg::with_label(OK)
            }
            RELEASE => IpcMsg::with_label(BUSY),
            CHUNK if request.is_write() => IpcMsg::with_label(INVALID),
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

    pub fn run_next(&mut self, router: &mut crate::HidRouter) {
        let Some(index) = self
            .slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| {
                let request = slot.as_ref()?.request.as_ref()?;
                if option_env!("SUNLIGHT_USB_ACTIVE_TEST") == Some("1")
                    && !request.is_write() && request.lba == 7 && request.len == 512
                {
                    return None;
                }
                (request.outcome == PENDING).then_some((request.id, index))
            })
            .min()
            .map(|(_, index)| index)
        else {
            return;
        };
        let slot = self.slots[index].as_ref().unwrap();
        if !slot.owner.is_live() {
            self.slots[index] = None;
            return;
        }
        if slot.request.as_ref().unwrap().expires <= monotonic_millis() {
            self.slots[index].as_mut().unwrap().request = None;
            return;
        }
        let device = slot.grant.device;
        let request = slot.request.as_ref().unwrap();
        #[cfg(feature = "usb_write_test")]
        if request.is_write() {
            self.run_write(index, router);
            return;
        }
        let (lba, len) = (request.lba, request.len);
        let mut bytes = [0; MAX_BYTES];
        let start = monotonic_millis();
        self.active = Some(index);
        if option_env!("SUNLIGHT_USB_ACTIVE_TEST") == Some("1") {
            ACTION_EDGE.store(false, core::sync::atomic::Ordering::Relaxed);
        }
        usb_mouse::storage_evidence(format_args!("[USB-BLK] dispatch request={}", request.id));
        let result = usb_mouse::storage_read(device, lba, &mut bytes[..len], router, &mut || {
            self.receive(2)
        });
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
        let mut state = Outcome::new(Operation::Read);
        state.dispatch();
        request.outcome = state.finish(Submission::PossiblySubmitted, result);
        request.sense = match result {
            Err(Error::Sense(sense)) => u64::from(u32::from_be_bytes([0, sense.key, sense.asc, sense.ascq])),
            _ => 0,
        };
        if state.publishes_data() {
            slot.data[..len].copy_from_slice(&bytes[..len]);
        }
        usb_mouse::storage_evidence(format_args!(
            "[USB-BLK] terminal request={} outcome={}", request.id, request.outcome
        ));
    }

    #[cfg(feature = "usb_write_test")]
    fn run_write(&mut self, index: usize, router: &mut crate::HidRouter) {
        let slot = self.slots[index].as_mut().unwrap();
        let grant = slot.grant;
        let request = slot.request.as_mut().unwrap();
        let (lba, len, id) = (request.lba, request.len, request.id);
        let operation = request.write.as_ref().unwrap().0.operation;
        let mut bytes = [0; MAX_BYTES];
        bytes[..len].copy_from_slice(&slot.data[..len]);
        request.write.as_mut().unwrap().0.dispatch();
        self.active = Some(index);
        let start = monotonic_millis();
        let (submission, result, settled) = if auth::issuer(grant.endpoint) == Some(grant.issuer) {
            usb_mouse::storage_mutate(grant.device, operation, lba, &mut bytes[..len], router, &mut || self.receive(2))
        } else {
            (Submission::NotSubmitted, Err(Error::Offline), true)
        };
        self.active = None;
        let slot = self.slots[index].as_ref().unwrap();
        if (slot.grant.vfs_read && (result.is_err() || !settled))
            || (slot.exclusive.is_some() && submission == Submission::PossiblySubmitted && result.is_err())
        {
            self.mutation_closed = true;
        }
        let request = self.slots[index].as_mut().unwrap().request.as_mut().unwrap();
        let (state, submitted) = request.write.as_mut().unwrap();
        *submitted = submission;
        request.outcome = state.finish(submission, result);
        if settled {
            state.settle_dma();
        }
        request.sense = match result {
            Err(Error::Sense(sense)) => u64::from(u32::from_be_bytes([0, sense.key, sense.asc, sense.ascq])),
            _ => 0,
        };
        request.elapsed = monotonic_millis().saturating_sub(start);
        request.expires = monotonic_millis().saturating_add(RESULT_MS);
        if grant.vfs_read && operation == Operation::Flush && request.outcome == OK && settled {
            if let Some(lease) = self.slots[index].as_ref().unwrap().exclusive {
                self.fence.settled_flush((grant.id, lease));
            }
        }
        let request = self.slots[index].as_ref().unwrap().request.as_ref().unwrap();
        let command = if operation == Operation::Flush { "SYNC10" } else { "WRITE10" };
        usb_mouse::storage_evidence(format_args!(
            "[USB-BLK] {command} request={id} grant={} connection={} controller={} lba={lba} bytes={len} submission={submission:?} result={result:?} outcome={} dma_settled={settled}",
            grant.id, grant.device.generation, grant.device.controller_generation, request.outcome
        ));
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
