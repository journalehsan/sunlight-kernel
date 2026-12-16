//! Native StorageCtl ABI. Mutation and legacy queries require root AND StorageAdmin.
//! INVENTORY and INVENTORY_MOUNTS are public, read-only registry/VFS snapshots.
//! IDs are boot-local opaque identities, never /state trust authorizations.
use crate::ServiceCapability;

pub const ENUMERATE: u64 = 0;
pub const MOUNT_FAT32: u64 = 1;
pub const LIST_MOUNTS: u64 = 2;
pub const UNMOUNT: u64 = 3;
pub const INVENTORY: u64 = 4;
pub const INVENTORY_MOUNTS: u64 = 5;
pub const ABORT_PREPARATION: u64 = 6;
pub const PUBLISH_PREPARATION: u64 = 7;
/// Return the reserved source for the implicit /mnt producer, or zero.
pub const AUTOMATIC_MNT_SOURCE: u64 = 8;
pub const PUBLISH_RUNTIME: u64 = 9;
pub const RETIRE_RUNTIME: u64 = 10;
pub const ACCESS_STATUS: u64 = 11;

pub mod runtime_resource {
    pub const ID: u64 = 1;
    pub const REPLACEMENT_ID: u64 = 2;
    pub const WAYLAND_PLUGIN_ID: u64 = 3;
    pub const WAYLAND_PLUGIN_INPUT: &str = "/mnt/qt/plugins/platforms/libqwayland.so";
    pub const WAYLAND_PLUGIN_PATH: &str = "/run/libqwayland.so";
    pub const WAYLAND_PLUGIN_SHA256: [u8; 32] = [
        0x17, 0x6f, 0xec, 0xf2, 0xd8, 0x29, 0x24, 0x16,
        0x46, 0x52, 0xe1, 0xf4, 0x50, 0xb3, 0xc5, 0x25,
        0x9c, 0xf3, 0xae, 0xf4, 0xfe, 0x33, 0xe3, 0x0c,
        0x78, 0xe6, 0x8a, 0x93, 0x19, 0xb6, 0x11, 0xc3,
    ];
    pub const REPLACEMENT_INPUT: &str = "/mnt/mapnext";
    pub const REPLACEMENT_SHA256: [u8; 32] = [
        83, 108, 224, 198, 39, 222, 78, 211, 118, 142, 23, 115, 252, 93, 215, 241,
        22, 45, 116, 221, 205, 106, 21, 128, 87, 115, 148, 200, 99, 84, 193, 191,
    ];
    pub const INPUT: &str = "/mnt/mapdata";
    pub const STAGE: &str = "/root/.runtime-resource.stage";
    pub const DESTINATION: &str = "/run/runtime-resource";
    pub const SIZE: usize = 18_664;
    pub const SHA256: [u8; 32] = [
        0xf2, 0x83, 0x68, 0x54, 0xe3, 0xdc, 0x0d, 0x4a,
        0xf0, 0x0f, 0xf2, 0x06, 0x81, 0xa1, 0x6f, 0xaa,
        0x08, 0x99, 0x5a, 0x93, 0xc3, 0xfb, 0x42, 0xfb,
        0x9d, 0xf0, 0x22, 0xd7, 0x09, 0xbe, 0xc5, 0xf5,
    ];
    pub struct Resource {
        pub id: u64,
        pub input: &'static str,
        pub destination: &'static str,
        pub size: usize,
        pub sha256: [u8; 32],
    }

    pub const FIXTURES: &[Resource] = &[
        Resource { id: ID, input: INPUT, destination: DESTINATION, size: SIZE, sha256: SHA256 },
        Resource { id: REPLACEMENT_ID, input: REPLACEMENT_INPUT, destination: DESTINATION,
            size: SIZE, sha256: REPLACEMENT_SHA256 },
    ];
    pub const QT_PLUGINS: &[Resource] = &[
        Resource { id: WAYLAND_PLUGIN_ID, input: WAYLAND_PLUGIN_INPUT, destination: WAYLAND_PLUGIN_PATH,
            size: SIZE, sha256: WAYLAND_PLUGIN_SHA256 },
        Resource { id: 4, input: "/mnt/qt/plugins/wayland-shell-integration/libxdg-shell.so",
            destination: "/run/wayland-shell-integration/libxdg-shell.so", size: 109_640,
            sha256: [0x1e,0x80,0x05,0x4d,0x48,0xc8,0xd2,0x13,0xd8,0x17,0x34,0x63,0x65,0x6d,0x56,0x78,
                0xe1,0x23,0xec,0xc6,0xfd,0x53,0xcf,0xd6,0x06,0xf7,0x57,0x94,0x47,0x72,0x51,0x0b] },
        Resource { id: 5, input: "/mnt/qt/plugins/imageformats/libqsvg.so",
            destination: "/run/imageformats/libqsvg.so", size: 26848,
            sha256: [0xc4,0x14,0x5c,0xb8,0x52,0xfe,0x3f,0x2a,0x3b,0x8d,0x71,0xf2,0x2c,0xd6,0x9e,0x5b,
                0xab,0x9b,0xcb,0x37,0x63,0x60,0x5c,0xd6,0xf7,0xe8,0xd9,0x02,0xe6,0xac,0x3c,0x12] },
        Resource { id: 6, input: "/mnt/qt/plugins/iconengines/libqsvgicon.so",
            destination: "/run/iconengines/libqsvgicon.so", size: 63712,
            sha256: [0x5d,0xfa,0x40,0x50,0x35,0xa2,0xb4,0x68,0xf5,0xa6,0xdf,0x94,0x49,0x69,0xc6,0x10,
                0x5e,0x97,0xec,0xa0,0xd5,0xb7,0xa2,0xf3,0xa3,0x52,0x18,0x55,0x60,0xbb,0xa5,0x69] },
        Resource { id: 7, input: "/mnt/qt/plugins/platformthemes/libsunlightplatformtheme.so",
            destination: "/run/platformthemes/libsunlightplatformtheme.so", size: 38448,
            sha256: [0xc3,0x1c,0x31,0xae,0x1f,0x4c,0xdf,0x8c,0xee,0x9d,0xe4,0x31,0xb9,0x86,0xfa,0x87,
                0x52,0xf7,0x0f,0x2d,0x4b,0xe6,0x65,0xf1,0x66,0xb8,0x5e,0xe0,0xb5,0x67,0x0f,0x57] },
    ];
    pub fn resources() -> impl Iterator<Item = &'static Resource> {
        FIXTURES.iter().chain(QT_PLUGINS)
    }
}
pub const AUTOMATIC_MNT_TARGET: &str = "/mnt";
pub const PROTECTED_BOOT_HANDOFF_SYSCALL: u64 = 0xf1cf;
pub const PROTECTED_BOOT_ATTACHMENT: u64 = 1;
pub const PRIVATE_USER_DATA_ATTACHMENT: u64 = 2;
/// First 64 bytes match ENUMERATE; GPT UUID at 64, type UUID at 80.
pub const INVENTORY_RECORD_SIZE: usize = 96;
pub const MAX_DEVICES: usize = 258;
pub fn read_only(op: u64) -> bool {
    matches!(op, INVENTORY | INVENTORY_MOUNTS | ACCESS_STATUS)
}
pub const DEVICE_RECORD_SIZE: usize = 64;
pub const MOUNT_RECORD_SIZE: usize = 160;
pub const TARGET_MAX: usize = 128;
pub const SERVICE_MOUNT_BIT: u64 = 1 << 63;

/// Complete a mount on either the legacy or transactional StorageCtl ABI.
pub fn mount_fat32(
    source: u64,
    target: u64,
    mut control: impl FnMut(u64, u64, u64) -> Result<u64, i64>,
) -> Result<(), i64> {
    let token = control(MOUNT_FAT32, source, target)?;
    if token == 0 {
        return Ok(());
    }
    let result = match control(PUBLISH_PREPARATION, token, 0) {
        Ok(0) => return Ok(()),
        Ok(_) => -5,
        Err(errno) => errno,
    };
    let _ = control(ABORT_PREPARATION, token, 0);
    Err(result)
}

pub fn service_mount_id(epoch: u64, mount: u64) -> Option<u64> {
    (epoch != 0 && epoch < (1 << 31) && mount != 0 && mount <= u32::MAX as u64)
        .then_some(SERVICE_MOUNT_BIT | (epoch << 32) | mount)
}

pub fn local_mount_id(epoch: u64, id: u64) -> Option<u64> {
    let mount = id & u32::MAX as u64;
    (service_mount_id(epoch, mount) == Some(id)).then_some(mount)
}

pub fn mount_record(id: u64, source: u64, protected: bool, path: &str)
    -> Option<[u8; MOUNT_RECORD_SIZE]>
{
    if path.len() >= TARGET_MAX {
        return None;
    }
    let mut record = [0; MOUNT_RECORD_SIZE];
    for (slot, word) in record.chunks_exact_mut(8)
        .zip([id, source, u64::from(protected), path.len() as u64])
    {
        slot.copy_from_slice(&word.to_le_bytes());
    }
    record[32..32 + path.len()].copy_from_slice(path.as_bytes());
    Some(record)
}
pub const FIXTURE_CALLER_PID: u64 = 39000;
pub const FIXTURE_RETIRING_PID: u64 = 39001;
pub const FIXTURE_LINUX_PID: u64 = 39002;

/// Call only with credentials obtained from the kernel's current process.
/// An unrestricted legacy lookup profile is not an explicit admin grant.
pub fn authorized(uid: u32, capabilities: Option<u64>) -> bool {
    uid == 0 && capabilities.is_some_and(|mask| mask & ServiceCapability::StorageAdmin.bit() != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mount_completes_publication_or_aborts_exact_preparation() {
        for (prepare, publish, expected, operations) in [
            (Ok(0), Ok(0), Ok(()), &[MOUNT_FAT32][..]),
            (Err(-16), Ok(0), Err(-16), &[MOUNT_FAT32][..]),
            (Ok(23), Ok(0), Ok(()), &[MOUNT_FAT32, PUBLISH_PREPARATION][..]),
            (Ok(23), Err(-5), Err(-5), &[MOUNT_FAT32, PUBLISH_PREPARATION, ABORT_PREPARATION][..]),
        ] {
            let mut remaining = operations.iter();
            let result = mount_fat32(17, 19, |op, value, pointer| {
                assert_eq!(remaining.next(), Some(&op));
                match op {
                    MOUNT_FAT32 => {
                        assert_eq!((value, pointer), (17, 19));
                        prepare
                    }
                    PUBLISH_PREPARATION => {
                        assert_eq!((value, pointer), (23, 0));
                        publish
                    }
                    ABORT_PREPARATION => {
                        assert_eq!((value, pointer), (23, 0));
                        Err(-2)
                    }
                    _ => unreachable!(),
                }
            });
            assert_eq!(result, expected);
            assert_eq!(remaining.next(), None);
        }
    }

    #[test]
    fn service_ids_bind_epoch_and_mount_incarnation() {
        let old = service_mount_id(7, 2).unwrap();
        assert_eq!(local_mount_id(7, old), Some(2));
        assert_eq!(local_mount_id(8, old), None);
        assert_eq!(local_mount_id(7, 2), None);
        assert_ne!(service_mount_id(7, 10), Some(old));
        assert_eq!(service_mount_id(1 << 31, 2), None);
    }
    #[test]
    fn only_explicit_inventory_operations_are_public() {
        for op in [
            ENUMERATE, LIST_MOUNTS, MOUNT_FAT32, UNMOUNT,
            ABORT_PREPARATION, PUBLISH_PREPARATION, u64::MAX,
        ] {
            assert!(!read_only(op));
        }
        assert!(read_only(INVENTORY));
        assert!(read_only(INVENTORY_MOUNTS));
    }
    #[test]
    fn requires_real_root_and_explicit_capability() {
        let admin = ServiceCapability::StorageAdmin.bit();
        assert!(!authorized(0, None));
        assert!(!authorized(0, Some(0)));
        assert!(!authorized(1000, Some(admin)));
        assert!(!authorized(0, Some(ServiceCapability::Vfs.bit())));
        assert!(authorized(0, Some(admin)));
    }
}
