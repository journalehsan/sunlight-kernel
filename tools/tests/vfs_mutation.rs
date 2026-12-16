//! Host-only device for exercising the copied channel at FAT publication.
use sunlight_block::{BlockDevice, BlockError, MemDisk, BLOCK_SIZE};
use sunlight_fat::{testimg::FatImageBuilder, Fat32, FatError};

struct Disk<F> {
    image: Vec<u8>,
    before_publish: Option<F>,
    uncertain: bool,
}

impl<F: FnOnce()> BlockDevice for Disk<F> {
    fn block_count(&self) -> u64 {
        (self.image.len() / BLOCK_SIZE) as u64
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        Ok(())
    }

    fn read_block(&mut self, lba: u64, buf: &mut [u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        MemDisk::new(&mut self.image).read_block(lba, buf)
    }

    fn write_block(&mut self, lba: u64, buf: &[u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        // Single FAT at sector 1. Cluster 2 is the root, cluster 3 the extension.
        if lba == 2 && buf[28..32] == 512u32.to_le_bytes() {
            assert_eq!(
                &self.image[BLOCK_SIZE + 12..BLOCK_SIZE + 16],
                &0x0fff_fff8u32.to_le_bytes()
            );
            assert_eq!(
                &self.image[3 * BLOCK_SIZE..4 * BLOCK_SIZE],
                &[2; BLOCK_SIZE]
            );
            assert_eq!(
                &self.image[2 * BLOCK_SIZE + 28..2 * BLOCK_SIZE + 32],
                &[0; 4]
            );
            self.before_publish.take().unwrap()();
            if self.uncertain {
                return Err(BlockError::Uncertain);
            }
        }
        MemDisk::new(&mut self.image).write_block(lba, buf)
    }
}

pub fn extend(
    payload: &[u8],
    uncertain: bool,
    before_publish: impl FnOnce(),
) -> Result<usize, FatError> {
    let mut disk = Disk {
        image: FatImageBuilder::new(1).build(),
        before_publish: Some(before_publish),
        uncertain,
    };
    let mut fs = Fat32::mount(&mut disk).unwrap();
    fs.create_file_path(b"/TEMP.BIN").unwrap();
    let result = fs.write_path(b"/TEMP.BIN", 0, payload);
    assert_eq!(fs.media_uncertain(), uncertain);
    if uncertain {
        assert_eq!(result, Err(FatError::Io));
        assert!(fs.sync().is_err());
    }
    assert!(disk.before_publish.is_none());
    assert_eq!(
        &disk.image[BLOCK_SIZE + 12..BLOCK_SIZE + 16],
        &0x0fff_fff8u32.to_le_bytes()
    );
    assert_eq!(
        &disk.image[2 * BLOCK_SIZE + 28..2 * BLOCK_SIZE + 32],
        &if uncertain { 0u32 } else { 512u32 }.to_le_bytes()
    );
    result
}
