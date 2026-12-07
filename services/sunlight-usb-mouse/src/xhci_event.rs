//! Decoding shared by the xHCI transfer paths.

const TRANSFER_EVENT: u32 = 32;

/// Match a pointer-based transfer event against a live TD. The caller must
/// settle and drain the old TD before reusing its slot and ring address.
pub fn transfer_matches(control: u32, parameter: u64, slot: u8, endpoint: u8, trb: u64) -> bool {
    (control >> 10) & 0x3f == TRANSFER_EVENT
        && control >> 24 == u32::from(slot)
        && (control >> 16) & 0x1f == u32::from(endpoint)
        && parameter == trb
}

pub fn transfer_length(requested: usize, event_status: u32) -> Option<usize> {
    requested.checked_sub((event_status & 0x00ff_ffff) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_requires_transfer_event_and_current_slot_endpoint_and_trb() {
        let control = (1 << 24) | (3 << 16) | (TRANSFER_EVENT << 10);
        assert!(transfer_matches(control, 0x110, 1, 3, 0x110));
        assert!(!transfer_matches(control | (1 << 10), 0x110, 1, 3, 0x110));
        assert!(!transfer_matches(control, 0x100, 1, 3, 0x110));
        assert!(!transfer_matches(control, 0x110, 2, 3, 0x110));
        assert!(!transfer_matches(control, 0x110, 1, 1, 0x110));
    }

    #[test]
    fn transfer_length_excludes_completion_code_and_checks_residual() {
        assert_eq!(transfer_length(4, (13 << 24) | 1), Some(3));
        assert_eq!(transfer_length(4, (13 << 24) | 5), None);
    }
}
