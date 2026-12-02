#![no_std]

#[cfg(any(test, feature = "testutil"))]
extern crate alloc;
#[cfg(test)]
extern crate std;

mod fat;
pub mod share;
#[cfg(any(test, feature = "testutil"))]
pub mod testimg;

pub use fat::{Fat32, FatError, FatStat, MAX_NAME_83};
pub use share::{FatShareFile, FatSharePage, FAT_SHARE_VADDR, SHARE_MAGIC};

#[cfg(test)]
mod tests {
    mod fsinfo;
    use crate::testimg::FatImageBuilder;
    use crate::Fat32;
    use alloc::vec;
    use alloc::vec::Vec;
    use sunlight_block::MemDisk;

    fn pattern(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn rejects_sector_and_volume_geometry_outside_device() {
        for (offset, bytes) in [
            (11, [0, 16, 1, 0]),          // unsupported sector size
            (32, u32::MAX.to_le_bytes()), // exceeds device
            (36, u32::MAX.to_le_bytes()), // FAT arithmetic overflow
            (44, u32::MAX.to_le_bytes()), // root outside data area
        ] {
            let mut image = FatImageBuilder::new(1).build();
            image[offset..offset + 4].copy_from_slice(&bytes);
            assert!(Fat32::mount(MemDisk::new(&mut image)).is_none());
        }
    }

    #[test]
    fn capacity_counts_allocations_and_reclaims_clusters() {
        let mut image = FatImageBuilder::new(1).build();
        let mut fat = Fat32::mount(MemDisk::new(&mut image)).unwrap();
        fat.sample_capacity(0).unwrap();
        assert_eq!(fat.capacity(), None);
        fat.sample_capacity(u32::MAX).unwrap();
        let (unit, total, initial_free) = fat.capacity().unwrap();
        assert_eq!(unit, 512);
        assert_eq!(initial_free, total - 1); // existing root directory
        fat.create_file_path(b"/CAP.BIN").unwrap();
        assert_eq!(fat.write_path(b"/CAP.BIN", 0, &[0x5a; 513]).unwrap(), 513);
        assert_eq!(fat.capacity(), Some((unit, total, initial_free - 2)));
        fat.sample_capacity(u32::MAX).unwrap();
        assert_eq!(fat.capacity(), Some((unit, total, initial_free - 2)));
        fat.unlink_path(b"/CAP.BIN").unwrap();
        assert_eq!(fat.capacity(), Some((unit, total, initial_free)));
        fat.sample_capacity(u32::MAX).unwrap();
        assert_eq!(fat.capacity(), Some((unit, total, initial_free)));
    }

    #[test]
    fn mounts_and_reads_root_file() {
        let mut builder = FatImageBuilder::new(1);
        builder.add_file(builder.root(), "HELLO.TXT", b"boot volume\n");
        let mut image = builder.build();

        let mut fat = Fat32::mount(MemDisk::new(&mut image)).expect("mount");
        let mut out = [0u8; 32];
        let n = fat.read_file(b"/HELLO.TXT", &mut out).expect("read");
        assert_eq!(&out[..n], b"boot volume\n");
    }

    #[test]
    fn rejects_non_fat32_image() {
        let mut image = vec![0u8; 4096];
        assert!(Fat32::mount(MemDisk::new(&mut image)).is_none());
    }

    #[test]
    fn reads_multi_cluster_file_through_fat_chain() {
        // spc=1 → 512-byte clusters; 3000 bytes spans 6 chained clusters.
        let data = pattern(3000);
        let mut builder = FatImageBuilder::new(1);
        builder.add_file(builder.root(), "BIG.BIN", &data);
        let mut image = builder.build();

        let mut fat = Fat32::mount(MemDisk::new(&mut image)).expect("mount");
        let mut out = vec![0u8; 4096];
        let n = fat.read_file(b"/BIG.BIN", &mut out).expect("read");
        assert_eq!(n, 3000);
        assert_eq!(&out[..n], &data[..]);
    }

    #[test]
    fn read_at_honors_offset_across_cluster_boundary() {
        let data = pattern(129 * 512);
        let mut builder = FatImageBuilder::new(1);
        builder.add_file(builder.root(), "BIG.BIN", &data);
        let mut image = builder.build();

        let mut fat = Fat32::mount(MemDisk::new(&mut image)).expect("mount");
        let stat = fat.stat_path(b"/BIG.BIN").expect("stat");
        assert!(!stat.is_dir);
        assert_eq!(stat.size as usize, data.len());

        // Offset 700 crosses the first cluster boundary (512).
        let mut out = [0u8; 1000];
        let n = fat
            .read_at(stat.first_cluster, stat.size, 700, &mut out)
            .expect("read_at");
        assert_eq!(n, 1000);
        assert_eq!(&out[..], &data[700..1700]);

        // The chain starts at cluster 3. This read follows entries on both
        // sides of the FAT sector boundary at cluster 128.
        let offset = 124 * 512 + 400;
        let n = fat
            .read_at(stat.first_cluster, stat.size, offset, &mut out)
            .expect("read_at across FAT sectors");
        assert_eq!(n, out.len());
        assert_eq!(&out[..], &data[offset..offset + n]);

        // Reading past EOF returns 0 bytes.
        assert_eq!(
            fat.read_at(stat.first_cluster, stat.size, data.len(), &mut out),
            Some(0)
        );
    }

    #[test]
    fn resolves_nested_paths() {
        let mut builder = FatImageBuilder::new(1);
        let boot = builder.add_dir(builder.root(), "BOOT");
        let cfg = builder.add_dir(boot, "CFG");
        builder.add_file(cfg, "PHASE.TXT", b"nested!");
        let mut image = builder.build();

        let mut fat = Fat32::mount(MemDisk::new(&mut image)).expect("mount");
        let mut out = [0u8; 16];
        let n = fat
            .read_file(b"/BOOT/CFG/PHASE.TXT", &mut out)
            .expect("read");
        assert_eq!(&out[..n], b"nested!");

        assert!(fat.stat_path(b"/BOOT/CFG").expect("stat dir").is_dir);
        assert!(fat.stat_path(b"/BOOT/MISSING.TXT").is_none());
        // Descending through a file is rejected.
        assert!(fat.stat_path(b"/BOOT/CFG/PHASE.TXT/X").is_none());
    }

    #[test]
    fn read_dir_lists_formatted_names() {
        let mut builder = FatImageBuilder::new(1);
        builder.add_file(builder.root(), "HELLO.TXT", b"hi");
        builder.add_dir(builder.root(), "BOOT");
        builder.add_file(builder.root(), "NOEXT", b"x");
        let mut image = builder.build();

        let mut fat = Fat32::mount(MemDisk::new(&mut image)).expect("mount");
        let mut listed: Vec<(Vec<u8>, bool, u32)> = Vec::new();
        fat.read_dir_raw(b"/", &mut |name, is_dir, size| {
            listed.push((name.to_vec(), is_dir, size));
            true
        })
        .expect("read_dir");

        assert_eq!(listed.len(), 3);
        assert_eq!(listed[0], (b"HELLO.TXT".to_vec(), false, 2));
        assert_eq!(listed[1], (b"BOOT".to_vec(), true, 0));
        assert_eq!(listed[2], (b"NOEXT".to_vec(), false, 1));

        // Listing a file is an error.
        assert!(fat
            .read_dir_raw(b"/HELLO.TXT", &mut |_, _, _| true)
            .is_none());
    }

    #[test]
    fn creates_writes_and_reopens_long_name_state_tree() {
        let builder = FatImageBuilder::new(1);
        let mut image = builder.build();

        {
            let mut fat = Fat32::mount(MemDisk::new(&mut image)).expect("mount");
            fat.mkdir_path(b"/wiseowl-memorydb").expect("service dir");
            fat.mkdir_path(b"/wiseowl-memorydb/IDENTITY.NEW")
                .expect("staging dir");
            fat.create_file_path(b"/wiseowl-memorydb/IDENTITY.NEW/ROOT")
                .expect("root file");
            assert_eq!(
                fat.write_path(b"/wiseowl-memorydb/IDENTITY.NEW/ROOT", 0, b"identity-root")
                    .expect("write"),
                13
            );
            assert!(fat.flush());
        }

        let mut fat = Fat32::mount(MemDisk::new(&mut image)).expect("remount");
        let mut out = [0u8; 32];
        let count = fat
            .read_file(b"/wiseowl-memorydb/IDENTITY.NEW/ROOT", &mut out)
            .expect("read after remount");
        assert_eq!(&out[..count], b"identity-root");

        let mut listed = Vec::new();
        fat.read_dir_raw(b"/", &mut |name, _, _| {
            listed.push(name.to_vec());
            true
        })
        .expect("list root");
        assert_eq!(listed, [b"wiseowl-memorydb".to_vec()]);
    }

    #[test]
    fn rename_publication_never_loses_the_object() {
        let builder = FatImageBuilder::new(1);
        let mut image = builder.build();
        let mut fat = Fat32::mount(MemDisk::new(&mut image)).expect("mount");
        fat.mkdir_path(b"/IDSTAGE").expect("stage");
        fat.create_file_path(b"/IDSTAGE/HEAD").expect("head");
        fat.write_path(b"/IDSTAGE/HEAD", 0, b"committed")
            .expect("write");
        fat.rename_path(b"/IDSTAGE", b"/IDENTITY").expect("publish");
        assert!(fat.stat_path(b"/IDSTAGE").is_none());
        let mut out = [0u8; 16];
        let count = fat
            .read_file(b"/IDENTITY/HEAD", &mut out)
            .expect("published head");
        assert_eq!(&out[..count], b"committed");
    }

    #[test]
    fn modification_time_tracks_mutations_and_survives_remount() {
        use core::sync::atomic::{AtomicU64, Ordering};

        const START: u64 = 1_796_083_200_000_000_000;
        const BUCKET: u64 = 2_000_000_000;
        static TIME: AtomicU64 = AtomicU64::new(START);
        let mut image = FatImageBuilder::new(1).build();
        let dir = b"/SUB";
        let file = b"/SUB/FILE";
        let other = b"/SUB/OTHER";
        let renamed = b"/SUB/RENAMED";
        {
            let mut fat = Fat32::mount(MemDisk::new(&mut image))
                .unwrap()
                .with_clock(|| TIME.load(Ordering::Relaxed));
            fat.mkdir_path(dir).unwrap();
            assert_eq!(fat.stat_path(dir).unwrap().mtime_ns, START);
            TIME.store(START + BUCKET + 17, Ordering::Relaxed);
            fat.create_file_path(file).unwrap();
            fat.write_path(file, 0, b"one").unwrap();
            fat.write_path(file, 0, b"two").unwrap();
            assert_eq!(fat.stat_path(dir).unwrap().mtime_ns, START + BUCKET);
            assert_eq!(fat.stat_path(file).unwrap().mtime_ns, START + BUCKET);
            TIME.store(START + 2 * BUCKET, Ordering::Relaxed);
            fat.write_path(file, 0, b"six").unwrap();
            assert_eq!(fat.stat_path(file).unwrap().mtime_ns, START + 2 * BUCKET);
            TIME.store(START + 3 * BUCKET, Ordering::Relaxed);
            fat.truncate_path(file).unwrap();
            assert_eq!(fat.stat_path(file).unwrap().mtime_ns, START + 3 * BUCKET);
            fat.write_path(file, 0, b"new").unwrap();
            fat.create_file_path(other).unwrap();
            TIME.store(START + 4 * BUCKET, Ordering::Relaxed);
            fat.rename_path(file, renamed).unwrap();
            assert_eq!(fat.stat_path(dir).unwrap().mtime_ns, START + 4 * BUCKET);
            TIME.store(START + 5 * BUCKET, Ordering::Relaxed);
            fat.rename_path(renamed, other).unwrap();
            TIME.store(START + 6 * BUCKET, Ordering::Relaxed);
            fat.create_file_path(file).unwrap();
            TIME.store(START + 7 * BUCKET, Ordering::Relaxed);
            fat.unlink_path(file).unwrap();
            fat.sync().unwrap();
        }
        let mut fat = Fat32::mount(MemDisk::new(&mut image)).unwrap();
        assert_eq!(fat.stat_path(dir).unwrap().mtime_ns, START + 7 * BUCKET);
        assert_eq!(fat.stat_path(other).unwrap().mtime_ns, START + 3 * BUCKET);
        let mut bytes = [0; 3];
        assert_eq!(fat.read_file(other, &mut bytes).unwrap(), 3);
        assert_eq!(&bytes, b"new");
        assert!(fat.stat_path(file).is_none());
        assert!(fat.stat_path(renamed).is_none());
    }
}
