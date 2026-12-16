//! Terminal outcome of one `usbblk` request. This is the request lifecycle of
//! `storage_ipc`, not a second one: a slot holds at most one request, which is
//! Queued, then Dispatched, then Terminal. The terminal label is immutable once
//! committed. DMA settlement belongs to the transport and is tracked apart from
//! the logical outcome.
use sunlight_block::contract::{mutation_outcome, Completion, MutationEnd, Operation, Submission};
use sunlight_block::usb_msc::Error;
use sunlight_ipc::usb_storage::{
    BUSY, CANCELLED, INDETERMINATE, OFFLINE, OK, PENDING, SCSI, TIMEOUT, TRANSPORT, UNSUPPORTED,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Queued,
    Dispatched,
    Terminal(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub operation: Operation,
    phase: Phase,
    cancel_requested: bool,
    dma_settled: bool,
}

impl Outcome {
    pub const fn new(operation: Operation) -> Self {
        Self { operation, phase: Phase::Queued, cancel_requested: false, dma_settled: true }
    }

    pub const fn phase(&self) -> Phase {
        self.phase
    }

    /// The IPC label reported by STATUS.
    pub const fn label(&self) -> u64 {
        match self.phase {
            Phase::Terminal(label) => label,
            _ => PENDING,
        }
    }

    pub const fn dma_settled(&self) -> bool {
        self.dma_settled
    }

    /// Hand the request to the transport. Only a queued, uncancelled request
    /// can be dispatched; DMA is owned by the transport from here on.
    pub fn dispatch(&mut self) -> bool {
        if self.phase != Phase::Queued {
            return false;
        }
        self.phase = Phase::Dispatched;
        self.dma_settled = false;
        true
    }

    /// Cancellation receipt. Before dispatch nothing reached the device and the
    /// request ends Cancelled. After dispatch a read's data is suppressed, but a
    /// write or flush keeps its transport-established (possibly indeterminate)
    /// outcome: cancellation never implies the medium is unchanged.
    pub fn cancel(&mut self) -> Option<u64> {
        match self.phase {
            Phase::Queued => self.phase = Phase::Terminal(CANCELLED),
            Phase::Dispatched if self.operation == Operation::Read => {
                self.cancel_requested = true;
                self.phase = Phase::Terminal(CANCELLED);
            }
            Phase::Dispatched => self.cancel_requested = true,
            Phase::Terminal(CANCELLED) => {}
            Phase::Terminal(_) => return None,
        }
        Some(OK)
    }

    /// Commit the transport result exactly once. Later calls change nothing.
    pub fn finish(&mut self, submission: Submission, result: Result<(), Error>) -> u64 {
        if self.phase != Phase::Dispatched {
            return self.label();
        }
        let label = if self.operation == Operation::Read {
            match result {
                Ok(()) => OK,
                Err(Error::Offline) => OFFLINE,
                Err(Error::Timeout) => TIMEOUT,
                Err(Error::Sense(_) | Error::Failed) => SCSI,
                Err(_) => TRANSPORT,
            }
        } else {
            let end = match result {
                Ok(()) => MutationEnd::Completed,
                Err(Error::Sense(sense)) if sense.key == 5 && sense.asc == 0x20 => MutationEnd::Unsupported,
                Err(Error::Sense(_) | Error::Failed) => MutationEnd::DeviceFailed,
                Err(_) => MutationEnd::Unestablished,
            };
            match mutation_outcome(self.operation, submission, end).0 {
                Completion::Completed => OK,
                Completion::Failed => SCSI,
                Completion::Unsupported => UNSUPPORTED,
                Completion::Unavailable => OFFLINE,
                _ => INDETERMINATE,
            }
        };
        self.phase = Phase::Terminal(label);
        label
    }

    /// The transport reports that the controller no longer accesses this
    /// request's DMA. Independent of, and never implied by, the outcome.
    pub fn settle_dma(&mut self) {
        if self.phase != Phase::Queued {
            self.dma_settled = true;
        }
    }

    /// Grant revocation and slot replacement under the existing Busy contract.
    pub fn revoke(&self) -> u64 {
        if self.phase == Phase::Dispatched || !self.dma_settled { BUSY } else { OK }
    }

    /// Terminal ownership can move to the provider quarantine while DMA
    /// stays pinned. The caller must first close transfer admission.
    pub fn unclean_retirement(&self, transfer_closed: bool) -> Result<bool, u64> {
        if !matches!(self.phase, Phase::Terminal(_)) {
            return Err(BUSY);
        }
        if !self.dma_settled && !transfer_closed {
            return Err(sunlight_ipc::usb_storage::FENCED);
        }
        Ok(!self.dma_settled)
    }

    /// No outcome of a write or flush permits automatic resubmission.
    pub fn retry_permitted(&self) -> bool {
        self.operation == Operation::Read && self.phase == Phase::Queued
    }

    /// Data may be published only for a completed read.
    pub fn publishes_data(&self) -> bool {
        self.operation == Operation::Read && self.phase == Phase::Terminal(OK)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sunlight_block::usb_msc::Sense;
    use Operation::*;
    use Submission::*;

    fn dispatched(operation: Operation) -> Outcome {
        let mut outcome = Outcome::new(operation);
        assert!(outcome.dispatch());
        outcome
    }

    #[test]
    fn rejected_or_cancelled_before_submission_is_never_executed() {
        let mut outcome = Outcome::new(Write);
        assert_eq!(outcome.cancel(), Some(OK));
        assert_eq!(outcome.label(), CANCELLED);
        assert!(!outcome.dispatch());
        let mut outcome = dispatched(Write);
        assert_eq!(outcome.finish(NotSubmitted, Err(Error::Offline)), OFFLINE);
        assert!(!outcome.retry_permitted());
    }

    #[test]
    fn failure_after_possible_submission_is_indeterminate() {
        for error in [Error::Transport, Error::Timeout, Error::Stall, Error::Status, Error::Short] {
            for operation in [Write, Flush] {
                let mut outcome = dispatched(operation);
                assert_eq!(outcome.finish(PossiblySubmitted, Err(error)), INDETERMINATE);
                assert!(!outcome.retry_permitted());
                assert!(!outcome.publishes_data());
            }
        }
    }

    #[test]
    fn fence_and_removal_during_hypothetical_write_preserve_uncertainty() {
        let mut fenced = dispatched(Write);
        assert_eq!(fenced.finish(PossiblySubmitted, Err(Error::Transport)), INDETERMINATE);
        let mut removed = dispatched(Write);
        assert_eq!(removed.finish(PossiblySubmitted, Err(Error::Offline)), INDETERMINATE);
        assert_eq!(removed.label(), INDETERMINATE);
    }

    #[test]
    fn late_cancellation_of_a_write_does_not_claim_the_medium_is_unchanged() {
        let mut outcome = dispatched(Write);
        assert_eq!(outcome.cancel(), Some(OK));
        assert_eq!(outcome.label(), PENDING);
        assert_eq!(outcome.finish(PossiblySubmitted, Err(Error::Offline)), INDETERMINATE);
        assert_eq!(outcome.cancel(), None);
        assert_eq!(outcome.label(), INDETERMINATE);
        let mut read = dispatched(Read);
        assert_eq!(read.cancel(), Some(OK));
        assert_eq!(read.finish(PossiblySubmitted, Ok(())), CANCELLED);
        assert!(!read.publishes_data());
    }

    #[test]
    fn late_cancel_and_resource_release_preserve_mutation_results() {
        for (result, expected) in [
            (Ok(()), OK),
            (Err(Error::Failed), SCSI),
            (Err(Error::Timeout), INDETERMINATE),
        ] {
            let mut outcome = dispatched(Write);
            assert_eq!(outcome.cancel(), Some(OK));
            assert_eq!(outcome.revoke(), BUSY);
            assert_eq!(outcome.finish(PossiblySubmitted, result), expected);
            assert_eq!(outcome.revoke(), BUSY);
            outcome.settle_dma();
            assert_eq!(outcome.revoke(), OK);
            assert_eq!(outcome.cancel(), None);
            assert_eq!(outcome.label(), expected);
            assert!(!outcome.retry_permitted());
        }
    }

    #[test]
    fn terminal_outcomes_are_immutable_and_duplicates_ignored() {
        let mut outcome = dispatched(Write);
        assert_eq!(outcome.finish(PossiblySubmitted, Err(Error::Timeout)), INDETERMINATE);
        assert_eq!(outcome.finish(PossiblySubmitted, Ok(())), INDETERMINATE);
        let mut outcome = dispatched(Write);
        assert_eq!(outcome.finish(PossiblySubmitted, Ok(())), OK);
        assert_eq!(outcome.finish(PossiblySubmitted, Err(Error::Transport)), OK);
        assert_eq!(outcome.cancel(), None);
        assert!(!outcome.dispatch());
    }

    #[test]
    fn dma_settlement_is_independent_and_revocation_stays_busy() {
        let mut outcome = dispatched(Write);
        assert_eq!(outcome.revoke(), BUSY);
        assert_eq!(outcome.finish(PossiblySubmitted, Err(Error::Timeout)), INDETERMINATE);
        assert!(!outcome.dma_settled());
        assert_eq!(outcome.revoke(), BUSY);
        outcome.settle_dma();
        assert_eq!(outcome.label(), INDETERMINATE);
        assert_eq!(outcome.revoke(), OK);
        let mut completed = dispatched(Read);
        assert_eq!(completed.finish(PossiblySubmitted, Ok(())), OK);
        assert!(!completed.dma_settled());
        assert!(completed.publishes_data());
    }

    #[test]
    fn flush_failure_is_never_durable_success() {
        let failed = Error::Sense(Sense { key: 4, asc: 0x44, ascq: 0 });
        let unsupported = Error::Sense(Sense { key: 5, asc: 0x20, ascq: 0 });
        let mut outcome = dispatched(Flush);
        assert_eq!(outcome.finish(PossiblySubmitted, Err(failed)), SCSI);
        let mut outcome = dispatched(Flush);
        assert_eq!(outcome.finish(PossiblySubmitted, Err(unsupported)), UNSUPPORTED);
        let mut outcome = dispatched(Flush);
        assert_eq!(outcome.finish(PossiblySubmitted, Err(Error::Timeout)), INDETERMINATE);
    }

    #[test]
    fn read_only_behaviour_unchanged() {
        for (result, label) in [
            (Ok(()), OK),
            (Err(Error::Offline), OFFLINE),
            (Err(Error::Timeout), TIMEOUT),
            (Err(Error::Failed), SCSI),
            (Err(Error::Transport), TRANSPORT),
            (Err(Error::Stall), TRANSPORT),
        ] {
            let mut outcome = dispatched(Read);
            assert_eq!(outcome.finish(PossiblySubmitted, result), label);
        }
        let mut queued = Outcome::new(Read);
        assert!(queued.retry_permitted());
        assert_eq!(queued.cancel(), Some(OK));
        assert_eq!(queued.label(), CANCELLED);
    }
}


#[cfg(test)]
mod unclean_tests {
    use super::*;
    use sunlight_ipc::usb_storage::FENCED;

    #[test]
    fn unclean_retirement_preserves_the_terminal_mutation_and_dma_state() {
        let mut outcome = Outcome::new(Operation::Write);
        assert_eq!(outcome.unclean_retirement(true), Err(BUSY));
        assert!(outcome.dispatch());
        assert_eq!(outcome.unclean_retirement(true), Err(BUSY));
        assert_eq!(outcome.finish(Submission::PossiblySubmitted, Err(Error::Timeout)), INDETERMINATE);
        assert_eq!(outcome.unclean_retirement(false), Err(FENCED));
        assert_eq!(outcome.unclean_retirement(true), Ok(true));
        assert_eq!(outcome.revoke(), BUSY);
        assert!(!outcome.dma_settled());
        assert!(!outcome.retry_permitted());
        assert_eq!(outcome.finish(Submission::PossiblySubmitted, Ok(())), INDETERMINATE);
        outcome.settle_dma();
        assert_eq!(outcome.unclean_retirement(true), Ok(false));
        assert_eq!(outcome.label(), INDETERMINATE);
    }
}
