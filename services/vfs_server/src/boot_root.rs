//! Root construction using only the immutable boot inventory.
use sunlight_fs::{BlockDevice, FsError, RamEntry, RamFs, Tmpfs, Vfs};

pub enum BootRoot {
    Compatibility,
    Writable,
}

impl BootRoot {
    pub fn mount<D: BlockDevice>(
        self,
        vfs: &mut Vfs<D>,
        seed: &'static [RamEntry],
    ) -> Result<(), FsError> {
        self.mount_with_clock(vfs, seed, || 0)
    }

    pub fn mount_with_clock<D: BlockDevice>(
        self,
        vfs: &mut Vfs<D>,
        seed: &'static [RamEntry],
        clock: fn() -> u64,
    ) -> Result<(), FsError> {
        match self {
            Self::Compatibility => vfs.mount_ramfs("/", RamFs::new(seed)),
            Self::Writable => {
                vfs.mount_tmpfs("/", Tmpfs::new(seed).with_clock(clock)?)?;
                provision_seed_homes(vfs, seed)
            }
        }
    }
}

fn provision_seed_homes<D: BlockDevice>(
    vfs: &mut Vfs<D>,
    seed: &[RamEntry],
) -> Result<(), FsError> {
    let Some(passwd) = seed.iter().find(|entry| entry.path == "/etc/passwd" && !entry.is_dir) else {
        return Ok(());
    };
    let mut bytes = alloc::vec::Vec::new();
    bytes.try_reserve_exact(passwd.len()).map_err(|_| FsError::NoMemory)?;
    bytes.resize(passwd.len(), 0);
    let length = passwd.read(0, &mut bytes)?;
    let (entries, count) = sunlight_fs::parse_passwd(&bytes[..length]);
    let text = |field: &[u8]| field.iter().position(|byte| *byte == 0).unwrap_or(field.len());
    for account in &entries[..count] {
        let Ok(home) = core::str::from_utf8(&account.home[..text(&account.home)]) else {
            continue;
        };
        if account.uid == 0 {
            if home != "/root" {
                continue;
            }
        } else {
            let name = &account.username[..text(&account.username)];
            if !home.strip_prefix("/home/").is_some_and(|component| {
                !matches!(component, "" | "." | "..")
                    && !component.contains('/') && component.as_bytes() == name
            }) {
                continue;
            }
        }
        if matches!(vfs.stat(home), Err(FsError::NotFound)) {
            vfs.mkdir(home, account.uid, account.gid, 0o700)?;
        }
        let stat = vfs.stat(home)?;
        if stat.uid != account.uid || stat.file_type != sunlight_fs::FileType::Directory {
            continue;
        }
        for folder in sunlight_fs::ramfs::STANDARD_HOME_DIRS {
            let path = alloc::format!("{home}/{folder}");
            if matches!(vfs.stat(&path), Err(FsError::NotFound)) {
                vfs.mkdir(&path, account.uid, account.gid, 0o700)?;
            }
        }
    }
    Ok(())
}

/// Read immutable bootstrap material without opening a filesystem description.
pub fn read_seed_file(seed: &[RamEntry], path: &str, out: &mut [u8]) -> usize {
    seed.iter()
        .find(|entry| entry.path == path && !entry.is_dir)
        .and_then(|entry| entry.read(0, out).ok())
        .unwrap_or(0)
}
