use crate::sched::deadline::{Deadline, Entry, Kind};
use sunlight_ipc::IpcReceiveError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Wait<Message> {
    pub token: u64,
    pub endpoint: u32,
    pub deadline: Deadline,
    pub generation: u64,
    pub result: Option<Result<Message, IpcReceiveError>>,
}

impl<Message> Wait<Message> {
    pub fn pending_for(&self, endpoint: u32) -> bool {
        self.result.is_none() && self.endpoint == endpoint
    }

    pub fn matches_entry(&self, entry: Entry) -> bool {
        entry.kind == Kind::IpcReceive(self.endpoint)
            && self.result.is_none()
            && self.generation == entry.generation
            && self.deadline == entry.deadline
    }

    pub fn complete(&mut self, result: Result<Message, IpcReceiveError>) -> bool {
        if self.result.is_some() {
            return false;
        }
        self.result = Some(result);
        true
    }
}
