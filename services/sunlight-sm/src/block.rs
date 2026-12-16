use sunlight_ipc::{block_grant::*, IpcMsg};

#[derive(Clone, Copy)]
struct Entry {
    lease: u64,
    parent: u64,
    provider: Peer,
    recipient: Peer,
    device: Device,
    generation: u64,
    epoch: u64,
    scope: Scope,
    role: u64,
}

pub struct Table {
    entries: [Option<Entry>; 4],
    next: u64,
    unclean_revocation: Option<Entry>,
}

impl Table {
    pub const fn new() -> Self {
        Self {
            entries: [None; 4],
            next: 1,
            unclean_revocation: None,
        }
    }

    pub fn dispatch(&mut self, msg: &IpcMsg) -> Option<IpcMsg> {
        if msg.label == BIND_VFS_ATTACHMENT {
            let [generation, lease, connection, controller, ..] = msg.words;
            let valid = msg.word_count == 4 && msg.cap_count == 0 && lease != 0 && connection != 0
                && recipient().is_some_and(|(client, role)| role == VFS_ROLE && provider().is_some_and(|usb|
                    self.entries.iter().flatten().any(|entry| entry.recipient == client && entry.role == role
                        && entry.provider == usb && entry.generation == generation
                        && entry.device == (Device { key: 3, connection, controller })
                        && entry.scope.rights == INFORMATION | READ)))
                && attachment_live(lease, connection, false);
            if valid {
                let entry = self.entries.iter_mut().flatten().find(|e| e.generation == generation)?;
                if entry.lease != 0 { return Some(IpcMsg::with_label(0xb1ff)); }
                entry.lease = lease;
            }
            return Some(IpcMsg::with_label(if valid { GRANTED } else { 0xb1ff }));
        }
        if !matches!(msg.label, ISSUE | ISSUE_WRITE | ISSUE_FLUSH | ISSUE_VFS_READ | ISSUE_ATTACHMENT_WRITE | ISSUE_ATTACHMENT_FLUSH | CHECK | REVOKE | REVOKE_UNCLEAN_ATTACHMENT) {
            return None;
        }
        Some(
            self.authorize(msg)
                .unwrap_or_else(|| IpcMsg::with_label(0xb1ff)),
        )
    }

    fn authorize(&mut self, msg: &IpcMsg) -> Option<IpcMsg> {
        if msg.word_count != 4 || msg.cap_count != 0 {
            return None;
        }
        let provider = provider();
        let recipient = recipient();
        if matches!(msg.label, ISSUE_ATTACHMENT_WRITE | ISSUE_ATTACHMENT_FLUSH) {
            let parent = self.entries.iter().flatten().find(|entry| entry.parent == 0 && entry.lease != 0
                && Some(entry.provider) == provider && Some((entry.recipient, VFS_ROLE)) == recipient)?;
            if !attachment_live(parent.lease, parent.device.connection, false) { return None; }
        }
        if msg.label == CHECK && self.entries.iter().flatten().any(|entry| entry.parent != 0
            && entry.generation == msg.words[0] && !attachment_live(entry.lease, entry.device.connection, true)) {
            return None;
        }
        self.decide_with_record(msg, provider, recipient, live, boot_record())
    }

    #[cfg(test)]
    fn decide(
        &mut self,
        msg: &IpcMsg,
        provider: Option<Peer>,
        recipient: Option<(Peer, u64)>,
        live: impl Fn(Peer) -> bool,
    ) -> Option<IpcMsg> {
        self.decide_with_record(msg, provider, recipient, live, None)
    }

    fn decide_with_record(
        &mut self, msg: &IpcMsg, provider: Option<Peer>, recipient: Option<(Peer,u64)>,
        live: impl Fn(Peer)->bool, record: Option<[u64;15]>,
    ) -> Option<IpcMsg> {
        let provider = provider?;
        let (recipient, role) = recipient?;
        if !matches!(role, 1 | 2 | VFS_ROLE) {
            return None;
        }
        let [mut generation, mut key, mut connection, mut controller, ..] = msg.words;
        let mut scope = Scope::DIAGNOSTIC;
        let mut epoch = 0;
        let attachment = matches!(msg.label, ISSUE_ATTACHMENT_WRITE | ISSUE_ATTACHMENT_FLUSH);
        let write = matches!(msg.label, ISSUE_WRITE | ISSUE_ATTACHMENT_WRITE);
        let mut parent = 0;
        let mut lease = 0;
        if msg.label == ISSUE_VFS_READ {
            if role != VFS_ROLE || key != 3 || controller == 0
                || generation == 0 || generation > u32::MAX as u64
            {
                return None;
            }
            scope = Scope {
                rights: INFORMATION | READ,
                first: 0,
                blocks: generation,
                max_bytes: 512,
            };
            generation = 0;
        } else if role == VFS_ROLE && !attachment && !matches!(msg.label, CHECK | REVOKE | REVOKE_UNCLEAN_ATTACHMENT) {
            return None;
        }
        if attachment || matches!(msg.label, ISSUE_WRITE | ISSUE_FLUSH) {
            let [version, assertions, authorization, bdf, port, usb, blocks, size, first, count, max, owner, initial, reconnect, serial] = record?;
            if serial == 0 || controller != serial { return None; }
            controller = connection >> 32;
            connection &= 0xffff_ffff;
            if role != (if attachment { VFS_ROLE } else { 1 }) || version != 1 || !matches!(assertions, 0x3f | 0x7f) || authorization == 0 ||
                bdf != 0x20 || port != 3 || port != key & 0xff || usb != key >> 8 ||
                owner != 1 || controller != owner || initial == 0 || reconnect <= initial ||
                ![initial,reconnect].contains(&connection) || blocks != generation >> 32 ||
                size != generation & 0xffff_ffff || !matches!(size,512|4096) ||
                count == 0 || count > u32::MAX as u64 || first > u32::MAX as u64 ||
                first.checked_add(count)? > blocks || max < size || max > 4096 {
                return None;
            }
            epoch = authorization;
            key = port;
            generation = 0;
            if attachment {
                let binding = self.entries.iter().flatten().find(|entry| entry.parent == 0 && entry.lease != 0
                    && entry.provider == provider && entry.recipient == recipient && entry.role == role
                    && entry.device == (Device { key, connection, controller })
                    && entry.scope.blocks == blocks && entry.scope.rights == INFORMATION | READ)?;
                parent = binding.generation;
                lease = binding.lease;
                if !write && assertions != 0x7f { return None; }
            }
            let whole_device = !write && assertions == 0x7f;
            // Keep the independent raw contender on its diagnostic range.
            let (first, count) = if write && !attachment
                && sunlight_ipc::usb_storage::WRITABLE_FAT_PROFILE && first == 0 && count == blocks
            {
                (2, 4.min(blocks.checked_sub(2)?))
            } else {
                (first, count)
            };
            scope = Scope { rights: INFORMATION | if write { WRITE } else { FLUSH },
                first: if whole_device { 0 } else { first },
                blocks: if whole_device { blocks } else if !write { 0 } else { count },
                max_bytes: max };
        }
        let device = Device {
            key,
            connection,
            controller,
        };
        if connection == 0 {
            return None;
        }
        let same = |entry: &Entry| entry.recipient == recipient && entry.provider == provider
            && entry.role == role;
        if msg.label == REVOKE_UNCLEAN_ATTACHMENT {
            let matches_parent = |entry: &Entry| {
                same(entry) && role == VFS_ROLE && entry.parent == 0
                    && entry.lease != 0 && entry.scope.rights == INFORMATION | READ
                    && entry.generation == generation && entry.device == device
            };
            if self.unclean_revocation.is_some_and(|entry| matches_parent(&entry)) {
                return Some(grant_reply(self.unclean_revocation?));
            }
            // One writable quarantine reservation per provider for this boot.
            if self.unclean_revocation.is_some() {
                return None;
            }
            let slot = self.entries.iter_mut().find(|slot| slot.as_ref().is_some_and(matches_parent))?;
            let entry = slot.take()?;
            self.unclean_revocation = Some(entry);
            self.entries.iter_mut().filter(|slot| slot.is_some_and(|child| child.parent == generation))
                .for_each(|slot| *slot = None);
            return Some(grant_reply(entry));
        }
        let grant = if attachment || matches!(msg.label, ISSUE | ISSUE_WRITE | ISSUE_FLUSH | ISSUE_VFS_READ) {
            if generation != 0 {
                return None;
            }
            let index = self
                .entries
                .iter()
                .position(|entry| entry.as_ref().is_some_and(|entry| same(entry) && entry.parent == parent
                    && (!attachment || entry.scope.rights == scope.rights)))
                .or_else(|| {
                    self.entries.iter().position(|entry| {
                        entry.is_none_or(|entry| !live(entry.recipient) || !live(entry.provider))
                    })
                })?;
            if let Some(entry) =
                self.entries[index].filter(|entry| same(entry) && entry.device == device && entry.scope == scope && entry.epoch == epoch)
            {
                entry
            } else {
                if self.entries[index].is_some_and(|entry| same(&entry) && entry.lease != 0) { return None; }
                let entry = Entry {
                    parent, lease,
                    provider,
                    recipient,
                    device,
                    generation: self.next,
                    scope, epoch, role,
                };
                self.next = self.next.checked_add(1)?;
                self.entries[index] = Some(entry);
                if epoch != 0 {
                    crate::serial_println!("[BLOCK-MEDIUM] epoch={} grant={} rights={} first={} blocks={} max={}", epoch, entry.generation,scope.rights,scope.first,scope.blocks,scope.max_bytes);
                }
                crate::serial_println!("[BLOCK-AUTH] issue role={} recipient={:?} provider={:?} generation={} device={:?}", role, recipient, provider, entry.generation, device);
                entry
            }
        } else {
            let slot = self.entries.iter_mut().find(|entry| {
                entry.is_some_and(|entry| {
                    same(&entry) && entry.generation == generation && entry.device == device
                })
            })?;
            let entry = (*slot)?;
            if entry.epoch != 0 && (role != (if entry.parent == 0 { 1 } else { VFS_ROLE }) || record?[2] != entry.epoch) {
                return None;
            }
            if msg.label == REVOKE {
                *slot = None;
                for child in &mut self.entries {
                    if child.is_some_and(|child| child.parent == entry.generation) { *child = None; }
                }
            }
            entry
        };
        Some(grant_reply(grant))
    }
}

fn grant_reply(grant: Entry) -> IpcMsg {
    let scope = grant.scope;
    IpcMsg::with_label(GRANTED)
        .word(0, grant.generation)
        .word(1, scope.rights)
        .word(2, scope.first << 32 | scope.blocks)
        .word(3, scope.max_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    const P: Peer = Peer(9, 14, 27);
    const R: Peer = Peer(35, 82, 88);
    fn msg(op: u64, generation: u64) -> IpcMsg {
        IpcMsg::with_label(op)
            .word(0, generation)
            .word(1, 3)
            .word(2, 4)
            .word(3, 1)
    }
    #[test]
    fn attachment_scopes_require_same_bound_parent_and_retire_together() {
        let mut table = Table::new();
        let record = [1,127,99,32,3,83700,8192,512,2,4,1024,1,3,8,777];
        let vfs = Some((R, VFS_ROLE));
        let issue = |op| IpcMsg::with_label(op).word(0,(8192 << 32) | 512)
            .word(1,(83700 << 8) | 3).word(2,(1 << 32) | 3).word(3,777);
        let run = |table: &mut Table, request, client, record|
            table.decide_with_record(&request, Some(P), client, |_| true, record);
        let mut read = msg(ISSUE_VFS_READ,8192);
        read.words[2] = 3;
        let parent = run(&mut table, read, vfs, None).unwrap().words[0];
        assert!(run(&mut table, issue(ISSUE_ATTACHMENT_WRITE), vfs, Some(record)).is_none());
        table.entries[0].as_mut().unwrap().lease = 9;
        for op in [ISSUE_ATTACHMENT_WRITE, ISSUE_ATTACHMENT_FLUSH] {
            assert!(run(&mut table,issue(op),vfs,None).is_none());
            assert!(run(&mut table,issue(op),Some((R,1)),Some(record)).is_none());
            assert!(run(&mut table,issue(op),Some((Peer(35,82,89),VFS_ROLE)),Some(record)).is_none());
            let mut stale = issue(op);
            stale.words[2] += 5;
            assert!(run(&mut table,stale,vfs,Some(record)).is_none());
        }
        let write = run(&mut table,issue(ISSUE_ATTACHMENT_WRITE),vfs,Some(record)).unwrap();
        let flush = run(&mut table,issue(ISSUE_ATTACHMENT_FLUSH),vfs,Some(record)).unwrap();
        assert_ne!(write.words[0],flush.words[0]);
        assert_eq!(write.words[1..4], [INFORMATION|WRITE,(2 << 32)|4,1024]);
        assert_eq!(flush.words[1..4], [INFORMATION|FLUSH,8192,1024]);
        let mut release = msg(REVOKE,parent);
        release.words[2] = 3;
        assert!(run(&mut table,release,vfs,None).is_some());
        assert!(table.entries.iter().all(Option::is_none));
        assert!(run(&mut table,release,vfs,None).is_none());
    }

    #[test]
    fn unclean_revocation_retry_is_bound_to_the_original_authorities() {
        let mut table = Table::new();
        let vfs = Some((R, VFS_ROLE));
        let issue = msg(ISSUE_VFS_READ, 8192);
        let parent = table.decide(&issue, Some(P), vfs, |_| true).unwrap().words[0];
        let revoke = msg(REVOKE_UNCLEAN_ATTACHMENT, parent);
        assert!(table.decide(&revoke, Some(P), vfs, |_| true).is_none());
        table.entries[0].as_mut().unwrap().lease = 9;
        let record = [1, 127, 99, 32, 3, 83700, 8192, 512, 2, 4, 1024, 1, 4, 8, 777];
        for op in [ISSUE_ATTACHMENT_WRITE, ISSUE_ATTACHMENT_FLUSH] {
            let child = IpcMsg::with_label(op).word(0, (8192 << 32) | 512)
                .word(1, (83700 << 8) | 3).word(2, (1 << 32) | 4).word(3, 777);
            assert!(table.decide_with_record(&child, Some(P), vfs, |_| true, Some(record)).is_some());
        }
        let wrong_provider = Some(Peer(9, 15, 27));
        assert!(table.decide(&revoke, wrong_provider, vfs, |_| true).is_none());
        assert_eq!(table.decide(&revoke, Some(P), vfs, |_| true).unwrap().words[0], parent);
        assert!(table.entries.iter().all(Option::is_none));
        assert_eq!(table.decide(&revoke, Some(P), vfs, |_| true).unwrap().words[0], parent);
        assert!(table.decide(&revoke, wrong_provider, vfs, |_| true).is_none());
        assert!(table.decide(&revoke, Some(P), Some((Peer(35, 83, 88), VFS_ROLE)), |_| true).is_none());
        let replacement = table.decide(&issue, Some(P), vfs, |_| true).unwrap().words[0];
        assert_ne!(replacement, parent);
        assert_eq!(table.decide(&revoke, Some(P), vfs, |_| true).unwrap().words[0], parent);
        assert!(table.decide(&msg(CHECK, replacement), Some(P), vfs, |_| true).is_some());
    }

    #[test]
    fn provisioning_binds_authority_attachment_geometry_and_scope() {
        let record = [1,63,99,32,3,83700,8192,512,2,4,1024,1,3,8,777];
        let issue = |op, connection:u64| IpcMsg::with_label(op)
            .word(0,(8192 << 32) | 512).word(1,(83700 << 8) | 3)
            .word(2,1 << 32 | connection).word(3,777);
        let decide = |table: &mut Table, msg, record, provider, recipient|
            table.decide_with_record(&msg,provider,recipient,|_|true,record);
        let mut table = Table::new();
        let admin = Some((R,1));
        for op in [ISSUE_WRITE,ISSUE_FLUSH] {
            let request = issue(op,3);
            assert!(decide(&mut table,request,None,Some(P),admin).is_none());
            assert!(decide(&mut table,request,Some(record),None,admin).is_none());
            assert!(decide(&mut table,request,Some(record),Some(P),Some((R,2))).is_none());
            for bit in 0..6 {
                let mut changed = record;
                changed[1] ^= 1 << bit;
                assert!(decide(&mut table,request,Some(changed),Some(P),admin).is_none());
            }
            for (index,value) in [(0,2),(2,0),(3,31),(4,2),(5,1),(6,8191),(7,4096),
                (8,u64::MAX),(9,8192),(10,5000),(11,2),(12,4),(13,2),(14,778)] {
                let mut changed = record;
                changed[index] = value;
                assert!(decide(&mut table,request,Some(changed),Some(P),admin).is_none(),"{index}");
            }
            let grant = decide(&mut table,request,Some(record),Some(P),admin).unwrap();
            let right = if op == ISSUE_WRITE { WRITE } else { FLUSH };
            assert_eq!(grant.words[1],INFORMATION|right);
            assert_eq!(grant.words[2], (2 << 32) | if op == ISSUE_WRITE { 4 } else { 0 });
            let mut check = msg(CHECK,grant.words[0]);
            check.words[2]=3;
            assert!(decide(&mut table,check,Some(record),Some(P),admin).is_some());
            let mut changed=record;
            changed[2]+=1;
            assert!(decide(&mut table,check,Some(changed),Some(P),admin).is_none());
            assert!(decide(&mut table,check,Some(record),Some(Peer(9,15,27)),admin).is_none());
            assert!(decide(&mut table,check,Some(record),Some(P),Some((Peer(35,83,88),1))).is_none());
            assert!(decide(&mut Table::new(),check,Some(record),Some(P),admin).is_none());
            assert!(decide(&mut table,issue(op,6),Some(record),Some(P),admin).is_none());
            let fresh = decide(&mut table,issue(op,8),Some(record),Some(P),admin).unwrap();
            assert_ne!(grant.words[0],fresh.words[0]);
            assert!(decide(&mut table,check,Some(record),Some(P),admin).is_none());
        }
    }

    #[test]
    fn identity_binding_and_revocation() {
        let mut table = Table::new();
        let mut run = |op, provider, recipient| table.decide(&op, provider, recipient, |_| true);
        let admin = Some((R, 1));
        assert!(run(msg(ISSUE, 0), None, admin).is_none());
        assert!(run(msg(ISSUE, 0), Some(P), None).is_none());
        assert!(run(msg(ISSUE, 0), Some(P), Some((R, 0))).is_none());
        let id = run(msg(ISSUE, 0), Some(P), admin).unwrap().words[0];
        for recipient in [Peer(36, 82, 88), Peer(35, 83, 88), Peer(35, 82, 89)] {
            assert!(run(msg(CHECK, id), Some(P), Some((recipient, 1))).is_none());
        }
        assert!(run(msg(CHECK, id), Some(Peer(9, 15, 27)), admin).is_none());
        for index in 1..=3 {
            let mut request = msg(CHECK, id);
            request.words[index] += 1;
            assert!(run(request, Some(P), admin).is_none());
        }
        assert!(run(msg(CHECK, id), Some(P), admin).is_some());
        assert!(run(msg(REVOKE, id), Some(P), admin).is_some());
        assert!(run(msg(CHECK, id), Some(P), admin).is_none());
    }

    #[test]
    fn vfs_read_grant_requires_attested_role_and_exact_attachment() {
        let mut table = Table::new();
        let issue = msg(ISSUE_VFS_READ, 131072);
        let vfs = Some((R, VFS_ROLE));
        let mut run = |request, recipient| table.decide(&request, Some(P), recipient, |_| true);
        assert!(run(issue, Some((R, 1))).is_none());
        assert!(run(msg(ISSUE, 0), vfs).is_none());
        assert!(run(msg(ISSUE_WRITE, 0), vfs).is_none());
        assert!(run(msg(ISSUE_FLUSH, 0), vfs).is_none());
        let reply = run(issue, vfs).unwrap();
        let id = reply.words[0];
        assert_eq!(&reply.words[1..4], &[INFORMATION | READ, 131072, 512]);
        for index in 1..4 {
            let mut wrong = msg(CHECK, id);
            wrong.words[index] += 1;
            assert!(run(wrong, vfs).is_none());
        }
        assert!(run(msg(CHECK, id), Some((R, 1))).is_none());
        assert!(run(msg(CHECK, id), Some((Peer(35, 82, 89), VFS_ROLE))).is_none());
        assert!(run(msg(REVOKE, id), vfs).is_some());
        assert!(run(msg(CHECK, id), vfs).is_none());
        let mut replacement = issue;
        replacement.words[2] += 1;
        let fresh_id = run(replacement, vfs).unwrap().words[0];
        assert_ne!(fresh_id, id);
        assert!(run(msg(REVOKE, id), vfs).is_none());
        let mut fresh_check = msg(CHECK, fresh_id);
        fresh_check.words[2] = replacement.words[2];
        assert!(run(fresh_check, vfs).is_some());
    }

    #[test]
    fn bounded_reap_and_empty_restarted_issuer() {
        let mut table = Table::new();
        let peer = |i: u64| Peer(10 + i, 100 + i, 200 + i);
        for i in 0..4 {
            assert!(table
                .decide(&msg(ISSUE, 0), Some(P), Some((peer(i), 2)), |_| true)
                .is_some());
        }
        assert!(table
            .decide(&msg(ISSUE, 0), Some(P), Some((peer(4), 2)), |_| true)
            .is_none());
        assert!(table
            .decide(&msg(ISSUE, 0), Some(P), Some((peer(4), 2)), |p| p
                != peer(0))
            .is_some());
        assert!(table
            .decide(&msg(CHECK, 1), Some(P), Some((peer(0), 2)), |_| true)
            .is_none());
        assert!(Table::new()
            .decide(&msg(CHECK, 2), Some(P), Some((peer(1), 2)), |_| true)
            .is_none());
    }
}
