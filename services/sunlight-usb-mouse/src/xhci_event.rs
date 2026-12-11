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
pub const COMPLETION_DATA_BUFFER_ERROR: u8 = 2;
pub const COMPLETION_TRANSACTION_ERROR: u8 = 4;
pub const COMPLETION_STALL: u8 = 6;
pub const COMPLETION_SHORT_PACKET: u8 = 13;
pub const COMPLETION_STOPPED: u8 = 26;
pub const COMPLETION_STOPPED_LENGTH_INVALID: u8 = 27;
pub const COMPLETION_STOPPED_SHORT_PACKET: u8 = 28;
pub const ENDPOINT_HALTED: u32 = 2;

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
        COMPLETION_SUCCESS
            | COMPLETION_SHORT_PACKET
            | COMPLETION_STOPPED
            | COMPLETION_STOPPED_LENGTH_INVALID
            | COMPLETION_STOPPED_SHORT_PACKET
    )
}

pub fn is_stopped_completion(control: u32, status: u32) -> bool {
    (control >> 10) & 0x3f == TRANSFER_EVENT
        && matches!(
            completion_code(status),
            COMPLETION_STOPPED | COMPLETION_STOPPED_LENGTH_INVALID | COMPLETION_STOPPED_SHORT_PACKET
        )
}

/// Event Data completions report the transferred length, not a residual.
pub fn event_data_length(status: u32) -> usize {
    (status & 0x00ff_ffff) as usize
}

pub fn transfer_length(requested: usize, event_status: u32) -> Option<usize> {
    requested.checked_sub((event_status & 0x00ff_ffff) as usize)
}

/// The single transfer descriptor a synchronous waiter has outstanding on
/// one endpoint. `addresses` are its TRB addresses; `addresses_reused` is
/// true once the producer ring has wrapped, so an address may also name an
/// earlier TD of the same live ring.
pub struct Outstanding<'a> {
    pub slot: u8,
    pub endpoint: u8,
    pub tag: u64,
    pub addresses: &'a [u64],
    pub addresses_reused: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    /// The outstanding TD's own Event Data tag reported Success or Short
    /// Packet. `length` is the Event Data Transfer Length Accumulator.
    Complete { code: u8, length: usize },
    /// The TD terminated with an error that is attributable to it.
    Failed { code: u8 },
    /// A pointer-only error at an address the wrapped ring has reused. It
    /// names the outstanding TD only if the endpoint context independently
    /// shows that endpoint halted on that TD; see `halt_confirms`.
    Unconfirmed { code: u8 },
    /// Not attributable to the outstanding TD; it changes no request state.
    Ignore,
    /// Attributable only by an address that may belong to another TD, or a
    /// pointer-only success that these TDs never request. The endpoint's
    /// hardware state is unknown and its DMA must stay reserved.
    Fence,
}

/// Correlate one Transfer Event with the outstanding TD.
///
/// Only an Event Data tag can establish success. Every TD ends in an Event
/// Data TRB with IOC and no earlier TRB requests IOC or ISP, so an ED=0
/// success or short packet is outside the contract and fences. Stops are
/// never requested while a waiter is outstanding; they cannot complete it.
/// The Event Ring cycle bit is never used as transfer identity.
pub fn classify(control: u32, parameter: u64, status: u32, td: &Outstanding<'_>) -> Disposition {
    let code = completion_code(status);
    if tagged_transfer_matches(control, parameter, td.slot, td.endpoint, td.tag) {
        return match code {
            COMPLETION_SUCCESS | COMPLETION_SHORT_PACKET => Disposition::Complete {
                code,
                length: event_data_length(status),
            },
            _ => Disposition::Failed { code },
        };
    }
    if is_stopped_completion(control, status)
        || !pointer_transfer_matches(control, parameter, td.slot, td.endpoint, td.addresses)
    {
        return Disposition::Ignore;
    }
    if !is_error_completion(status) {
        return Disposition::Fence;
    }
    if td.addresses_reused {
        return Disposition::Unconfirmed { code };
    }
    Disposition::Failed { code }
}

/// Whether the output endpoint context proves that the endpoint halted on
/// the outstanding TD: state Halted and a TR Dequeue Pointer within the TD
/// whose DCS equals the cycle the TD was published with in this pass. The
/// controller dequeued past an earlier TD at the same address, and the
/// driver recovered every earlier halt before submitting again, so a stale
/// event cannot leave the live endpoint halted on these TRBs.
pub fn halt_confirms(context_state: u32, context_dequeue: u64, td: &Outstanding<'_>, cycle: bool) -> bool {
    context_state & 7 == ENDPOINT_HALTED
        && td.addresses.contains(&(context_dequeue & !0xf))
        && context_dequeue & 1 == u64::from(cycle)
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

    /// A request driven only by the production `classify`/`halt_confirms`
    /// contract, with a DMA page and an immutable terminal outcome.
    struct Live {
        tag: u64,
        addresses: [u64; 2],
        reused: bool,
        cycle: bool,
        outcome: Option<Disposition>,
        publications: usize,
        fenced: bool,
        cancelled: bool,
        dma_reserved: bool,
        page: [u8; 4],
    }

    impl Live {
        fn new(tag: u64, first: u64, reused: bool) -> Self {
            Self {
                tag,
                addresses: [first, first + 16],
                reused,
                cycle: !reused,
                outcome: None,
                publications: 0,
                fenced: false,
                cancelled: false,
                dma_reserved: true,
                page: [0; 4],
            }
        }

        fn td(&self) -> Outstanding<'_> {
            Outstanding {
                slot: 3,
                endpoint: 3,
                tag: self.tag,
                addresses: &self.addresses,
                addresses_reused: self.reused,
            }
        }

        fn deliver(&mut self, control: u32, parameter: u64, status: u32, context: (u32, u64)) -> Disposition {
            if self.fenced {
                return Disposition::Ignore;
            }
            let mut disposition = classify(control, parameter, status, &self.td());
            if let Disposition::Unconfirmed { code } = disposition {
                disposition = if halt_confirms(context.0, context.1, &self.td(), self.cycle) {
                    Disposition::Failed { code }
                } else {
                    Disposition::Fence
                };
            }
            match disposition {
                Disposition::Complete { .. } | Disposition::Failed { .. } => {
                    if self.outcome.is_none() && !self.cancelled {
                        self.outcome = Some(disposition);
                        self.publications += 1;
                        if matches!(disposition, Disposition::Complete { .. }) {
                            self.page = [0x5a; 4];
                        }
                    }
                    self.dma_reserved = false;
                }
                Disposition::Fence => self.fenced = true,
                _ => {}
            }
            disposition
        }

        fn reclaim(&mut self) -> bool {
            !self.dma_reserved && !self.fenced
        }
    }

    const IDLE: (u32, u64) = (1, 0);
    const OLD_TRB: u64 = 0x10c_a900;

    fn ptr_event(code: u8) -> (u32, u64, u32) {
        let (control, parameter) = pointer(3, 3, OLD_TRB);
        (control, parameter, status(code) | 1024)
    }

    #[test]
    fn valid_tagged_completion_reports_event_data_length_not_residual() {
        let mut live = Live::new(0x200, OLD_TRB, true);
        let (control, parameter) = tagged(3, 3, 0x200);
        assert_eq!(
            live.deliver(control, parameter, status(COMPLETION_SUCCESS) | 1024, IDLE),
            Disposition::Complete { code: COMPLETION_SUCCESS, length: 1024 }
        );
        assert!(live.reclaim());
    }

    #[test]
    fn wrong_tag_old_tag_and_wrong_slot_or_endpoint_after_wrap_are_ignored() {
        let mut live = Live::new(0x200, OLD_TRB, true);
        for (slot, endpoint, tag) in [(3, 3, 0x201), (3, 3, 0x1ff), (3, 3, 0x80), (2, 3, 0x200), (3, 4, 0x200)] {
            let (control, parameter) = tagged(slot, endpoint, tag);
            assert_eq!(
                live.deliver(control, parameter, status(COMPLETION_SUCCESS) | 1024, IDLE),
                Disposition::Ignore
            );
        }
        assert_eq!((live.outcome, live.page, live.dma_reserved), (None, [0; 4], true));
        assert!(!live.reclaim());
    }

    #[test]
    fn duplicate_tagged_completion_cannot_republish() {
        let mut live = Live::new(0x200, OLD_TRB, true);
        let (control, parameter) = tagged(3, 3, 0x200);
        live.deliver(control, parameter, status(COMPLETION_SUCCESS) | 1024, IDLE);
        live.deliver(control, parameter, status(COMPLETION_SHORT_PACKET) | 3, IDLE);
        assert_eq!(live.publications, 1);
        assert_eq!(live.outcome, Some(Disposition::Complete { code: COMPLETION_SUCCESS, length: 1024 }));
    }

    #[test]
    fn delayed_untagged_success_and_short_packet_at_reused_address_fence() {
        for code in [COMPLETION_SUCCESS, COMPLETION_SHORT_PACKET] {
            for reused in [false, true] {
                let mut live = Live::new(0x200, OLD_TRB, reused);
                let (control, parameter, status) = ptr_event(code);
                assert_eq!(live.deliver(control, parameter, status, IDLE), Disposition::Fence);
                assert_eq!((live.outcome, live.page), (None, [0; 4]));
                assert!(live.dma_reserved && !live.reclaim());
            }
        }
    }

    #[test]
    fn delayed_untagged_error_at_reused_address_fences_without_halt_witness() {
        for code in [COMPLETION_STALL, COMPLETION_TRANSACTION_ERROR, COMPLETION_DATA_BUFFER_ERROR] {
            let mut live = Live::new(0x200, OLD_TRB, true);
            let (control, parameter, status) = ptr_event(code);
            assert_eq!(live.deliver(control, parameter, status, IDLE), Disposition::Fence);
            assert_eq!(live.outcome, None);
            assert!(!live.reclaim());
        }
        let mut live = Live::new(0x200, OLD_TRB, true);
        let (control, parameter, status) = ptr_event(COMPLETION_STALL);
        let wrong_cycle = (ENDPOINT_HALTED, OLD_TRB | 1);
        assert_eq!(live.deliver(control, parameter, status, wrong_cycle), Disposition::Fence);
        let mut live = Live::new(0x200, OLD_TRB, true);
        let elsewhere = (ENDPOINT_HALTED, 0x10c_a800);
        assert_eq!(live.deliver(control, parameter, status, elsewhere), Disposition::Fence);
    }

    #[test]
    fn legitimate_stall_on_live_wrapped_ring_is_attributed_and_recoverable() {
        let mut live = Live::new(0x200, OLD_TRB, true);
        let (control, parameter, code) = ptr_event(COMPLETION_STALL);
        let halted_here = (ENDPOINT_HALTED, OLD_TRB);
        assert_eq!(
            live.deliver(control, parameter, code, halted_here),
            Disposition::Failed { code: COMPLETION_STALL }
        );
        assert!(!live.fenced && live.reclaim());
        let mut fresh = Live::new(0x10, 0x2000, false);
        let (control, _) = pointer(3, 3, 0x2010);
        assert_eq!(
            fresh.deliver(control, 0x2010, status(COMPLETION_STALL), IDLE),
            Disposition::Failed { code: COMPLETION_STALL }
        );
    }

    #[test]
    fn legitimate_short_packet_uses_tag_and_event_data_length() {
        let mut live = Live::new(0x200, OLD_TRB, true);
        let (control, parameter) = tagged(3, 3, 0x200);
        assert_eq!(
            live.deliver(control, parameter, status(COMPLETION_SHORT_PACKET) | 13, IDLE),
            Disposition::Complete { code: COMPLETION_SHORT_PACKET, length: 13 }
        );
    }

    #[test]
    fn stopped_events_never_complete_or_fence() {
        for code in [COMPLETION_STOPPED, COMPLETION_STOPPED_LENGTH_INVALID, COMPLETION_STOPPED_SHORT_PACKET] {
            let mut live = Live::new(0x200, OLD_TRB, true);
            let (control, parameter, status) = ptr_event(code);
            assert_eq!(live.deliver(control, parameter, status, IDLE), Disposition::Ignore);
            assert!(!live.fenced && live.outcome.is_none() && live.dma_reserved);
        }
    }

    #[test]
    fn completion_after_cancellation_settles_dma_without_changing_outcome() {
        let mut live = Live::new(0x200, OLD_TRB, true);
        live.cancelled = true;
        let (control, parameter) = tagged(3, 3, 0x200);
        live.deliver(control, parameter, status(COMPLETION_SUCCESS) | 1024, IDLE);
        assert_eq!((live.outcome, live.publications), (None, 0));
        assert!(live.reclaim());
    }

    #[test]
    fn completion_after_fence_changes_nothing() {
        let mut live = Live::new(0x200, OLD_TRB, true);
        let (control, parameter, code) = ptr_event(COMPLETION_SUCCESS);
        live.deliver(control, parameter, code, IDLE);
        let (control, parameter) = tagged(3, 3, 0x200);
        assert_eq!(
            live.deliver(control, parameter, status(COMPLETION_SUCCESS) | 1024, IDLE),
            Disposition::Ignore
        );
        assert!(live.outcome.is_none() && live.dma_reserved && !live.reclaim());
    }

    #[test]
    fn tagged_error_is_a_failure_not_success() {
        let mut live = Live::new(0x200, OLD_TRB, true);
        let (control, parameter) = tagged(3, 3, 0x200);
        assert_eq!(
            live.deliver(control, parameter, status(COMPLETION_TRANSACTION_ERROR), IDLE),
            Disposition::Failed { code: COMPLETION_TRANSACTION_ERROR }
        );
        assert_eq!(live.page, [0; 4]);
    }

    #[test]
    fn exhausted_sequence_cannot_reissue_a_live_identity() {
        let mut tags = TransferTags(u64::MAX - 1);
        let last = tags.next().unwrap();
        assert_eq!(tags.next(), None);
        let live = Live::new(last, OLD_TRB, true);
        let (control, parameter) = tagged(3, 3, 0);
        assert_eq!(classify(control, parameter, status(COMPLETION_SUCCESS), &live.td()), Disposition::Ignore);
    }

    #[test]
    fn many_ring_traversals_with_old_events_never_cross_requests() {
        let mut next = TransferTags::default();
        let mut history: [(u64, u64); 64] = [(0, 0); 64];
        for round in 0..512usize {
            let slot = round % 31;
            let address = 0x1000 + slot as u64 * 32;
            let tag = next.next().unwrap();
            let mut live = Live::new(tag, address, round >= 31);
            for &(old_tag, old_address) in history.iter().filter(|entry| entry.0 != 0) {
                let (control, parameter) = tagged(3, 3, old_tag);
                assert_eq!(live.deliver(control, parameter, status(COMPLETION_SUCCESS) | 1024, IDLE), Disposition::Ignore);
                if old_address == address {
                    assert!(live.reused);
                }
            }
            assert!(live.outcome.is_none() && live.dma_reserved);
            let (control, parameter) = tagged(3, 3, tag);
            live.deliver(control, parameter, status(COMPLETION_SUCCESS) | 1024, IDLE);
            assert_eq!(live.publications, 1);
            history[round % 64] = (tag, address);
        }
    }
}
