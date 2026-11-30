#[cfg(target_os = "none")]
use alloc::string::String;
#[cfg(target_os = "none")]
use alloc::vec;
#[cfg(target_os = "none")]
use spin::Mutex;
use sunlight_block::registry::{DeviceInfo, DeviceRegistry, FAT32, FLUSH, MAX_DEVICES, WRITE};
use sunlight_fs::fstab;
#[cfg(target_os = "none")]
use sunlight_fs::RamEntry;
#[cfg(target_os = "none")]
use x86_64::VirtAddr;

const CAPACITY: usize = fstab::MAX_FSTAB_ENTRIES;

struct Entry {
    uuid: [u8; 16],
    #[cfg(target_os = "none")]
    target: String,
    #[cfg(target_os = "none")]
    user_data_uid: Option<u32>,
    optional: bool,
}

struct Policy {
    entries: [Option<Entry>; CAPACITY],
}

#[cfg(target_os = "none")]
static POLICY: Mutex<Option<Policy>> = Mutex::new(None);

#[cfg(target_os = "none")]
pub(crate) fn configure(seed: &[RamEntry]) {
    let mut buffer = vec![0; fstab::MAX_FSTAB_BYTES];
    let Ok(table) = sunlight_fs::parse_boot_fstab(seed, buffer.as_mut_slice().try_into().unwrap()) else {
        crate::serial_println!("[VFS-C2I1] invalid or unreadable boot fstab");
        return;
    };
    let entries = table.map(|entry| {
        let entry = entry?;
        Some(Entry {
            uuid: fstab::parse_partuuid(entry.device)?,
            target: String::from(entry.mountpoint),
            user_data_uid: fstab::user_data_uid(&entry),
            optional: fstab::optional(&entry),
        })
    });
    *POLICY.lock() = Some(Policy { entries });
}

fn devices(registry: &DeviceRegistry) -> impl Iterator<Item = DeviceInfo> + '_ {
    (0..MAX_DEVICES).filter_map(|index| registry.enumerate(index))
}

fn fences(policy: Option<&Policy>, registry: &DeviceRegistry, parent: u64) -> bool {
    devices(registry).any(|row| {
        row.parent == parent
            && row.uuid != [0; 16]
            && policy.is_none_or(|policy| {
                policy.entries.iter().flatten().any(|entry| entry.uuid == row.uuid)
            })
    })
}

#[cfg(target_os = "none")]
pub(crate) fn fences_parent(parent: u64) -> bool {
    let policy = POLICY.lock();
    fences(policy.as_ref(), &crate::storage::DEVICES.lock(), parent)
}

#[cfg(target_os = "none")]
pub(crate) fn claims_mnt() -> bool {
    #[cfg(feature = "vfs_c2j2b_candidate")]
    if BOOT_MNT_PRECEDENCE.load(core::sync::atomic::Ordering::Acquire) {
        return false;
    }
    POLICY.lock().as_ref().is_none_or(|policy| {
        crate::vfs_n1j_test::has_storage_parent() || policy.entries.iter().any(Option::is_some)
    })
}

fn select(
    policy: &Policy,
    registry: &DeviceRegistry,
    transport_parent: u64,
) -> Result<Option<u64>, &'static str> {
    let mut selected = None;
    for entry in policy.entries.iter().flatten() {
        if !devices(registry).any(|row| row.parent == transport_parent && row.uuid == entry.uuid) {
            continue;
        }
        let source = match fstab::resolve_uuid(
            entry.uuid,
            devices(registry).map(|row| (row.id, row.uuid)),
        ) {
            Ok(id) => id,
            Err(fstab::ResolveError::Missing) if entry.optional => continue,
            Err(_) => return Err("missing or ambiguous PARTUUID"),
        };
        let (parent, extent) = registry.resolve_extent(source).ok_or("invalid extent")?;
        if extent.parent == 0
            || parent.id != transport_parent
            || extent.operations & (FAT32 | WRITE | FLUSH) != FAT32 | WRITE | FLUSH
        {
            return Err("source is outside the eligible transport");
        }
        if selected.replace(source).is_some() {
            return Err("multiple configured extents on one physical parent");
        }
    }
    Ok(selected)
}

#[cfg(any(test, target_os = "none"))]
fn manual_source(registry: &DeviceRegistry, transport_parent: u64) -> Option<u64> {
    let mut sources = devices(registry).filter_map(|row| {
        let (parent, extent) = registry.resolve_extent(row.id)?;
        (parent.id == transport_parent
            && extent.operations & (FAT32 | WRITE | FLUSH) == FAT32 | WRITE | FLUSH)
            .then_some(extent.id)
    });
    let source = sources.next()?;
    sources.next().is_none().then_some(source)
}

// The coordinated runtime uses the same PCI walk as the first block device.
#[cfg(all(target_os = "none", feature = "vfs_c2j3a_candidate"))]
pub(crate) fn reserve(
    boot: (u8, u8, u8, u16),
    hhdm: VirtAddr,
    boot_may_mount_mnt: bool,
) {
    let boot_precedence = POLICY.lock().as_ref().is_some_and(|policy| {
        boot_may_mount_mnt && !policy.entries.iter().any(Option::is_some)
    });
    BOOT_MNT_PRECEDENCE.store(boot_precedence, core::sync::atomic::Ordering::Release);

    let mut candidates = alloc::vec::Vec::new();
    unsafe {
        sunlight_virtio::find_virtio_blk_where(|candidate| {
            candidates.push(candidate);
            false
        });
    }
    for &candidate in &candidates {
        if candidate == boot || candidate.3 == 0
            || candidates.iter().any(|other| *other != candidate && other.3 == candidate.3)
        {
            continue;
        }
        let Some((mut disk, queue, bounce)) = crate::init_discovered_virtio(candidate, hhdm)
        else {
            continue;
        };
        let Some(parent) = crate::storage::register_virtio_disk(&disk) else {
            continue;
        };
        if crate::storage::discover_virtio_partitions(&mut disk, parent).is_err() {
            crate::serial_println!("[BLK]  Rejected partition table for VirtIO parent={parent}");
            continue;
        }
        crate::serial_println!(
            "[BLK]  Discovered VirtIO PCI {:02x}:{:02x}.{} parent={parent}",
            candidate.0, candidate.1, candidate.2
        );
        let automatic = !boot_precedence && !cfg!(feature = "vfs_c2j2c_on_demand")
            && POLICY.lock().as_ref().is_some_and(|policy| {
                !policy.entries.iter().any(Option::is_some)
                    && manual_source(&crate::storage::DEVICES.lock(), parent).is_some()
            });
        crate::vfs_n1j_test::install_discovered_parent(disk, queue, bounce, parent, automatic);
    }
}

#[cfg(all(target_os = "none", not(feature = "vfs_c2j3a_candidate")))]
pub(crate) fn reserve(
    boot: (u8, u8, u8, u16),
    hhdm: VirtAddr,
    boot_may_mount_mnt: bool,
) {
    let mut policy = POLICY.lock();
    let Some(policy) = policy.as_mut() else {
        return;
    };
    let has_entries = policy.entries.iter().any(Option::is_some);
    let boot_precedence = !has_entries && boot_may_mount_mnt;
    if boot_precedence {
        #[cfg(feature = "vfs_c2j2b_candidate")]
        BOOT_MNT_PRECEDENCE.store(true, core::sync::atomic::Ordering::Release);
        #[cfg(not(feature = "vfs_c2j2b_candidate"))]
        return;
    }
    let Some(addresses) = option_env!("SUNLIGHT_VFS_C2B_PCI") else {
        return;
    };
    let mut candidates = alloc::vec::Vec::new();
    unsafe {
        sunlight_virtio::find_virtio_blk_where(|candidate @ (bus, slot, function, _)| {
            let address = alloc::format!("{bus:02x}:{slot:02x}.{function}");
            if addresses.split(',').any(|allowed| allowed == address) {
                candidates.push(candidate);
            }
            false
        });
    }
    let mut registered = alloc::vec::Vec::new();
    for candidate in candidates {
    let result = (|| {
        if candidate == boot || candidate.3 == 0 || unsafe {
            sunlight_virtio::find_virtio_blk_where(|other| other != candidate && other.3 == candidate.3)
        }.is_some() {
            return Err("boot-device or I/O BAR conflict");
        }
        let (mut disk, queue, bounce) =
            crate::init_discovered_virtio(candidate, hhdm).ok_or("candidate initialization failed")?;
        let mut marker = [0; 512];
        let magic = b"VFS-N1O-DISPOSABLE-ONLY!";
        let disposable = unsafe { disk.read_block(0, &mut marker) }
            && (marker.starts_with(magic) || marker[400..].starts_with(magic));
        if !disposable || disk.geometry().logical_block != 512
            || !disk.supports_write() || !disk.supports_flush()
        {
            return Err("candidate lacks disposable marker or write/flush support");
        }
        let parent = crate::storage::register_virtio_disk(&disk).ok_or("registry full")?;
        crate::storage::discover_virtio_partitions(&mut disk, parent)
            .map_err(|_| "candidate partition discovery failed")?;
        #[cfg(feature = "vfs_c2j1a_native_test")]
        crate::serial_println!(
            "[VFS-C2J1A-NATIVE] PCI {:02x}:{:02x}.{} parent={}",
            candidate.0, candidate.1, candidate.2, parent
        );
        registered.push((parent, disk, queue, bounce));
        Ok(())
    })();
    if let Err(reason) = result {
        crate::serial_println!("[VFS-C2I1] reservation refused: {}", reason);
    }
    }
    for (parent, disk, queue, bounce) in registered {
        let registry = crate::storage::DEVICES.lock();
        let source = select(policy, &registry, parent).ok().flatten()
            .or_else(|| (!has_entries || !fences(Some(policy), &registry, parent))
                .then(|| manual_source(&registry, parent)).flatten());
        drop(registry);
        let source = source.filter(|_| !boot_precedence);
        #[cfg(feature = "vfs_c2j2b_candidate")]
        {
            // C2J2C installs eligible parents without automatic reservation so
            // explicit StorageCtl and fstab mounts establish on-demand ownership.
            let automatic = source.is_some() && !cfg!(feature = "vfs_c2j2c_on_demand");
            crate::vfs_n1j_test::install(
                disk,
                queue,
                bounce,
                source.unwrap_or(parent),
                automatic,
            );
            if automatic {
                if let Some(source) = source {
                    crate::serial_println!("[VFS-C2I1] reserved parent={} source={}", parent, source);
                }
            } else if cfg!(feature = "vfs_c2j2c_on_demand") {
                crate::serial_println!(
                    "[VFS-C2J2C] installed unreserved parent={} source={}",
                    parent,
                    source.unwrap_or(parent)
                );
            }
        }
        #[cfg(not(feature = "vfs_c2j2b_candidate"))]
        if let Some(source) = source {
            crate::vfs_n1j_test::install(disk, queue, bounce, source);
            crate::serial_println!("[VFS-C2I1] reserved parent={} source={}", parent, source);
        }
    }
}

#[cfg(all(target_os = "none", feature = "vfs_c2j2b_candidate"))]
static BOOT_MNT_PRECEDENCE: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);

#[cfg(all(target_os = "none", feature = "vfs_c2j2b_candidate"))]
pub(crate) fn automatic_usb_source(parent: u64) -> Option<u64> {
    let policy = POLICY.lock();
    let policy = policy.as_ref()?;
    let registry = crate::storage::DEVICES.lock();
    select_usb(policy, &registry, parent)
}

#[cfg(any(test, all(target_os = "none", feature = "vfs_c2j2b_candidate")))]
fn select_usb(policy: &Policy, registry: &DeviceRegistry, parent: u64) -> Option<u64> {
    select(policy, registry, parent).ok()?
        .or_else(|| manual_source(registry, parent))
}

#[cfg(all(target_os = "none", not(feature = "vfs_c2j2b_candidate")))]
pub(crate) fn explicit_usb_source(parent: u64) -> Option<u64> {
    // USB publication is explicit. Reject configured UUIDs here so the boot
    // fstab pass cannot publish a reserved USB source.
    let policy = POLICY.lock();
    let policy = policy.as_ref()?;
    let registry = crate::storage::DEVICES.lock();
    if fences(Some(policy), &registry, parent) {
        return None;
    }
    manual_source(&registry, parent)
}

#[cfg(target_os = "none")]
pub(crate) fn permits_target(source: u64, path: &str) -> bool {
    let policy = POLICY.lock();
    let Some(policy) = policy.as_ref() else { return false };
    let registry = crate::storage::DEVICES.lock();
    let Some((_physical, row)) = registry.resolve_extent(source) else { return false };
    #[cfg(feature = "vfs_c2j2b_candidate")]
    return policy.entries.iter().flatten()
        .filter(|entry| entry.uuid == row.uuid)
        .all(|entry| entry.target == path);
    #[cfg(not(feature = "vfs_c2j2b_candidate"))]
    match select(policy, &registry, _physical.id) {
        Ok(Some(selected)) => selected == source && policy.entries.iter().flatten()
            .any(|entry| entry.uuid == row.uuid && entry.target == path),
        Ok(None) => manual_source(&registry, _physical.id) == Some(source),
        Err(_) => false,
    }
}

#[cfg(target_os = "none")]
pub(crate) fn user_data_owner(source: u64, path: &str) -> Result<Option<u32>, ()> {
    let policy = POLICY.lock();
    let policy = policy.as_ref().ok_or(())?;
    let registry = crate::storage::DEVICES.lock();
    let (_, extent) = registry.resolve_extent(source).ok_or(())?;
    for entry in policy.entries.iter().flatten() {
        let Some(uid) = entry.user_data_uid else { continue };
        if entry.target != path && entry.uuid != extent.uuid {
            continue;
        }
        if entry.target != path || entry.uuid != extent.uuid || extent.parent == 0
            || fstab::resolve_uuid(entry.uuid, devices(&registry).map(|row| (row.id, row.uuid)))
                != Ok(source)
        {
            return Err(());
        }
        return Ok(Some(uid));
    }
    Ok(None)
}

// /mnt is the single implicit target. A configured table claims the subtree,
// and multiple reserved sources are ambiguous at this implicit target.
#[cfg(any(test, all(target_os = "none", feature = "vfs_c2j1b_candidate")))]
fn implicit_candidates(
    registry: &DeviceRegistry,
) -> impl Iterator<Item = (u64, u64)> + '_ {
    devices(registry)
        .filter(|row| row.parent == 0
            && (cfg!(feature = "vfs_c2j2b_candidate")
                || row.operations & sunlight_block::registry::USB == 0))
        .filter_map(|row| Some((row.id, manual_source(registry, row.id)?)))
}

#[cfg(all(target_os = "none", feature = "vfs_c2j1b_candidate"))]
pub(crate) fn automatic_mnt_source() -> Option<u64> {
    #[cfg(feature = "vfs_c2j2b_candidate")]
    if BOOT_MNT_PRECEDENCE.load(core::sync::atomic::Ordering::Acquire) {
        return None;
    }
    if option_env!("SUNLIGHT_RUNTIME_STORAGE_TEST") == Some("1") {
        return None;
    }
    if POLICY.lock().as_ref()?.entries.iter().any(Option::is_some) {
        return None;
    }
    let candidates: alloc::vec::Vec<_> =
        implicit_candidates(&crate::storage::DEVICES.lock()).collect();
    #[cfg(feature = "vfs_c2j2b_candidate")]
    return unique_reserved_source(candidates, crate::vfs_n1j_test::automatic_storage_parent);
    #[cfg(not(feature = "vfs_c2j2b_candidate"))]
    unique_reserved_source(candidates, crate::vfs_n1j_test::reserves_storage_parent)
}

#[cfg(any(test, all(target_os = "none", feature = "vfs_c2j1b_candidate")))]
fn unique_reserved_source(
    candidates: impl IntoIterator<Item = (u64, u64)>,
    mut reserved: impl FnMut(u64) -> bool,
) -> Option<u64> {
    let mut sources = candidates.into_iter()
        .filter_map(|(parent, source)| reserved(parent).then_some(source));
    let source = sources.next()?;
    sources.next().is_none().then_some(source)
}

#[cfg(test)]
fn needs_mount(policy: &Policy, registry: &DeviceRegistry) -> bool {
    policy.entries.iter().flatten().any(|entry| {
        !entry.optional || devices(registry).any(|row| row.uuid == entry.uuid)
    })
}

#[cfg(target_os = "none")]
pub(crate) fn ready() -> bool {
    #[cfg(feature = "vfs_c2j3a_candidate")]
    if REQUIRED_BOOT.load(core::sync::atomic::Ordering::Acquire)
        && !crate::vfs_n1j_test::protected_boot().is_some_and(|(source, _)| {
            crate::vfs_n1j_test::committed_storage_live(source)
        })
    {
        return false;
    }
    let policy = POLICY.lock();
    let Some(policy) = policy.as_ref() else { return false };
    let registry = crate::storage::DEVICES.lock();
    let sources = policy.entries.iter().flatten().filter_map(|entry| {
        match fstab::resolve_uuid(entry.uuid, devices(&registry).map(|row| (row.id, row.uuid))) {
            Ok(id) => Some(Some(id)),
            Err(fstab::ResolveError::Missing) if entry.optional => None,
            Err(_) => Some(None),
        }
    }).collect::<alloc::vec::Vec<_>>();
    drop(registry);
    sources.into_iter().all(|id| id.is_some_and(crate::vfs_n1j_test::committed_storage_live))
}

#[cfg(target_os = "none")]
#[cfg(feature = "vfs_c2j3a_candidate")]
static REQUIRED_BOOT: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

#[cfg(all(target_os = "none", feature = "vfs_c2j3a_candidate"))]
pub(crate) fn require_protected_boot() {
    REQUIRED_BOOT.store(true, core::sync::atomic::Ordering::Release);
}

#[cfg(all(target_os = "none", feature = "vfs_c2j3a_candidate"))]
pub(crate) fn protected_boot_required() -> bool {
    REQUIRED_BOOT.load(core::sync::atomic::Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sunlight_block::{partition, MemDisk};

    fn crc(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0u32, |mut sum, byte| {
            sum ^= u32::from(*byte);
            for _ in 0..8 {
                sum = (sum >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(sum & 1));
            }
            sum
        })
    }

    fn gpt(uuid: [u8; 16]) -> partition::PartitionTable {
        let mut disk = [0u8; 100 * 512];
        disk[510..512].copy_from_slice(&[0x55, 0xaa]);
        disk[450] = 0xee;
        disk[454..458].copy_from_slice(&1u32.to_le_bytes());
        disk[458..462].copy_from_slice(&99u32.to_le_bytes());
        let mut entries = [0u8; 512];
        let esp = fstab::parse_partuuid("PARTUUID=c12a7328-f81f-11d2-ba4b-00a0c93ec93b").unwrap();
        entries[..16].copy_from_slice(&esp);
        entries[16..32].copy_from_slice(&uuid);
        entries[32..40].copy_from_slice(&10u64.to_le_bytes());
        entries[40..48].copy_from_slice(&29u64.to_le_bytes());
        for (header, peer, array) in [(1, 99, 2), (99, 1, 98)] {
            let bytes = &mut disk[header * 512..(header + 1) * 512];
            bytes[..8].copy_from_slice(b"EFI PART");
            bytes[8..12].copy_from_slice(&0x10000u32.to_le_bytes());
            bytes[12..16].copy_from_slice(&92u32.to_le_bytes());
            for (offset, word) in [(24, header), (32, peer), (40, 3), (48, 97), (72, array)] {
                bytes[offset..offset + 8].copy_from_slice(&(word as u64).to_le_bytes());
            }
            bytes[56] = 42;
            bytes[80..84].copy_from_slice(&4u32.to_le_bytes());
            bytes[84..88].copy_from_slice(&128u32.to_le_bytes());
            bytes[88..92].copy_from_slice(&crc(&entries).to_le_bytes());
            let checksum = crc(&bytes[..92]);
            bytes[16..20].copy_from_slice(&checksum.to_le_bytes());
            disk[array * 512..(array + 1) * 512].copy_from_slice(&entries);
        }
        partition::discover(&mut MemDisk::new(&mut disk)).unwrap()
    }

    #[test]
    fn configured_gpt_selects_exact_extent_and_fences_both_parent_aliases() {
        let uuid = fstab::parse_partuuid("PARTUUID=7e435232-1fd5-4704-a0bf-21de06ea232c").unwrap();
        let table = gpt(uuid);
        let mut registry = DeviceRegistry::new();
        let boot = registry.register_disk(100, WRITE | FLUSH).unwrap();
        let transport = registry.register_disk(100, WRITE | FLUSH).unwrap();
        let mut policy = Policy { entries: core::array::from_fn(|_| None) };
        policy.entries[0] = Some(Entry { uuid, optional: false });
        assert!(needs_mount(&policy, &registry));
        assert_eq!(select(&policy, &registry, transport), Ok(None));
        policy.entries[0].as_mut().unwrap().optional = true;
        assert!(!needs_mount(&policy, &registry));
        assert_eq!(select(&policy, &registry, transport), Ok(None));
        registry.register_partitions(transport, &table).unwrap();
        assert!(needs_mount(&policy, &registry));
        let source = select(&policy, &registry, transport).unwrap().unwrap();
        assert_eq!(select_usb(&policy, &registry, transport), Some(source));
        let (parent, extent) = registry.resolve_extent(source).unwrap();
        assert_eq!((parent.id, extent.start, extent.blocks), (transport, 10, 20));
        assert!(fences(Some(&policy), &registry, parent.id));
        assert!(fences(Some(&policy), &registry, extent.parent));
        assert!(!fences(Some(&policy), &registry, boot));
        assert_eq!(select(&policy, &registry, boot), Ok(None));
        registry.register_partitions(boot, &table).unwrap();
        assert!(select(&policy, &registry, transport).is_err());
        assert_eq!(select_usb(&policy, &registry, transport), None);
        assert!(fences(Some(&policy), &registry, boot));
        assert!(fences(None, &registry, boot));
    }

    #[test]
    fn configured_extents_are_selected_independently_per_parent() {
        let mut registry = DeviceRegistry::new();
        let first = registry.register_disk(100, WRITE | FLUSH).unwrap();
        let second = registry.register_disk(100, WRITE | FLUSH).unwrap();
        let first_uuid = [23; 16];
        let second_uuid = [24; 16];
        registry.register_partitions(first, &gpt(first_uuid)).unwrap();
        registry.register_partitions(second, &gpt(second_uuid)).unwrap();
        let mut policy = Policy { entries: core::array::from_fn(|_| None) };
        policy.entries[0] = Some(Entry { uuid: first_uuid, optional: false });
        policy.entries[1] = Some(Entry { uuid: second_uuid, optional: false });
        let first_source = select(&policy, &registry, first).unwrap().unwrap();
        let second_source = select(&policy, &registry, second).unwrap().unwrap();
        assert_ne!(first_source, second_source);
        for (parent, source) in [(first, first_source), (second, second_source)] {
            let (physical, extent) = registry.resolve_extent(source).unwrap();
            assert_eq!((physical.id, extent.parent, extent.start, extent.blocks), (parent, parent, 10, 20));
            assert!(fences(Some(&policy), &registry, parent));
        }
    }

    #[test]
    fn manual_source_uses_only_the_selected_physical_disk() {
        let mut registry = DeviceRegistry::new();
        let mut raw = [0; 4 * 512];
        raw[0] = 0xeb;
        raw[11..13].copy_from_slice(&512u16.to_le_bytes());
        raw[82..90].copy_from_slice(b"FAT32   ");
        let boot = registry.register_disk(4, WRITE | FLUSH).unwrap();
        let raw_table = partition::discover(&mut MemDisk::new(&mut raw)).unwrap();
        registry.register_partitions(boot, &raw_table).unwrap();
        let transport = registry.register_disk(4, WRITE | FLUSH).unwrap();
        assert_eq!(manual_source(&registry, transport), None);
        registry.register_partitions(transport, &raw_table).unwrap();
        assert_eq!(manual_source(&registry, transport), Some(transport));
        let (_, extent) = registry.resolve_extent(transport).unwrap();
        assert_eq!((extent.start, extent.blocks), (0, 4));

        let parent = registry.register_disk(100, WRITE | FLUSH).unwrap();
        registry.register_partitions(parent, &gpt([23; 16])).unwrap();
        let source = manual_source(&registry, parent).unwrap();
        let (physical, extent) = registry.resolve_extent(source).unwrap();
        assert_eq!((physical.id, extent.parent, extent.start, extent.blocks),
            (parent, parent, 10, 20));

        let mut mbr = [0; 100 * 512];
        mbr[510..512].copy_from_slice(&[0x55, 0xaa]);
        mbr[450] = 0x0c;
        mbr[454..458].copy_from_slice(&8u32.to_le_bytes());
        mbr[458..462].copy_from_slice(&10u32.to_le_bytes());
        let parent = registry.register_disk(100, WRITE | FLUSH).unwrap();
        let table = partition::discover(&mut MemDisk::new(&mut mbr)).unwrap();
        registry.register_partitions(parent, &table).unwrap();
        let source = manual_source(&registry, parent).unwrap();
        let (physical, extent) = registry.resolve_extent(source).unwrap();
        assert_eq!((physical.id, extent.parent, extent.start, extent.blocks),
            (parent, parent, 8, 10));

        mbr[466] = 0x0c;
        mbr[470..474].copy_from_slice(&40u32.to_le_bytes());
        mbr[474..478].copy_from_slice(&10u32.to_le_bytes());
        let parent = registry.register_disk(100, WRITE | FLUSH).unwrap();
        let table = partition::discover(&mut MemDisk::new(&mut mbr)).unwrap();
        registry.register_partitions(parent, &table).unwrap();
        assert_eq!(manual_source(&registry, parent), None);

        let usb = registry
            .register_disk(4, WRITE | FLUSH | sunlight_block::registry::USB)
            .unwrap();
        registry.register_partitions(usb, &raw_table).unwrap();
        assert_eq!(manual_source(&registry, usb), Some(usb));
        assert_eq!(
            unique_reserved_source(implicit_candidates(&registry), |id| id == usb),
            cfg!(feature = "vfs_c2j2b_candidate").then_some(usb)
        );
        assert_eq!(unique_reserved_source(implicit_candidates(&registry), |id| id == usb || id == transport),
            if cfg!(feature = "vfs_c2j2b_candidate") { None } else { Some(transport) });

        // The implicit producer sees only reserved physical parents. The
        // boot row has valid FAT but has no reservation.
        for (parent, source) in implicit_candidates(&registry).filter(|(id, _)| *id != boot) {
            assert_eq!(
                unique_reserved_source(implicit_candidates(&registry), |id| id == parent),
                Some(source)
            );
        }
        assert_eq!(
            unique_reserved_source(implicit_candidates(&registry), |id| id != boot),
            None
        );
        assert_eq!(unique_reserved_source(implicit_candidates(&registry), |_| false), None);
    }
}
