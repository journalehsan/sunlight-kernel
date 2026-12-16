use crate::{raw_syscall, CapabilityToken, SunlightSyscall};

pub const ISSUE: u64 = 0xb100;
pub const CHECK: u64 = 0xb101;
pub const REVOKE: u64 = 0xb102;
pub const GRANTED: u64 = 0xb103;
pub const ISSUE_WRITE: u64 = 0xb104;
pub const ISSUE_FLUSH: u64 = 0xb105;
pub const ISSUE_VFS_READ: u64 = 0xb106;
pub const BIND_VFS_ATTACHMENT: u64 = 0xb107;
pub const ISSUE_ATTACHMENT_WRITE: u64 = 0xb108;
pub const ISSUE_ATTACHMENT_FLUSH: u64 = 0xb109;
/// Idempotent revocation of the bound VFS parent and its child scopes.
pub const REVOKE_UNCLEAN_ATTACHMENT: u64 = 0xb10a;

pub fn attachment_live(lease: u64, connection: u64, committed: bool) -> bool {
    let (result, _) = unsafe {
        raw_syscall(SunlightSyscall::BlockPeer, if committed { 6 } else { 5 }, lease, connection, 0, 0, 0, 0)
    };
    result == 1
}
pub const VFS_ROLE: u64 = 3;

pub const VFS_READ_PROFILE: bool = matches!(option_env!("SUNLIGHT_USB_VFS_READ"), Some(value) if value.as_bytes().len() == 1 && value.as_bytes()[0] == b'1');

pub fn boot_record() -> Option<[u64; 15]> {
    let mut record = [0; 15];
    for (index, word) in record.iter_mut().enumerate() {
        let (ok, msg) = unsafe {
            raw_syscall(SunlightSyscall::BlockPeer, 4, index as u64, 0, 0, 0, 0, 0)
        };
        if ok != 1 { return None; }
        *word = msg.words[0];
    }
    Some(record)
}
pub const INFORMATION: u64 = 1;
pub const READ: u64 = 2;
pub const WRITE: u64 = 4;
pub const FLUSH: u64 = 8;
pub const ADMIN: u64 = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Peer(pub u64, pub u64, pub u64);

fn query(op: u64, a: u64, b: u64, c: u64) -> Option<(Peer, u64)> {
    let (pid, msg) = unsafe { raw_syscall(SunlightSyscall::BlockPeer, op, a, b, c, 0, 0, 0) };
    (pid != 0 && pid != u64::MAX).then_some((Peer(pid, msg.words[0], msg.words[1]), msg.words[2]))
}

pub fn issuer(endpoint: CapabilityToken) -> Option<Peer> {
    query(0, endpoint.0, 0, 0).map(|value| value.0)
}
pub fn provider() -> Option<Peer> {
    query(1, 0, 0, 0).map(|value| value.0)
}
pub fn recipient() -> Option<(Peer, u64)> {
    query(2, 0, 0, 0)
}
pub fn live(peer: Peer) -> bool {
    query(3, peer.0, peer.1, peer.2).is_some()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Device {
    pub key: u64,
    pub connection: u64,
    pub controller: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Scope {
    pub rights: u64,
    pub first: u64,
    pub blocks: u64,
    pub max_bytes: u64,
}

impl Scope {
    pub const DIAGNOSTIC: Self = Self {
        rights: INFORMATION | READ,
        first: 0,
        blocks: 8,
        max_bytes: 4096,
    };

    pub fn permits(self, right: u64, lba: u64, count: u64, size: u64) -> bool {
        if !matches!(right, INFORMATION | READ | WRITE | FLUSH | ADMIN) || self.rights & right == 0 {
            return false;
        }
        if matches!(right, INFORMATION | FLUSH | ADMIN) {
            return lba == 0 && count == 0 && size == 0;
        }
        count != 0
            && size != 0
            && lba >= self.first
            && lba
                .checked_add(count)
                .zip(self.first.checked_add(self.blocks))
                .is_some_and(|(end, limit)| end <= limit)
            && count
                .checked_mul(size)
                .is_some_and(|bytes| bytes <= self.max_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn range_size_overflow_and_rights() {
        let scope = Scope {
            first: 10,
            ..Scope::DIAGNOSTIC
        };
        assert!(scope.permits(READ, 10, 8, 512));
        for (lba, count, size) in [
            (9, 1, 512),
            (17, 2, 512),
            (10, 2, 4096),
            (u64::MAX, 1, 1),
            (10, 2, u64::MAX),
            (10, 0, 1),
        ] {
            assert!(!scope.permits(READ, lba, count, size));
        }
        for right in [WRITE, FLUSH, ADMIN, READ | INFORMATION] {
            assert!(!scope.permits(right, 10, 1, 512));
        }
        assert!(!Scope {
            rights: INFORMATION,
            ..scope
        }
        .permits(READ, 10, 1, 512));
    }
}
