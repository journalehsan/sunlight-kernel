//! Shutdown only, for the audited Q35/TCG polling profile. HCRST in
//! QEMU 11.1.4 synchronously disables every slot, cancels and unmaps
//! async packets and destroys endpoint timers before returning.
use crate::request_outcome::Outcome;
use sunlight_block::contract::Operation;
use sunlight_ipc::usb_storage::INDETERMINATE;

// BAR-relative registers in the checked QEMU layout. The existing wait
// helper takes operational offsets relative to USBCMD.
const COMMAND: usize = 0x40;
const STATUS: usize = COMMAND + 4;
const INTERRUPTER: usize = 0x1020;
const HALTED: u32 = 1;
const RESET: u32 = 1 << 1;
const NOT_READY: u32 = 1 << 11;
const EVENT_AND_PORT_CHANGE: u32 = (1 << 3) | (1 << 4);

pub trait Controller {
    fn read(&self, offset: usize) -> u32;
    fn command(&mut self, value: u32);
    fn wait(&self, offset: usize, mask: u32, set: bool) -> bool;
    fn fence(&mut self, verify_only: bool) -> bool;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    State,
    Halt,
    Pci,
    Reset,
    Rings,
}

pub fn prepare(hw: &mut impl Controller, outcome: &mut Outcome) -> Result<(), Failure> {
    if outcome.operation != Operation::Write || outcome.label() != INDETERMINATE {
        return Err(Failure::State);
    }
    if outcome.dma_settled() {
        return Ok(());
    }
    // The driver never enabled INTE or interrupter delivery. IP may be
    // pending from a late event. Discard it with the old event ring.
    if hw.read(COMMAND) != 1
        || hw.read(STATUS) & !EVENT_AND_PORT_CHANGE != 0
        || hw.read(INTERRUPTER) & !1 != 0
    {
        return Err(Failure::State);
    }
    hw.command(0);
    if !hw.wait(4, HALTED, true)
        || hw.read(COMMAND) != 0
        || hw.read(STATUS) & !EVENT_AND_PORT_CHANGE != 1
    {
        return Err(Failure::Halt);
    }
    if !hw.fence(false) {
        return Err(Failure::Pci);
    }
    hw.command(RESET);
    if !hw.wait(0, RESET, false)
        || !hw.wait(4, NOT_READY, false)
        || hw.read(COMMAND) != 0
        || hw.read(STATUS) != 1
    {
        return Err(Failure::Reset);
    }
    // CRCR, DCBAAP, CONFIG, then IMAN, IMOD, ERSTSZ, ERSTBA and ERDP.
    if [0x58, 0x5c, 0x70, 0x74, 0x78]
        .into_iter()
        .any(|r| hw.read(r) != 0)
        || (0..16).any(|i| {
            [0, 4, 8, 16, 20, 24, 28]
                .into_iter()
                .any(|r| hw.read(INTERRUPTER + 32 * i + r) != 0)
        })
    {
        return Err(Failure::Rings);
    }
    if !hw.fence(true) {
        return Err(Failure::Pci);
    }
    outcome.settle_dma();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;
    use sunlight_block::{contract::Submission, usb_msc::Error};
    use sunlight_ipc::usb_storage::BUSY;

    #[derive(Default)]
    struct Registers {
        writes: Vec<u32>,
        timeout: Option<usize>,
        stale: Option<usize>,
        pci_failure: Option<bool>,
        pending_interrupt: bool,
    }

    impl Controller for Registers {
        fn read(&self, offset: usize) -> u32 {
            match (self.writes.as_slice(), offset) {
                ([], 0x40) => 1,
                ([], 0x44) => 8,
                ([0], 0x44) => 9,
                ([] | [0], 0x1020) => if self.pending_interrupt { 3 } else { 1 },
                (_, r) if self.stale == Some(r) => u32::MAX,
                (_, 0x44) => 1,
                _ => 0,
            }
        }
        fn wait(&self, _: usize, _: u32, _: bool) -> bool {
            self.timeout != Some(self.writes.len())
        }
        fn command(&mut self, cmd: u32) {
            self.writes.push(cmd)
        }
        fn fence(&mut self, verify: bool) -> bool {
            assert_eq!(self.writes.len(), if verify { 2 } else { 1 });
            self.pci_failure != Some(verify)
        }
    }

    fn uncertain() -> Outcome {
        let mut request = Outcome::new(Operation::Write);
        assert!(request.dispatch());
        assert_eq!(
            request.finish(Submission::PossiblySubmitted, Err(Error::Timeout)),
            INDETERMINATE
        );
        assert_eq!(request.unclean_retirement(true), Ok(true));
        request
    }

    #[test]
    fn late_completion_and_duplicate_preparation_cannot_change_failed_write() {
        let mut request = uncertain();
        let mut hw = Registers::default();
        assert_eq!(
            request.finish(Submission::PossiblySubmitted, Ok(())),
            INDETERMINATE
        );
        assert_eq!(request.revoke(), BUSY);
        assert_eq!(prepare(&mut hw, &mut request), Ok(()));
        assert_eq!(prepare(&mut hw, &mut request), Ok(()));
        assert_eq!(hw.writes, [0, 2]);
        assert_eq!(request.unclean_retirement(true), Ok(false));
        assert_eq!(request.label(), INDETERMINATE);
        assert!(!request.retry_permitted());
    }

    #[test]
    fn detached_write_needs_the_entire_shutdown_proof() {
        for failed in [true, false] {
            let mut request = Outcome::new(Operation::Write);
            assert!(request.dispatch());
            assert_eq!(
                request.finish(Submission::PossiblySubmitted, Err(Error::Offline)),
                INDETERMINATE
            );
            assert_eq!(request.unclean_retirement(true), Ok(true));
            let mut hw = Registers {
                pci_failure: failed.then_some(true),
                ..Registers::default()
            };
            assert_eq!(prepare(&mut hw, &mut request).is_err(), failed);
            assert_eq!(request.unclean_retirement(true), Ok(failed));
            assert_eq!(request.label(), INDETERMINATE);
            assert!(!request.retry_permitted());
        }
    }

    #[test]
    fn other_requests_never_start_terminal_shutdown() {
        let mut hw = Registers::default();
        for op in [Operation::Read, Operation::Flush] {
            let mut request = Outcome::new(op);
            assert!(request.dispatch());
            request.finish(Submission::PossiblySubmitted, Err(Error::Timeout));
            assert_eq!(prepare(&mut hw, &mut request), Err(Failure::State));
            assert!(!request.dma_settled());
        }
        assert!(hw.writes.is_empty());
    }

    #[test]
    fn pending_interrupt_blocks_settlement_without_dma_claim() {
        let mut request = uncertain();
        let mut hw = Registers {
            pending_interrupt: true,
            ..Default::default()
        };
        assert_eq!(prepare(&mut hw, &mut request), Err(Failure::State));
        assert!(hw.writes.is_empty());
        assert!(!request.dma_settled());
        assert_eq!(request.label(), INDETERMINATE);
        assert_eq!(request.unclean_retirement(true), Ok(true));
    }

    #[test]
    fn successful_settlement_keeps_indeterminate_outcome_immutable() {
        let mut request = uncertain();
        let mut hw = Registers::default();
        assert_eq!(prepare(&mut hw, &mut request), Ok(()));
        assert!(request.dma_settled());
        assert_eq!(request.label(), INDETERMINATE);
        // A late completion after settlement cannot rewrite the terminal outcome.
        assert_eq!(
            request.finish(Submission::PossiblySubmitted, Ok(())),
            INDETERMINATE
        );
        assert!(!request.retry_permitted());
        // A second preparation is a no-op because DMA is already settled.
        assert_eq!(prepare(&mut hw, &mut request), Ok(()));
        assert_eq!(hw.writes, [0, 2]);
    }

    #[test]
    fn halt_timeout_never_requests_reset_or_settles_dma() {
        let mut request = uncertain();
        let mut hw = Registers {
            timeout: Some(1),
            ..Default::default()
        };
        assert_eq!(prepare(&mut hw, &mut request), Err(Failure::Halt));
        assert_eq!(hw.writes, [0]);
        assert_eq!(request.unclean_retirement(true), Ok(true));
        assert_eq!(request.revoke(), BUSY);
    }

    #[test]
    fn missing_reset_pci_or_ring_proof_keeps_shutdown_blocked() {
        for mut hw in [
            Registers {
                timeout: Some(2),
                ..Default::default()
            },
            Registers {
                pci_failure: Some(false),
                ..Default::default()
            },
            Registers {
                pci_failure: Some(true),
                ..Default::default()
            },
            Registers {
                stale: Some(0x70),
                ..Default::default()
            },
            Registers {
                stale: Some(0x58),
                ..Default::default()
            },
            Registers {
                stale: Some(0x121c),
                ..Default::default()
            },
            Registers {
                stale: Some(0x1020),
                ..Default::default()
            },
        ] {
            let mut request = uncertain();
            assert!(prepare(&mut hw, &mut request).is_err());
            assert_eq!(request.label(), INDETERMINATE);
            assert_eq!(request.revoke(), BUSY);
            assert_eq!(request.unclean_retirement(true), Ok(true));
        }
    }
}
