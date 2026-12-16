use sunlight_ipc::{ipc_call_timeout, monotonic_millis, nameserver_lookup_timeout, process_yield,
    usb_storage::*, CapabilityToken, IpcMsg};

static LAST_CLEAN: spin::Mutex<Option<(u64, u64)>> = spin::Mutex::new(None);

pub struct Volume {
    endpoint: CapabilityToken,
    grant: u64,
    revoked: core::sync::atomic::AtomicBool,
    scopes: Option<[u64; 2]>,
    fenced: bool,
    writable: bool,
    scopes_checked: bool,
    pub blocks: u64,
    pub controller: u64,
    pub connection: u64,
}

fn send(endpoint: CapabilityToken, msg: IpcMsg) -> Result<IpcMsg, u64> {
    let reply = ipc_call_timeout(endpoint, msg, 2000).map_err(|_| TRANSPORT)?;
    if reply.label != OK || reply.cap_count != 0 {
        return Err(reply.label);
    }
    Ok(reply)
}

impl Volume {
    pub fn acquire() -> Result<Self, u64> {
        let endpoint = nameserver_lookup_timeout(ENDPOINT, 100).ok_or(OFFLINE)?;
        if !endpoint_is_owner(endpoint) { return Err(DENIED); }
        let geometry = send(endpoint, IpcMsg::with_label(REQUEST_VFS_READ).word(0, 3))?;
        let [grant, port, blocks, size, ..] = geometry.words;
        if geometry.word_count != 4 || grant == 0 || port & 255 != 3 || blocks == 0 || size != 512 {
            return Err(INVALID);
        }
        let caps = send(endpoint, IpcMsg::with_label(CAPABILITIES).word(0, grant))?;
        let [rights, controller, connection, ..] = caps.words;
        if caps.word_count != 4 || rights != CAN_READ || controller == 0 || connection == 0 {
            return Err(DENIED);
        }
        Ok(Self { endpoint, grant, blocks, controller, connection, revoked: false.into(), scopes: None, fenced: false, writable: false, scopes_checked: false })
    }

    pub fn bind(&mut self, lease: u64) -> Result<(), u64> {
        let reply = send(self.endpoint, IpcMsg::with_label(BIND_VFS_ATTACHMENT)
            .word(0, self.grant).word(1, lease))?;
        if option_env!("SUNLIGHT_USB_VFS_PREFLIGHT") == Some("1") {
            if reply.word_count != 3 || reply.words[2] > 2 || reply.words[0] == 0 || reply.words[1] == 0
                || reply.words[0] == reply.words[1] { return Err(INVALID); }
            self.fenced = reply.words[2] != 0;
            self.writable = WRITABLE_FAT_PROFILE && reply.words[2] == 2;
            if reply.words[2] == 2 && !self.writable { return Err(DENIED); }
            self.scopes = Some([reply.words[0], reply.words[1]]);
        }
        Ok(())
    }

    pub fn check_committed(&mut self, lease: u64) -> Result<(), u64> {
        if self.scopes_checked { return Ok(()); }
        if let Some([write, flush]) = self.scopes {
            use sunlight_ipc::block_grant as auth;
            for (id, right, lba) in [(write, auth::WRITE, if self.writable { 0 } else { 2 }), (flush, auth::FLUSH, 0)] {
                send(self.endpoint, IpcMsg::with_label(CHECK_ATTACHMENT_SCOPE)
                    .word(0, id).word(1, lease).word(2, right).word(3, lba))?;
            }
            self.scopes_checked = true;
            if self.fenced && option_env!("SUNLIGHT_USB_VFS_CONTENDER") == Some("1") {
                let previous = *LAST_CLEAN.lock();
                if let Some((grant, old_lease)) = previous {
                    let stale = IpcMsg::with_label(COMPLETE_READONLY_PREFLIGHT)
                        .word(0, grant).word(1, old_lease);
                    if !matches!(send(self.endpoint, stale), Err(STALE)) {
                        return Err(DENIED);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn complete_withdrawal(&self, lease: u64) -> Result<(), u64> {
        if !self.fenced { return Ok(()); }
        if !self.revoked.load(core::sync::atomic::Ordering::Relaxed) { return Err(DENIED); }
        if !self.scopes_checked || !endpoint_is_owner(self.endpoint) {
            return Err(DENIED);
        }
        let request = |label| {
            let reply = send(self.endpoint, IpcMsg::with_label(label)
                .word(0, self.grant).word(1, lease))?;
            if reply.word_count != 0 { return Err(INVALID); }
            Ok(())
        };
        let (complete, status) = if self.writable {
            (COMPLETE_WRITABLE_ATTACHMENT, WRITABLE_WITHDRAWAL_STATUS)
        } else {
            (COMPLETE_READONLY_PREFLIGHT, PREFLIGHT_WITHDRAWAL_STATUS)
        };
        match request(complete) {
            Err(TRANSPORT) => request(status)?,
            result => result?,
        }
        if self.writable {
            sunlight_ipc::debug_log("[USB-FAT] authenticated writable receipt confirmed");
            match request(CLEAR_WRITABLE_ATTACHMENT) {
                Err(TRANSPORT) => request(WRITABLE_CLEARANCE_STATUS)?,
                result => result?,
            }
        } else if option_env!("SUNLIGHT_USB_VFS_CONTENDER") == Some("1") {
            request(status)?;
            request(complete)?;
            *LAST_CLEAN.lock() = Some((self.grant, lease));
        }
        Ok(())
    }

    pub fn retire_unclean(&self, lease: u64) -> Result<bool, u64> {
        if !self.writable || !self.scopes_checked || !endpoint_is_owner(self.endpoint) {
            return Err(DENIED);
        }
        let request = |op| {
            let reply = send(self.endpoint, IpcMsg::with_label(op).word(0, self.grant).word(1, lease))?;
            if reply.word_count != 1 || reply.words[0] > 1 { return Err(INVALID); }
            Ok(reply.words[0] == 1)
        };
        let dma_retained = match request(RETIRE_UNCLEAN_ATTACHMENT) {
            Err(TRANSPORT) => request(UNCLEAN_WITHDRAWAL_STATUS)?,
            result => result?,
        };
        self.revoked.store(true, core::sync::atomic::Ordering::Relaxed);
        Ok(dma_retained)
    }

    pub fn writable(&self) -> bool {
        self.writable
    }

    pub fn seal(&self, lease: u64) -> Result<(), u64> {
        send(self.endpoint, IpcMsg::with_label(SEAL_WRITABLE_ATTACHMENT)
            .word(0, self.grant).word(1, lease)).map(|_| ())
    }

    pub fn write(&self, lba: u64, bytes: &[u8; 512]) -> Result<(), u64> {
        let [write, _] = self.scopes.filter(|_| self.writable && self.scopes_checked).ok_or(DENIED)?;
        if lba >= self.blocks { return Err(INVALID); }
        for (index, chunk) in bytes.chunks_exact(WRITE_PAYLOAD_BYTES).enumerate() {
            send(self.endpoint, IpcMsg::with_label(WRITE_PAYLOAD)
                .word(0, write).word(1, (index * WRITE_PAYLOAD_BYTES) as u64)
                .word(2, u64::from_le_bytes(chunk[..8].try_into().unwrap()))
                .word(3, u64::from_le_bytes(chunk[8..].try_into().unwrap())))?;
        }
        self.mutate(IpcMsg::with_label(WRITE).word(0, write).word(1, lba).word(2, 1), 512)
    }

    pub fn flush(&self) -> Result<(), u64> {
        let [_, flush] = self.scopes.filter(|_| self.writable && self.scopes_checked).ok_or(DENIED)?;
        self.mutate(IpcMsg::with_label(FLUSH).word(0, flush), 0)
    }

    fn mutate(&self, message: IpcMsg, bytes: u64) -> Result<(), u64> {
        let accepted = send(self.endpoint, message)?;
        let id = accepted.words[0];
        if accepted.word_count != 1 || id == 0 { return Err(INVALID); }
        let deadline = monotonic_millis().saturating_add(9000);
        loop {
            match send(self.endpoint, IpcMsg::with_label(STATUS).word(0, id)) {
                Ok(reply) if reply.word_count == 4 && reply.words[0] == bytes => break,
                Ok(_) => return Err(INVALID),
                Err(PENDING) if monotonic_millis() < deadline => process_yield(),
                Err(error) => return Err(error),
            }
        }
        send(self.endpoint, IpcMsg::with_label(RELEASE).word(0, id))?;
        Ok(())
    }

    pub fn quarantine(&mut self, lease: u64) -> Result<(), u64> {
        send(self.endpoint, IpcMsg::with_label(QUARANTINE_ATTACHMENT)
            .word(0, self.grant).word(1, lease)).map(|_| ())
    }

    pub fn revoke(&self) -> Result<(), u64> {
        if self.revoked.load(core::sync::atomic::Ordering::Relaxed) { return Ok(()); }
        send(self.endpoint, IpcMsg::with_label(REVOKE_GRANT).word(0, self.grant))?;
        self.revoked.store(true, core::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    pub fn read(&self, lba: u64, output: &mut [u8; 512]) -> Result<(), u64> {
        if lba >= self.blocks { return Err(INVALID); }
        let accepted = send(self.endpoint, IpcMsg::with_label(READ)
            .word(0, self.grant).word(1, lba).word(2, 1))?;
        let id = accepted.words[0];
        if accepted.word_count != 1 || id == 0 { return Err(INVALID); }
        let command = |op| IpcMsg::with_label(op).word(0, id);
        let result = (|| {
            let deadline = monotonic_millis().saturating_add(9000);
            loop {
                match send(self.endpoint, command(STATUS)) {
                    Ok(reply) if reply.words[0] == 512 => break,
                    Ok(_) => return Err(INVALID),
                    Err(PENDING) if monotonic_millis() < deadline => process_yield(),
                    Err(error) => return Err(error),
                }
            }
            for (index, chunk) in output.chunks_exact_mut(CHUNK_BYTES).enumerate() {
                let reply = send(self.endpoint, command(CHUNK).word(1, (index * CHUNK_BYTES) as u64))?;
                if reply.word_count != 4 { return Err(INVALID); }
                for (bytes, word) in chunk.chunks_exact_mut(8).zip(reply.words) {
                    bytes.copy_from_slice(&word.to_le_bytes());
                }
            }
            Ok(())
        })();
        if result.is_err() { let _ = send(self.endpoint, command(CANCEL)); }
        let released = send(self.endpoint, command(RELEASE));
        result?;
        released?;
        Ok(())
    }
}

impl Drop for Volume {
    fn drop(&mut self) {
        if !*self.revoked.get_mut() {
            let _ = self.revoke();
        }
    }
}
