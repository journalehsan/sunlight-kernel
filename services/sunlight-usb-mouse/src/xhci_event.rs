//! Decoding and lifetime rules shared by the xHCI transfer paths.
//!
//! A Transfer Event carries the slot, endpoint and either the address of the
//! TD that produced it or, when the TD ends in an Event Data TRB, the Event
//! Data value. The controller does not supply a software generation. Every
//! transfer TD therefore ends in an Event Data TRB whose value is a monotonic
//! software tag. A completion is accepted only when the tag matches the TD
//! currently outstanding on that endpoint.

pub const TRANSFER_EVENT: u32 = 32;
pub const EVENT_DATA_FLAG: u32 = 1 << 2;
pub const EVENT_DATA_TRB: u32 = 7;
pub const COMPLETION_SUCCESS: u8 = 1;
pub const COMPLETION_STALL: u8 = 6;
pub const COMPLETION_SHORT_PACKET: u8 = 13;
pub const COMPLETION_STOPPED: u8 = 26;

/// Match a completion that carries an Event Data tag.
pub fn tagged_transfer_matches(
    control: u32,
    parameter: u64,
    slot: u8,
    endpoint: u8,
    tag: u64,
) -> bool {
    (control >> 10) & 0x3f == TRANSFER_EVENT
        && control & EVENT_DATA_FLAG != 0
        && parameter != 0
        && control >> 24 == u32::from(slot)
        && (control >> 16) & 0x1f == u32::from(endpoint)
        && parameter == tag
}

/// Match an error completion that a controller reports at the TD's own TRB
/// address. This form has no Event Data field, so callers must also require
/// that the ring has not reused addresses.
pub fn pointer_transfer_matches(
    control: u32,
    parameter: u64,
    slot: u8,
    endpoint: u8,
    addresses: &[u64],
) -> bool {
    (control >> 10) & 0x3f == TRANSFER_EVENT
        && control & EVENT_DATA_FLAG == 0
        && control >> 24 == u32::from(slot)
        && (control >> 16) & 0x1f == u32::from(endpoint)
        && addresses.contains(&parameter)
}

pub fn completion_code(status: u32) -> u8 {
    (status >> 24) as u8
}

pub fn is_error_completion(status: u32) -> bool {
    !matches!(
        completion_code(status),
        COMPLETION_SUCCESS | COMPLETION_SHORT_PACKET | COMPLETION_STOPPED
    )
}

pub fn is_stopped_completion(control: u32, status: u32) -> bool {
    (control >> 10) & 0x3f == TRANSFER_EVENT && completion_code(status) == COMPLETION_STOPPED
}

/// Event Data completions report the transferred length, not a residual.
pub fn event_data_length(status: u32) -> usize {
    (status & 0x00ff_ffff) as usize
}

pub fn transfer_length(requested: usize, event_status: u32) -> Option<usize> {
    requested.checked_sub((event_status & 0x00ff_ffff) as usize)
}

/// Monotonic software identity carried in an Event Data TRB. Zero is never
/// issued and exhaustion is reported rather than wrapping.
#[derive(Default)]
pub struct TransferTags(u64);

impl TransferTags {
    pub fn next(&mut self) -> Option<u64> {
        if self.0 == u64::MAX {
            return None;
        }
        self.0 += 1;
        Some(self.0)
    }
}

/// Bounded pool of 1 KiB replacement rings. Each binding consumes four banks;
/// once the pool is empty the controller is fenced instead of reusing a
/// retired bank.
pub struct ReplacementRings(u8);

impl Default for ReplacementRings {
    fn default() -> Self {
        Self(0)
    }
}

impl ReplacementRings {
    pub const BANKS: u8 = 28;
    pub const BINDING_BANKS: u8 = 4;

    pub fn allocate_binding(&mut self) -> Option<usize> {
        if self.0.checked_add(Self::BINDING_BANKS)? > Self::BANKS {
            return None;
        }
        let offset = 0x9000 + usize::from(self.0) * 1024;
        self.0 += Self::BINDING_BANKS;
        Some(offset)
    }

    pub fn used(&self) -> u8 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tagged(slot: u8, endpoint: u8, tag: u64) -> (u32, u64) {
        (
            (TRANSFER_EVENT << 10) | EVENT_DATA_FLAG | (u32::from(endpoint) << 16)
                | (u32::from(slot) << 24),
            tag,
        )
    }

    fn pointer(slot: u8, endpoint: u8, address: u64) -> (u32, u64) {
        (
            (TRANSFER_EVENT << 10) | (u32::from(endpoint) << 16) | (u32::from(slot) << 24),
            address,
        )
    }

    fn status(code: u8) -> u32 {
        u32::from(code) << 24
    }

    #[test]
    fn completion_requires_event_data_tag_and_current_slot_endpoint() {
        let (control, tag) = tagged(3, 3, 0x1122_3344_5566_7788);
        assert!(tagged_transfer_matches(control, tag, 3, 3, tag));
        assert!(!tagged_transfer_matches(control, tag, 2, 3, tag));
        assert!(!tagged_transfer_matches(control, tag, 3, 1, tag));
        assert!(!tagged_transfer_matches(control, tag, 3, 3, tag + 1));
        assert!(!tagged_transfer_matches(control, 0, 3, 3, 0));
        assert!(!tagged_transfer_matches(control | (1 << 10), tag, 3, 3, tag));
    }

    #[test]
    fn pointer_errors_require_an_address_in_the_current_td() {
        let (control, address) = pointer(3, 3, 0x10ca_4e0);
        assert!(pointer_transfer_matches(
            control,
            address,
            3,
            3,
            &[0x10ca_4e0, 0x10ca_4f0]
        ));
        assert!(!pointer_transfer_matches(
            control,
            address,
            3,
            3,
            &[0x10ca_500]
        ));
        assert!(!pointer_transfer_matches(
            control | EVENT_DATA_FLAG,
            address,
            3,
            3,
            &[address]
        ));
        assert!(is_error_completion(status(COMPLETION_STALL)));
    }

    #[test]
    fn stopped_and_success_events_are_not_error_completions() {
        let (control, _) = pointer(3, 3, 0x1000);
        assert!(is_stopped_completion(control, status(COMPLETION_STOPPED)));
        assert!(!is_error_completion(status(COMPLETION_STOPPED)));
        assert!(!is_error_completion(status(COMPLETION_SUCCESS)));
        assert!(!is_error_completion(status(COMPLETION_SHORT_PACKET)));
        assert!(is_error_completion(status(COMPLETION_STALL)));
    }

    #[test]
    fn event_data_length_is_actual_and_residual_is_rejected_when_impossible() {
        assert_eq!(event_data_length((13 << 24) | 1024), 1024);
        assert_eq!(transfer_length(4, (13 << 24) | 1), Some(3));
        assert_eq!(transfer_length(4, (13 << 24) | 5), None);
    }

    #[test]
    fn tags_are_monotonic_nonzero_and_bounded() {
        let mut tags = TransferTags::default();
        assert_eq!(tags.next(), Some(1));
        assert_eq!(tags.next(), Some(2));
        tags.0 = u64::MAX - 1;
        assert_eq!(tags.next(), Some(u64::MAX));
        assert_eq!(tags.next(), None);
    }

    #[test]
    fn replacement_bank_pool_is_finite_and_never_wraps() {
        let mut pool = ReplacementRings::default();
        let mut bases = [0; 7];
        for base in &mut bases {
            *base = pool.allocate_binding().unwrap();
        }
        assert_eq!(
            bases,
            [0x9000, 0xa000, 0xb000, 0xc000, 0xd000, 0xe000, 0xf000]
        );
        assert!(pool.allocate_binding().is_none());
        for _ in 0..256 {
            assert!(pool.allocate_binding().is_none());
        }
        assert_eq!(pool.used(), ReplacementRings::BANKS);
    }

    #[derive(PartialEq, Debug, Copy, Clone)]
    enum Outcome {
        Pending,
        Success,
        Cancelled,
        Offline,
    }

    struct Ring {
        reused: bool,
    }

    struct Request {
        tag: u64,
        td: u64,
        outcome: Outcome,
        hardware_live: bool,
        retired: bool,
        fenced: bool,
        publications: usize,
        payload: u8,
    }

    impl Request {
        fn new(tag: u64, td: u64) -> Self {
            Self {
                tag,
                td,
                outcome: Outcome::Pending,
                hardware_live: true,
                retired: false,
                fenced: false,
                publications: 0,
                payload: 0,
            }
        }

        fn finish(&mut self, outcome: Outcome) {
            if self.outcome == Outcome::Pending {
                self.outcome = outcome;
                self.publications += 1;
            }
        }

        fn accept(
            &mut self,
            ring: &Ring,
            control: u32,
            parameter: u64,
            status: u32,
            endpoint: u8,
        ) -> bool {
            if self.retired || self.fenced || !self.hardware_live {
                return false;
            }
            if tagged_transfer_matches(control, parameter, 3, endpoint, self.tag) {
                self.hardware_live = false;
                if self.outcome == Outcome::Pending {
                    self.payload = 42;
                    self.finish(Outcome::Success);
                }
                return true;
            }
            if pointer_transfer_matches(control, parameter, 3, endpoint, &[self.td])
                && is_error_completion(status)
            {
                if ring.reused {
                    self.fenced = true;
                    return false;
                }
                self.hardware_live = false;
                self.finish(Outcome::Offline);
                return true;
            }
            false
        }

        fn reclaimable(&self) -> bool {
            self.retired && !self.hardware_live && !self.fenced
        }
    }

    fn success(tag: u64) -> (u32, u64, u32, u8) {
        let (control, parameter) = tagged(3, 3, tag);
        (control, parameter, status(COMPLETION_SUCCESS), 3)
    }

    #[test]
    fn late_completion_after_cancellation_cannot_change_terminal_outcome() {
        let ring = Ring { reused: true };
        let mut request = Request::new(1, 0x1000);
        request.finish(Outcome::Cancelled);
        assert!(request.hardware_live);
        let (control, parameter, code, endpoint) = success(1);
        assert!(request.accept(&ring, control, parameter, code, endpoint));
        assert_eq!(
            (request.outcome, request.publications),
            (Outcome::Cancelled, 1)
        );
        assert!(!request.hardware_live);
        assert!(!request.reclaimable());
        request.retired = true;
        assert!(request.reclaimable());
    }

    #[test]
    fn late_completion_after_removal_does_not_revive_authority() {
        let ring = Ring { reused: true };
        let mut request = Request::new(7, 0x1000);
        request.finish(Outcome::Offline);
        request.retired = true;
        let (control, parameter, code, endpoint) = success(7);
        assert!(!request.accept(&ring, control, parameter, code, endpoint));
        assert_eq!(request.outcome, Outcome::Offline);
        assert_eq!(request.publications, 1);
    }

    #[test]
    fn late_completion_after_endpoint_retirement_is_rejected() {
        let ring = Ring { reused: true };
        let mut request = Request::new(9, 0x1000);
        request.retired = true;
        let (control, parameter, code, endpoint) = success(9);
        assert!(!request.accept(&ring, control, parameter, code, endpoint));
        assert_eq!(request.outcome, Outcome::Pending);
        assert_eq!(request.publications, 0);
    }

    #[test]
    fn completion_for_retired_ring_and_reused_slot_endpoint_address_is_rejected() {
        let ring = Ring { reused: true };
        let mut old = Request::new(11, 0x3000);
        old.retired = true;
        let mut replacement = Request::new(12, 0x3000);
        let (control, parameter, code, endpoint) = success(11);
        assert!(!replacement.accept(&ring, control, parameter, code, endpoint));
        assert_eq!(replacement.outcome, Outcome::Pending);
        assert_eq!(replacement.publications, 0);
        let (control, parameter, code, endpoint) = success(12);
        assert!(replacement.accept(&ring, control, parameter, code, endpoint));
        assert_eq!(replacement.payload, 42);
        assert_eq!(replacement.publications, 1);
    }

    #[test]
    fn reused_dma_address_alone_cannot_complete_a_replacement_request() {
        let ring = Ring { reused: true };
        let mut old = Request::new(20, 0x1000);
        old.retired = true;
        let mut replacement = Request::new(21, 0x2000);
        let mut page = [0xa5; 16];
        let (control, parameter, code, endpoint) = success(20);
        assert!(!replacement.accept(&ring, control, parameter, code, endpoint));
        assert_eq!(page, [0xa5; 16]);
        assert_eq!(replacement.outcome, Outcome::Pending);
        page.fill(42);
        let (control, parameter, code, endpoint) = success(21);
        assert!(replacement.accept(&ring, control, parameter, code, endpoint));
        assert_eq!(replacement.payload, page[0]);
    }

    #[test]
    fn duplicate_completion_publishes_once() {
        let ring = Ring { reused: true };
        let mut request = Request::new(31, 0x1000);
        let (control, parameter, code, endpoint) = success(31);
        assert!(request.accept(&ring, control, parameter, code, endpoint));
        assert!(!request.accept(&ring, control, parameter, code, endpoint));
        assert_eq!(request.publications, 1);
        assert_eq!(request.outcome, Outcome::Success);
    }

    #[test]
    fn invalid_pointer_and_unrelated_active_request_are_rejected() {
        let ring = Ring { reused: true };
        let mut request = Request::new(41, 0x1000);
        let (control, _) = tagged(3, 3, 41);
        assert!(!request.accept(&ring, control, 0, status(COMPLETION_SUCCESS), 3));
        assert!(!request.accept(&ring, control | (1 << 10), 41, status(COMPLETION_SUCCESS), 3));
        let (control, parameter, code, endpoint) = success(42);
        assert!(!request.accept(&ring, control, parameter, code, endpoint));
        assert_eq!(request.outcome, Outcome::Pending);
    }

    #[test]
    fn stale_controller_generation_and_fenced_controller_are_rejected() {
        let ring = Ring { reused: true };
        let mut request = Request::new(51, 0x1000);
        let (control, parameter, code, endpoint) = success(50);
        assert!(!request.accept(&ring, control, parameter, code, endpoint));
        request.fenced = true;
        let (control, parameter, code, endpoint) = success(51);
        assert!(!request.accept(&ring, control, parameter, code, endpoint));
        assert_eq!(request.outcome, Outcome::Pending);
    }

    #[test]
    fn error_after_ring_reuse_fences_instead_of_completing() {
        let ring = Ring { reused: true };
        let mut request = Request::new(61, 0x1000);
        let (control, address) = pointer(3, 3, 0x1000);
        assert!(!request.accept(
            &ring,
            control,
            address,
            status(COMPLETION_STALL),
            3
        ));
        assert!(request.fenced);
        assert_eq!(request.outcome, Outcome::Pending);
        assert!(!request.reclaimable());
    }

    #[test]
    fn reclamation_requires_retirement_and_hardware_settlement() {
        let mut request = Request::new(71, 0x1000);
        request.finish(Outcome::Cancelled);
        assert!(!request.reclaimable());
        request.hardware_live = false;
        assert!(!request.reclaimable());
        request.retired = true;
        assert!(request.reclaimable());
        request.fenced = true;
        assert!(!request.reclaimable());
    }

    #[test]
    fn unsettled_resource_stays_quarantined() {
        let mut request = Request::new(81, 0x1000);
        request.retired = true;
        assert!(!request.reclaimable());
        request.finish(Outcome::Offline);
        assert!(!request.reclaimable());
        request.hardware_live = false;
        assert!(request.reclaimable());
    }
}
