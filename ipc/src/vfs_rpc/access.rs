pub const VERSION: u64 = 1;
pub const HEADER: usize = 32;
pub const MAX: usize = HEADER + 4095;
pub const SIZE: usize = 72;
pub const TARGET: u64 = 1;
pub const PARENT: u64 = 2;

fn word(bytes: &[u8], index: usize) -> u64 {
    u64::from_le_bytes(bytes[index * 8..index * 8 + 8].try_into().unwrap())
}

fn put(bytes: &mut [u8], words: &[u64]) {
    for (slot, value) in bytes.chunks_exact_mut(8).zip(words) {
        slot.copy_from_slice(&value.to_le_bytes());
    }
}

pub fn valid(id: u64, selector: u64, path: &[u8]) -> bool {
    id != 0
        && matches!(selector, TARGET | PARENT)
        && path.starts_with(b"/")
        && path.len() <= 4095
        && !path.contains(&0)
}

pub fn encode(bytes: &mut [u8], id: u64, selector: u64, path: &[u8]) -> Option<usize> {
    if !valid(id, selector, path) {
        return None;
    }
    let len = HEADER + path.len();
    bytes.get_mut(HEADER..len)?.copy_from_slice(path);
    put(bytes, &[VERSION, id, selector, path.len() as u64]);
    Some(len)
}

pub fn decode(bytes: &[u8]) -> Option<(u64, u64, &[u8])> {
    let path = bytes.get(HEADER..)?;
    let (id, selector) = (word(bytes, 1), word(bytes, 2));
    (word(bytes, 0) == VERSION && word(bytes, 3) == path.len() as u64 && valid(id, selector, path))
        .then_some((id, selector, path))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub enum State {
    Unknown = 1,
    Absent = 2,
    ReadOnly = 3,
    Restricted = 4,
    Stale = 5,
    Busy = 6,
    Uncertain = 7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub epoch: u64,
    pub publication: u64,
    pub state: State,
    pub mode: u64,
    pub supported: u64,
    pub requestable: u64,
    pub effective: u64,
}

impl Status {
    pub fn observation(epoch: u64, publication: u64, state: State) -> Self {
        let mode = match state {
            State::ReadOnly => 1,
            State::Restricted => 2,
            _ => 0,
        };
        Self {
            epoch,
            publication,
            state,
            mode,
            supported: 0,
            requestable: 0,
            effective: 0,
        }
    }

    pub fn reply(self, id: u64) -> [u8; SIZE] {
        let mut bytes = [0; SIZE];
        put(
            &mut bytes,
            &[
                VERSION,
                id,
                self.state as u64,
                self.epoch,
                self.publication,
                self.mode,
                self.supported,
                self.requestable,
                self.effective,
            ],
        );
        bytes
    }

    pub fn parse(bytes: &[u8], id: u64) -> Option<Self> {
        if bytes.len() != SIZE || id == 0 {
            return None;
        }
        let state = match word(bytes, 2) {
            1 => State::Unknown,
            2 => State::Absent,
            3 => State::ReadOnly,
            4 => State::Restricted,
            5 => State::Stale,
            6 => State::Busy,
            7 => State::Uncertain,
            _ => return None,
        };
        let mut status = Self::observation(word(bytes, 3), word(bytes, 4), state);
        if state == State::Restricted && word(bytes, 5) == 0 {
            status.mode = 0;
        }
        (status.epoch != 0
            && (status.publication == 0) == matches!(state, State::Absent | State::Unknown)
            && bytes == status.reply(id))
        .then_some(status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_request_and_fail_closed_reply() {
        let mut bytes = [0; MAX];
        let len = encode(&mut bytes, 9, PARENT, &[b'/'; 4095]).unwrap();
        assert_eq!(decode(&bytes).unwrap().2.len(), 4095);
        assert!(decode(&bytes[..len - 1]).is_none());
        bytes[0] = 2;
        assert!(decode(&bytes).is_none());
        assert!(!valid(0, TARGET, b"/mnt"));
        assert!(!valid(1, 3, b"/mnt"));
        assert!(!valid(1, TARGET, b"/mnt\0"));
        let status = Status::observation(1, 2, State::Restricted);
        let reply = status.reply(9);
        assert_eq!(Status::parse(&reply, 9), Some(status));
        assert!(Status::parse(&reply, 10).is_none());
        for slot in [0, 2, 3, 4, 5, 6, 7, 8] {
            let mut bad = reply;
            bad[8 * slot] = if slot >= 5 { 1 } else { 0 };
            assert!(Status::parse(&bad, 9).is_none());
        }
    }
}
