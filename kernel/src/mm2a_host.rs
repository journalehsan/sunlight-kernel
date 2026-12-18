#![no_std]
#![cfg_attr(test, feature(allocator_api))]

#[cfg(test)]
#[path = "memory/candidate_queue.rs"]
mod candidate_queue;

extern crate alloc;

#[cfg(test)]
mod crash_record;

#[cfg(test)]
#[path = "process/application_instance.rs"]
mod application_instance;

#[cfg(all(test, feature = "vfs_c2i1_candidate"))]
mod persistent_boot_mount;

#[cfg(test)]
#[path = "ipc/deferred_token.rs"]
mod deferred_token;

#[cfg(test)]
#[path = "ipc/reply_race_gate.rs"]
mod reply_race_gate;

#[cfg(test)]
#[path = "ipc/reply_identity.rs"]
mod reply_identity;

#[cfg(test)]
#[path = "process/pid.rs"]
mod pid;

#[cfg(test)]
#[path = "process/pending_state.rs"]
mod pending_state;

#[cfg(all(debug_assertions, feature = "native_doorbell_test"))]
#[path = "sched/doorbell_state.rs"]
pub mod doorbell_state;

// Compile the actual broker and conditioner in host security tests. Only
// hardware-dependent services are stubbed; issuance and authorization are not.
#[cfg(test)]
extern crate std;
#[cfg(test)]
#[path = "capability/mod.rs"]
pub mod capability;
#[cfg(test)]
#[path = "entropy/conditioner.rs"]
pub mod conditioner;
#[cfg(test)]
#[path = "delegated_caller.rs"]
pub mod delegated_caller;
#[cfg(test)]
pub mod entropy {
    static STREAM: std::sync::Mutex<Option<crate::conditioner::ChaCha20>> =
        std::sync::Mutex::new(None);
    pub fn next_u64() -> Option<u64> {
        let mut stream = STREAM.lock().unwrap();
        let stream =
            stream.get_or_insert_with(|| crate::conditioner::ChaCha20::from_seed(&[0x42; 40]));
        let mut bytes = [0; 8];
        stream.fill(&mut bytes).then(|| u64::from_le_bytes(bytes))
    }
}
#[cfg(test)]
pub mod memory {
    pub use crate::shared_lifetime;
    #[path = "../memory/accounting.rs"]
    mod accounting;
    #[path = "../memory/pmm.rs"]
    mod pmm;
    #[path = "../memory/shared_quota.rs"]
    pub mod shared_quota;
    pub mod security {
        pub fn revoke_display_authority_for_owner(_: usize) {}
        pub fn revoke_display_authority_for_endpoint(_: u32) {}
    }
}
#[cfg(test)]
#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => { let _ = core::format_args!($($arg)*); };
}

#[path = "memory/shared_lifetime.rs"]
pub mod shared_lifetime;

#[path = "process/mm2a_plan.rs"]
pub mod mm2a_plan;

#[path = "process/mm2b_state.rs"]
pub mod mm2b_state;

#[path = "process/region.rs"]
pub mod region;

#[path = "memory/zram_codec.rs"]
pub mod zram_codec;

#[path = "memory/swap_slot.rs"]
pub mod swap_slot;

#[path = "memory/accounting_host.rs"]
pub mod accounting_host;

#[cfg(test)]
mod tests {
    use super::mm2a_plan::{checked_page_layout, DeferredCursor, PlanError};
    use super::region::{
        LedgerError, MappingKind, MappingRegion, RangeLookup, RegionBacking, RegionLedger,
        RegionPolicy, RegionProtection, MAX_REGIONS_PER_ADDRESS_SPACE,
    };
    use super::zram_codec::{self, CodecError, MAX_COMPRESSED_SIZE, PAGE_SIZE};

    #[test]
    fn mapping_plans_do_not_embed_ledger_images_on_the_kernel_stack() {
        use super::region::{ProtectPlan, ReplacePlan, UnmapPlan};
        // Plans cross several by-value return boundaries on a 32 KiB kernel
        // stack. Their footprint must not grow with the ledger capacity.
        assert!(core::mem::size_of::<UnmapPlan>() <= 128);
        assert!(core::mem::size_of::<ReplacePlan>() <= 128);
        assert!(core::mem::size_of::<ProtectPlan>() <= 128);
    }

    #[test]
    fn stale_swap_slot_generation_is_rejected() {
        let first = super::swap_slot::SlotId::new(3, 77, 41).unwrap();
        let reused = super::swap_slot::SlotId::new(3, 77, 42).unwrap();
        assert_ne!(first.raw(), reused.raw());
        assert!(!first.matches_generation(reused.generation()));
        assert!(reused.matches_generation(reused.generation()));
        assert_eq!(super::swap_slot::SlotId::from_raw(first.raw()), Some(first));
        assert_eq!(super::swap_slot::SlotId::from_raw(0), None);
    }

    #[test]
    fn zram_lz4_round_trip_and_integrity() {
        let mut page = [0u8; PAGE_SIZE];
        for (index, byte) in page.iter_mut().enumerate() {
            *byte = ((index / 64) & 0xff) as u8;
        }
        let mut compressed = [0u8; MAX_COMPRESSED_SIZE];
        let (len, checksum) = zram_codec::compress_page(&page, &mut compressed).unwrap();
        let mut restored = [0u8; PAGE_SIZE];
        zram_codec::decompress_page(&compressed[..len], checksum, &mut restored).unwrap();
        assert_eq!(restored, page);

        compressed[0] ^= 0x40;
        assert!(matches!(
            zram_codec::decompress_page(&compressed[..len], checksum, &mut restored),
            Err(CodecError::DecompressionFailed | CodecError::ChecksumMismatch)
        ));
    }

    #[test]
    fn zram_incompressible_page_is_rejected() {
        let mut page = [0u8; PAGE_SIZE];
        let mut state = 0x4d59_5df4_d0f3_3173u64;
        for byte in &mut page {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *byte = state as u8;
        }
        let mut compressed = [0u8; MAX_COMPRESSED_SIZE];
        assert_eq!(
            zram_codec::compress_page(&page, &mut compressed),
            Err(CodecError::Incompressible)
        );
    }

    #[test]
    fn zram_allocator_accounting_includes_alignment_and_rejects_overflow() {
        assert_eq!(zram_codec::allocator_consumed_bytes(1), Some(64));
        assert_eq!(zram_codec::allocator_consumed_bytes(17), Some(64));
        assert_eq!(zram_codec::allocator_consumed_bytes(4090), Some(4096));
        assert_eq!(zram_codec::allocator_consumed_bytes(usize::MAX), None);
    }

    #[test]
    fn swap1_gate_sample_payload_size_is_stable() {
        let mut total = 0usize;
        for index in 0..12usize {
            let page = [(index as u8).wrapping_mul(17); PAGE_SIZE];
            let mut compressed = [0u8; MAX_COMPRESSED_SIZE];
            total += zram_codec::compress_page(&page, &mut compressed).unwrap().0;
        }
        assert_eq!(total, 324);
    }

    fn anonymous(start: u64, end: u64) -> MappingRegion {
        MappingRegion::new(
            start,
            end,
            RegionProtection::READ_WRITE,
            MappingKind::Anonymous,
            RegionPolicy::MAY_UNMAP
                .union(RegionPolicy::MAY_CHANGE_PROTECTION)
                .union(RegionPolicy::OWNER_MANAGED),
            RegionBacking::None,
        )
        .unwrap()
    }

    fn insert(ledger: &mut RegionLedger, region: MappingRegion) {
        let reservation = ledger.preflight(region).unwrap();
        ledger.commit(reservation).unwrap();
    }

    #[test]
    fn checked_page_layout_rejects_zero_and_overflow() {
        assert_eq!(checked_page_layout(0), Err(PlanError::ZeroLength));
        assert_eq!(checked_page_layout(u64::MAX), Err(PlanError::Overflow));
        assert_eq!(checked_page_layout(1), Ok((1, 4096)));
        assert_eq!(checked_page_layout(4097), Ok((2, 8192)));
    }

    #[test]
    fn cursor_changes_only_at_commit() {
        let mut cursor = 0;
        let transaction = DeferredCursor::new(cursor, 0x10_0000_0000, 8192).unwrap();
        assert_eq!(transaction.base(), 0x10_0000_0000);

        // A failed allocation/map path drops the transaction without publishing.
        assert_eq!(cursor, 0);

        transaction.commit(&mut cursor);
        assert_eq!(cursor, 0x10_0000_2000);
    }

    #[test]
    fn cursor_overflow_fails_without_mutation() {
        let cursor = u64::MAX - 4095;
        assert_eq!(
            DeferredCursor::new(cursor, 0, 8192),
            Err(PlanError::Overflow)
        );
        assert_eq!(cursor, u64::MAX - 4095);
    }

    #[test]
    fn compact_ledger_admits_five_pages_beyond_old_limit() {
        let mut ledger = RegionLedger::new();
        let stride = 0x8000;
        for index in 0..409 {
            let base = 0x1000 + index * stride;
            insert(&mut ledger, anonymous(base, base + 0x5000));
        }
        let base = 0x1000 + 409 * stride;
        let allocation = anonymous(base, base + 0x5000);
        insert(&mut ledger, allocation);
        assert_eq!(ledger.len(), 410);
        assert_eq!(ledger.lookup_address(base + 0x4000), Some(allocation));
        assert_eq!(ledger.lookup_address(base + 0x5000), None);
        assert_eq!(ledger.storage_usage(), (410, 0, 512));

        for _ in 0..32 {
            let plan = ledger.preflight_unmap(base, base + 0x5000).unwrap();
            ledger.commit_unmap(plan);
            assert_eq!(ledger.lookup_address(base), None);
            insert(&mut ledger, allocation);
        }
        assert_eq!(ledger.storage_usage(), (410, 0, 512));
        assert_eq!(ledger.clear(), 410);
        assert_eq!(ledger.storage_usage(), (0, 0, 0));
    }

    #[test]
    fn ledger_insert_overlap_adjacency_and_merge() {
        let mut ledger = RegionLedger::new();
        insert(&mut ledger, anonymous(0x1000, 0x2000));
        assert_eq!(ledger.len(), 1);
        assert_eq!(
            ledger.preflight(anonymous(0x1000, 0x3000)),
            Err(LedgerError::Overlap)
        );

        let distinct = MappingRegion::new(
            0x2000,
            0x3000,
            RegionProtection::READ_ONLY,
            MappingKind::Anonymous,
            RegionPolicy::MAY_UNMAP,
            RegionBacking::None,
        )
        .unwrap();
        insert(&mut ledger, distinct);
        assert_eq!(ledger.len(), 2);

        insert(&mut ledger, anonymous(0x3000, 0x4000));
        insert(&mut ledger, anonymous(0x4000, 0x5000));
        assert_eq!(ledger.len(), 3);
        assert_eq!(ledger.record_at(2).unwrap().end, 0x5000);
        assert_eq!(ledger.validate(), Ok(()));
    }

    #[test]
    fn distinct_shm_objects_never_merge() {
        let policy = RegionPolicy::SHARED.union(RegionPolicy::OWNER_MANAGED);
        let mut ledger = RegionLedger::new();
        for (start, token) in [(0x1000, 11), (0x2000, 12)] {
            insert(
                &mut ledger,
                MappingRegion::new(
                    start,
                    start + 0x1000,
                    RegionProtection::READ_WRITE,
                    MappingKind::SharedMemory,
                    policy,
                    RegionBacking::SharedMemory(token),
                )
                .unwrap(),
            );
        }
        assert_eq!(ledger.len(), 2);
    }

    #[test]
    fn address_and_range_lookup_detect_containment_and_holes() {
        let mut ledger = RegionLedger::new();
        insert(&mut ledger, anonymous(0x1000, 0x3000));
        insert(&mut ledger, anonymous(0x4000, 0x5000));
        assert!(ledger.lookup_address(0x1800).is_some());
        assert!(matches!(
            ledger.lookup_range(0x1000, 0x2000),
            Ok(RangeLookup::Contained(_))
        ));
        assert_eq!(ledger.lookup_range(0x2000, 0x5000), Ok(RangeLookup::Hole));
    }

    #[test]
    fn capacity_is_reserved_before_commit() {
        let mut ledger = RegionLedger::new();
        for index in 0..MAX_REGIONS_PER_ADDRESS_SPACE {
            let start = 0x1000 + index as u64 * 0x2000;
            let region = MappingRegion::new(
                start,
                start + 0x1000,
                RegionProtection::READ_ONLY,
                MappingKind::InternalUserMapping,
                RegionPolicy::SYSTEM,
                RegionBacking::Internal(index as u64 + 1),
            )
            .unwrap();
            insert(&mut ledger, region);
        }
        assert_eq!(
            ledger.preflight(anonymous(0x20_0000, 0x20_1000)),
            Err(LedgerError::CapacityExhausted)
        );
        assert_eq!(ledger.len(), MAX_REGIONS_PER_ADDRESS_SPACE);
    }

    #[test]
    fn full_ledger_allows_adjacent_compatible_mapping() {
        let mut ledger = RegionLedger::new();
        for index in 0..MAX_REGIONS_PER_ADDRESS_SPACE {
            let start = 0x1000 + index as u64 * 0x2000;
            insert(&mut ledger, anonymous(start, start + 0x1000));
        }

        let last_start = 0x1000 + (MAX_REGIONS_PER_ADDRESS_SPACE as u64 - 1) * 0x2000;
        insert(
            &mut ledger,
            anonymous(last_start + 0x1000, last_start + 0x2000),
        );
        assert_eq!(ledger.len(), MAX_REGIONS_PER_ADDRESS_SPACE);
        assert_eq!(
            ledger.record_at(ledger.len() - 1),
            Some(anonymous(last_start, last_start + 0x2000))
        );
    }

    #[test]
    fn rollback_removal_is_exact() {
        let mut ledger = RegionLedger::new();
        let region = anonymous(0x1000, 0x2000);
        insert(&mut ledger, region);
        assert_eq!(
            ledger.remove_exact(anonymous(0x1000, 0x3000)),
            Err(LedgerError::ExactRecordNotFound)
        );
        ledger.remove_exact(region).unwrap();
        assert!(ledger.is_empty());
    }

    #[test]
    fn munmap_full_prefix_and_suffix_layouts() {
        let original = anonymous(0x2000, 0x6000);

        let mut full = RegionLedger::new();
        insert(&mut full, original);
        let plan = full.preflight_unmap(0x2000, 0x6000).unwrap();
        assert_eq!(plan.effects().full_regions, 1);
        full.commit_unmap(plan);
        assert!(full.is_empty());

        let mut prefix = RegionLedger::new();
        insert(&mut prefix, original);
        let plan = prefix.preflight_unmap(0x2000, 0x3000).unwrap();
        assert_eq!(plan.effects().prefix_regions, 1);
        prefix.commit_unmap(plan);
        assert_eq!(prefix.record_at(0).unwrap().start, 0x3000);
        assert_eq!(prefix.record_at(0).unwrap().end, 0x6000);

        let mut suffix = RegionLedger::new();
        insert(&mut suffix, original);
        let plan = suffix.preflight_unmap(0x5000, 0x6000).unwrap();
        assert_eq!(plan.effects().suffix_regions, 1);
        suffix.commit_unmap(plan);
        assert_eq!(suffix.record_at(0).unwrap().start, 0x2000);
        assert_eq!(suffix.record_at(0).unwrap().end, 0x5000);
    }

    #[test]
    fn immutable_view_splits_and_survives_rejected_replacement() {
        let mut ledger = RegionLedger::new();
        let original = MappingRegion::new(0x8000, 0xd000, RegionProtection::READ_ONLY,
            MappingKind::SharedMemory, RegionPolicy::SHARED.union(RegionPolicy::MAY_UNMAP),
            RegionBacking::Immutable(91)).unwrap();
        insert(&mut ledger, original);
        let plan = ledger.preflight_unmap(0x9000, 0xa000).unwrap();
        ledger.commit_unmap(plan);
        for address in [0x8000, 0xa000, 0xc000] {
            let view = ledger.lookup_address(address).unwrap();
            assert_eq!(view.backing, original.backing);
            assert!(!view.permits_protection(RegionProtection::READ_WRITE));
            assert!(ledger.preflight_replace(anonymous(address, address + 4096)).is_err());
        }
        assert!(ledger.lookup_address(0x9000).is_none());
        let plan = ledger.preflight_unmap(original.start, original.end).unwrap();
        assert_eq!(plan.effects().pages_covered, 4);
        ledger.commit_unmap(plan);
        assert_eq!(ledger.len(), 0);
    }

    #[test]
    fn munmap_middle_split_preserves_policy_protection_and_backing() {
        let mut ledger = RegionLedger::new();
        let region = MappingRegion::new(
            0x2000,
            0x7000,
            RegionProtection::READ_ONLY,
            MappingKind::Anonymous,
            RegionPolicy::MAY_UNMAP.union(RegionPolicy::OWNER_MANAGED),
            RegionBacking::AnonymousOwner(77),
        )
        .unwrap();
        insert(&mut ledger, region);

        let plan = ledger.preflight_unmap(0x4000, 0x5000).unwrap();
        assert_eq!(plan.effects().middle_splits, 1);
        ledger.commit_unmap(plan);
        assert_eq!(ledger.len(), 2);
        assert_eq!(ledger.record_at(0).unwrap().end, 0x4000);
        assert_eq!(ledger.record_at(1).unwrap().start, 0x5000);
        for fragment in [ledger.record_at(0).unwrap(), ledger.record_at(1).unwrap()] {
            assert_eq!(fragment.protection, region.protection);
            assert_eq!(fragment.kind, region.kind);
            assert_eq!(fragment.policy, region.policy);
            assert_eq!(fragment.backing, region.backing);
        }
        assert_eq!(ledger.validate(), Ok(()));
    }

    #[test]
    fn munmap_split_capacity_failure_is_atomic() {
        let mut ledger = RegionLedger::new();
        for index in 0..MAX_REGIONS_PER_ADDRESS_SPACE {
            let start = 0x1000 + index as u64 * 0x4000;
            let length = if index == 0 { 0x3000 } else { 0x1000 };
            let region = MappingRegion::new(
                start,
                start + length,
                RegionProtection::READ_WRITE,
                MappingKind::Anonymous,
                RegionPolicy::MAY_UNMAP,
                RegionBacking::AnonymousOwner(index as u32 + 1),
            )
            .unwrap();
            insert(&mut ledger, region);
        }
        let original = ledger.record_at(0).unwrap();
        assert!(ledger
            .preflight_unmap(original.start + 0x1000, original.end)
            .is_ok());
        // Removing a suffix needs no slot; a true middle split does.
        assert!(matches!(
            ledger.preflight_unmap(original.start + 0x1000, original.end - 0x1000),
            Err(LedgerError::CapacityExhausted)
        ));
        assert_eq!(ledger.len(), MAX_REGIONS_PER_ADDRESS_SPACE);
        assert_eq!(ledger.record_at(0), Some(original));
    }

    #[test]
    fn munmap_holes_and_protected_overlap_are_preflighted_atomically() {
        let mut holes = RegionLedger::new();
        insert(&mut holes, anonymous(0x3000, 0x4000));
        let plan = holes.preflight_unmap(0x1000, 0x5000).unwrap();
        assert_eq!(plan.effects().pages_covered, 1);
        assert_eq!(plan.effects().hole_pages, 3);
        holes.commit_unmap(plan);
        assert!(holes.is_empty());

        for kind in [
            MappingKind::ElfSegment,
            MappingKind::UserStack,
            MappingKind::SharedMemory,
            MappingKind::Framebuffer,
            MappingKind::Telemetry,
        ] {
            let mut ledger = RegionLedger::new();
            let protected = MappingRegion::new(
                0x4000,
                0x5000,
                RegionProtection::READ_ONLY,
                kind,
                RegionPolicy::SYSTEM,
                RegionBacking::Internal(kind as u64 + 1),
            )
            .unwrap();
            insert(&mut ledger, protected);
            assert!(matches!(
                ledger.preflight_unmap(0x3000, 0x6000),
                Err(LedgerError::PolicyRejected)
            ));
            assert_eq!(ledger.record_at(0), Some(protected));
        }
    }

    #[test]
    fn elf_relro_only_allows_sealing_and_preserves_ledger_boundaries() {
        let mut ledger = RegionLedger::new();
        let image_policy = RegionPolicy::SYSTEM.union(RegionPolicy::OWNER_MANAGED);
        let relro = MappingRegion::new(
            0x3000,
            0x4000,
            RegionProtection::READ_WRITE,
            MappingKind::ElfSegment,
            image_policy.union(RegionPolicy::MAY_CHANGE_PROTECTION),
            RegionBacking::ElfImage(1),
        )
        .unwrap();
        let data = MappingRegion {
            start: 0x4000,
            end: 0x5000,
            policy: image_policy,
            ..relro
        };
        insert(&mut ledger, relro);
        insert(&mut ledger, data);
        assert!(matches!(
            ledger.preflight_protect(0x3000, 0x5000, RegionProtection::READ_ONLY),
            Err(LedgerError::PolicyRejected)
        ));
        assert_eq!(ledger.record_at(0), Some(relro));

        let seal = ledger
            .preflight_protect(0x3000, 0x4000, RegionProtection::READ_ONLY)
            .unwrap();
        ledger.commit_protect(seal);
        assert_eq!(
            ledger.record_at(0).unwrap().protection,
            RegionProtection::READ_ONLY
        );
        assert_eq!(ledger.record_at(1), Some(data));
        for protection in [RegionProtection::READ_WRITE, RegionProtection::READ_EXECUTE] {
            assert!(matches!(
                ledger.preflight_protect(0x3000, 0x4000, protection),
                Err(LedgerError::PolicyRejected)
            ));
        }
        assert!(matches!(
            ledger.preflight_unmap(0x3000, 0x4000),
            Err(LedgerError::PolicyRejected)
        ));
    }

    #[test]
    fn mprotect_middle_prefix_suffix_and_merge_layouts() {
        let original = anonymous(0x2000, 0x7000);
        let mut middle = RegionLedger::new();
        insert(&mut middle, original);
        let plan = middle
            .preflight_protect(0x4000, 0x5000, RegionProtection::READ_ONLY)
            .unwrap();
        middle.commit_protect(plan);
        assert_eq!(middle.len(), 3);
        assert_eq!(middle.record_at(0).unwrap().end, 0x4000);
        assert_eq!(
            middle.record_at(1).unwrap().protection,
            RegionProtection::READ_ONLY
        );
        assert_eq!(middle.record_at(2).unwrap().start, 0x5000);
        for fragment in [
            middle.record_at(0).unwrap(),
            middle.record_at(1).unwrap(),
            middle.record_at(2).unwrap(),
        ] {
            assert_eq!(fragment.kind, original.kind);
            assert_eq!(fragment.policy, original.policy);
            assert_eq!(fragment.backing, original.backing);
        }

        let plan = middle
            .preflight_protect(0x2000, 0x4000, RegionProtection::READ_ONLY)
            .unwrap();
        middle.commit_protect(plan);
        assert_eq!(middle.len(), 2);
        assert_eq!(middle.record_at(0).unwrap().start, 0x2000);
        assert_eq!(middle.record_at(0).unwrap().end, 0x5000);

        let plan = middle
            .preflight_protect(0x5000, 0x7000, RegionProtection::READ_ONLY)
            .unwrap();
        middle.commit_protect(plan);
        assert_eq!(middle.len(), 1);
        assert_eq!(
            middle.record_at(0).unwrap().protection,
            RegionProtection::READ_ONLY
        );

        let plan = middle
            .preflight_protect(0x2000, 0x7000, RegionProtection::READ_WRITE)
            .unwrap();
        middle.commit_protect(plan);
        assert_eq!(middle.len(), 1);
        assert_eq!(middle.record_at(0), Some(original));
        assert_eq!(middle.validate(), Ok(()));
    }

    #[test]
    fn mprotect_capacity_hole_and_policy_failures_are_atomic() {
        let mut full = RegionLedger::new();
        for index in 0..MAX_REGIONS_PER_ADDRESS_SPACE {
            let start = 0x1000 + index as u64 * 0x4000;
            let length = if index == 0 { 0x3000 } else { 0x1000 };
            let region = if index == 0 {
                anonymous(start, start + length)
            } else {
                MappingRegion::new(
                    start,
                    start + length,
                    RegionProtection::READ_ONLY,
                    MappingKind::InternalUserMapping,
                    RegionPolicy::SYSTEM,
                    RegionBacking::Internal(index as u64),
                )
                .unwrap()
            };
            insert(&mut full, region);
        }
        let original = full.record_at(0).unwrap();
        assert!(matches!(
            full.preflight_protect(
                original.start + 0x1000,
                original.end - 0x1000,
                RegionProtection::READ_ONLY,
            ),
            Err(LedgerError::CapacityExhausted)
        ));
        assert_eq!(full.record_at(0), Some(original));
        assert_eq!(full.len(), MAX_REGIONS_PER_ADDRESS_SPACE);

        let mut holes = RegionLedger::new();
        insert(&mut holes, anonymous(0x1000, 0x2000));
        insert(&mut holes, anonymous(0x3000, 0x4000));
        assert!(matches!(
            holes.preflight_protect(0x1000, 0x4000, RegionProtection::READ_ONLY),
            Err(LedgerError::Hole)
        ));
        assert_eq!(holes.len(), 2);

        let mut protected = RegionLedger::new();
        insert(&mut protected, anonymous(0x1000, 0x2000));
        let stack = MappingRegion::new(
            0x2000,
            0x3000,
            RegionProtection::READ_WRITE,
            MappingKind::UserStack,
            RegionPolicy::SYSTEM,
            RegionBacking::None,
        )
        .unwrap();
        insert(&mut protected, stack);
        assert!(matches!(
            protected.preflight_protect(0x1000, 0x3000, RegionProtection::READ_ONLY),
            Err(LedgerError::PolicyRejected)
        ));
        assert_eq!(protected.record_at(1), Some(stack));
    }
}

#[cfg(test)]
#[path = "capability/lifecycle_host.rs"]
mod lifecycle_host;
#[cfg(test)]
mod process {
    #[path = "env.rs"]
    pub mod env;
    #[path = "thread_admission.rs"]
    pub mod thread_admission;
    pub use crate::lifecycle_host::Process;
    #[path = "ipc_identity.rs"]
    mod ipc_identity;
    pub use ipc_identity::{IpcCallId, IpcCallOutcome, IpcReplyTarget};
}
#[cfg(test)]
mod sched { pub use crate::lifecycle_host::Scheduler; }
#[cfg(test)]
mod ipc { pub use crate::lifecycle_host::reply_target_matches_pending_request; }

#[cfg(test)]
#[path = "process/exec_authority.rs"]
mod exec_authority;

#[cfg(test)]
#[path = "memory/retirement.rs"]
mod retirement;

#[cfg(test)]
#[path = "process/mmap/read_progress.rs"]
mod private_mmap_read_progress;
