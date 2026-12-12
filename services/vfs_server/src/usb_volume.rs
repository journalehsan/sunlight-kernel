use sunlight_ipc::{ipc_call_timeout, monotonic_millis, nameserver_lookup_timeout, process_yield,
    usb_storage::*, CapabilityToken, IpcMsg};

pub struct Volume {
    endpoint: CapabilityToken,
    grant: u64,
    revoked: core::sync::atomic::AtomicBool,
    scopes: Option<[u64; 2]>,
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
        Ok(Self { endpoint, grant, blocks, controller, connection, revoked: false.into(), scopes: None })
    }

    pub fn bind(&mut self, lease: u64) -> Result<(), u64> {
        let reply = send(self.endpoint, IpcMsg::with_label(BIND_VFS_ATTACHMENT)
            .word(0, self.grant).word(1, lease))?;
        if option_env!("SUNLIGHT_USB_VFS_PREFLIGHT") == Some("1") {
            if reply.word_count != 2 || reply.words[0] == 0 || reply.words[1] == 0
                || reply.words[0] == reply.words[1] { return Err(INVALID); }
            self.scopes = Some([reply.words[0], reply.words[1]]);
        }
        Ok(())
    }

    pub fn check_committed(&mut self, lease: u64) -> Result<(), u64> {
        if let Some([write, flush]) = self.scopes {
            use sunlight_ipc::block_grant as auth;
            for (id, right, lba) in [(write, auth::WRITE, 2), (flush, auth::FLUSH, 0)] {
                send(self.endpoint, IpcMsg::with_label(CHECK_ATTACHMENT_SCOPE)
                    .word(0, id).word(1, lease).word(2, right).word(3, lba))?;
            }
            self.scopes = None;
        }
        Ok(())
    }

    /// Close writable admission at the provider after the bound FAT backend
    /// entered containment. Synchronous: the provider latches the quarantine
    /// before this call returns, so no later mutation can pass admission.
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
