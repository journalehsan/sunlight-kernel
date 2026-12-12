use sunlight_block::{BlockDevice, BlockError, BLOCK_SIZE};

mod write;
mod timestamp;
pub use write::FatError;

/// FAT32 cluster-chain terminator range (>= 0x0FFFFFF8) and reserved entries.
const FAT_ENTRY_MASK: u32 = 0x0FFF_FFFF;
const FAT_EOC: u32 = 0x0FFF_FFF8;

const ATTR_DIRECTORY: u8 = 0x10;
const ATTR_VOLUME_ID: u8 = 0x08;
const ATTR_LFN: u8 = 0x0F;
const MAX_LFN: usize = 255;
pub(super) const MAX_LFN_SLOTS: usize = 20;

/// Maximum formatted 8.3 name length: 8 + '.' + 3.
pub const MAX_NAME_83: usize = 12;

/// Minimal FAT32 driver over any [`BlockDevice`].
///
/// No heap allocation; designed for no_std kernel and server use.
pub struct Fat32<D: BlockDevice> {
    dev: MountIo<D>,
    pub(super) spc: u8,        // sectors per cluster
    pub(super) fat_start: u32, // first FAT sector (LBA)
    pub(super) fat_size: u32,
    pub(super) num_fats: u8,
    pub(super) fds: u32, // first data sector (LBA)
    pub(super) rc: u32,  // root cluster number
    pub(super) cluster_count: u32,
    pub(super) free_clusters: Option<u32>,
    fsinfo_sectors: [Option<u32>; 2],
    fsinfo_invalidated: bool,
    clock: fn() -> u64,
}

impl<D: BlockDevice> Fat32<D> {
    pub fn device(&self) -> &D {
        &self.dev.inner
    }
    pub fn media_uncertain(&self) -> bool { self.dev.failure.is_some() }
}

struct MountIo<D> {
    inner: D,
    failure: Option<BlockError>,
    modified: bool,
}

impl<D: BlockDevice> MountIo<D> {
    fn admit(&self) -> Result<(), BlockError> {
        self.failure.map_or(Ok(()), Err)
    }

    /// Latch the first ambiguous outcome. A mutation-related latch notifies the
    /// provider before the failing call returns; read-only latches stay local
    /// because no medium mutation was submitted.
    fn latch(&mut self, error: BlockError, notify: bool) {
        if self.failure.is_none() {
            self.failure = Some(error);
            if notify {
                self.inner.mutation_uncertain();
            }
        }
    }

    fn read_block(&mut self, lba: u64, buf: &mut [u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        self.admit()?;
        // A cache miss can evict a dirty slot, so a read failure is retained
        // locally; it does not itself prove a medium mutation was submitted.
        self.inner.read_block(lba, buf).inspect_err(|error| self.latch(*error, false))
    }

    fn write_block(&mut self, lba: u64, buf: &[u8; BLOCK_SIZE]) -> Result<(), BlockError> {
        self.admit()?;
        match self.inner.write_block(lba, buf) {
            Ok(()) => {
                self.modified = true;
                Ok(())
            }
            Err(error) => {
                if !self.inner.write_rejected(error) {
                    self.latch(error, true);
                }
                Err(error)
            }
        }
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        self.admit()?;
        match self.inner.flush() {
            Ok(()) => Ok(()),
            Err(error) => {
                self.latch(error, true);
                Err(error)
            }
        }
    }
}

/// Result of a path lookup: enough to read the object later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FatStat {
    pub first_cluster: u32,
    pub size: u32,
    pub is_dir: bool,
    pub read_only: bool,
    pub mtime_ns: u64,
}

/// Parsed FAT32 directory entry (subset of fields we need).
#[derive(Clone, Copy)]
pub(super) struct SlotLocation {
    pub(super) lba: u64,
    pub(super) offset: u16,
}

impl SlotLocation {
    const EMPTY: Self = Self { lba: 0, offset: 0 };
}

#[derive(Clone, Copy)]
pub(super) struct DirEntry {
    pub(super) name: [u8; 11],
    pub(super) display_name: [u8; MAX_LFN],
    pub(super) display_len: u8,
    pub(super) cluster: u32,
    pub(super) size: u32,
    pub(super) attr: u8,
    pub(super) modified: [u8; 4],
    pub(super) short_location: SlotLocation,
    pub(super) lfn_locations: [SlotLocation; MAX_LFN_SLOTS],
    pub(super) lfn_count: u8,
}

impl<D: BlockDevice> Fat32<D> {
    /// Parse the BPB from LBA 0 and validate FAT32 signature.
    /// Returns None if not FAT32 or read fails.
    pub fn mount(mut dev: D) -> Option<Self> {
        let mut s = [0u8; BLOCK_SIZE];
        dev.read_block(0, &mut s).ok()?;

        let bps = u16::from_le_bytes([s[11], s[12]]);
        let spc = s[13];
        let reserved = u16::from_le_bytes([s[14], s[15]]) as u32;
        let num_fats = s[16] as u32;
        let root_ent_cnt = u16::from_le_bytes([s[17], s[18]]);
        let fat16_size = u16::from_le_bytes([s[22], s[23]]);
        let fat32_size = u32::from_le_bytes([s[36], s[37], s[38], s[39]]);
        let root_cluster = u32::from_le_bytes([s[44], s[45], s[46], s[47]]);
        let info = u32::from(u16::from_le_bytes([s[48], s[49]]));
        let backup = u32::from(u16::from_le_bytes([s[50], s[51]]));
        let total16 = u16::from_le_bytes([s[19], s[20]]) as u32;
        let total32 = u32::from_le_bytes([s[32], s[33], s[34], s[35]]);
        let total_sectors = if total16 != 0 { total16 } else { total32 };

        // FAT32 must have bytes_per_sector=512, zero fat16_size and root_ent_cnt
        if bps != 512 || root_ent_cnt != 0 || fat16_size != 0 || fat32_size == 0 {
            return None;
        }
        if !spc.is_power_of_two()
            || spc > 128
            || root_cluster < 2
            || num_fats == 0
            || reserved == 0
            || total_sectors as u64 > dev.block_count()
        {
            return None;
        }
        // Check file-system type string at offset 82
        if &s[82..90] != b"FAT32   " {
            return None;
        }

        let fds = reserved.checked_add(num_fats.checked_mul(fat32_size)?)?;
        if total_sectors <= fds {
            return None;
        }
        let cluster_count = (total_sectors - fds) / spc as u32;
        if cluster_count == 0
            || root_cluster - 2 >= cluster_count
            || cluster_count.checked_add(2)? > fat32_size.checked_mul(128)?
        {
            return None;
        }
        let primary_info = (info != 0 && info < reserved && info != backup).then_some(info);
        let backup_info = primary_info
            .filter(|_| backup != 0 && backup < reserved)
            .map(|sector| backup + sector)
            .filter(|&sector| sector < reserved);
        Some(Fat32 {
            dev: MountIo { inner: dev, failure: None, modified: false },
            spc,
            fat_start: reserved,
            fat_size: fat32_size,
            num_fats: num_fats as u8,
            fds,
            rc: root_cluster,
            cluster_count,
            free_clusters: None,
            fsinfo_sectors: [primary_info, backup_info],
            fsinfo_invalidated: false,
            clock: || 0,
        })
    }

    /// Supply UTC Unix time in nanoseconds. Zero means no clock sample.
    pub fn with_clock(mut self, clock: fn() -> u64) -> Self {
        self.clock = clock;
        self
    }

    /// Establish an allocation baseline from the same FAT copy used by
    /// allocation. Never trust the optional on-disk FSInfo count. The
    /// caller selects the maximum scan cost at mount, before publication.
    pub fn sample_capacity(&mut self, max_sectors: u32) -> Result<(), FatError> {
        self.free_clusters = None;
        const ENTRIES: u32 = (BLOCK_SIZE / 4) as u32;
        let limit = self.cluster_count + 2;
        let sectors = limit.div_ceil(ENTRIES);
        if sectors > max_sectors {
            return Ok(());
        }
        let mut free = 0;
        let mut bytes = [0; BLOCK_SIZE];
        for sector in 0..sectors {
            self.dev
                .read_block(u64::from(self.fat_start) + u64::from(sector), &mut bytes)
                .map_err(|_| FatError::Io)?;
            for (slot, entry) in bytes.chunks_exact(4).enumerate() {
                let cluster = sector * ENTRIES + slot as u32;
                if (2..limit).contains(&cluster)
                    && u32::from_le_bytes(entry.try_into().unwrap()) & FAT_ENTRY_MASK == 0
                {
                    free += 1;
                }
            }
        }
        self.free_clusters = Some(free);
        Ok(())
    }

    /// Allocation units are FAT data clusters, excluding reserved sectors
    /// and the FAT itself. There is no reserved pool for privileged users.
    pub fn capacity(&self) -> Option<(u32, u32, u32)> {
        self.dev.admit().ok()?;
        self.free_clusters
            .map(|free| (self.cluster_bytes() as u32, self.cluster_count, free))
    }

    pub(super) fn cluster_lba(&self, cluster: u32) -> u64 {
        (self.fds + (cluster - 2) * self.spc as u32) as u64
    }

    pub(super) fn cluster_bytes(&self) -> usize {
        self.spc as usize * BLOCK_SIZE
    }

    /// Follow the FAT chain one step. Returns None at end-of-chain or error.
    fn next_cluster(
        &mut self,
        cluster: u32,
        cached_lba: &mut Option<u64>,
        sector: &mut [u8; BLOCK_SIZE],
    ) -> Option<u32> {
        let byte = cluster as u64 * 4;
        let lba = self.fat_start as u64 + byte / BLOCK_SIZE as u64;
        let off = (byte % BLOCK_SIZE as u64) as usize;

        if *cached_lba != Some(lba) {
            self.dev.read_block(lba, sector).ok()?;
            *cached_lba = Some(lba);
        }

        let val = u32::from_le_bytes([sector[off], sector[off + 1], sector[off + 2], sector[off + 3]])
            & FAT_ENTRY_MASK;
        if val >= FAT_EOC || val < 2 {
            None
        } else {
            Some(val)
        }
    }

    /// Walk all live entries of the directory starting at `cluster`, following
    /// the FAT chain. `f` returns false to stop early. Returns None on I/O error.
    fn walk_dir(&mut self, cluster: u32, f: &mut dyn FnMut(&DirEntry) -> bool) -> Option<()> {
        let mut cluster = cluster;
        let mut sec = [0u8; BLOCK_SIZE];
        let mut lfn = [0xFFu8; MAX_LFN];
        let mut lfn_checksum = 0u8;
        let mut lfn_expected = 0u8;
        let mut lfn_valid = false;
        let mut lfn_locations = [SlotLocation::EMPTY; MAX_LFN_SLOTS];
        let mut lfn_count = 0u8;
        for _ in 0..self.cluster_count {
            if !(2..self.cluster_count + 2).contains(&cluster) {
                return None;
            }
            let lba = self.cluster_lba(cluster);
            for s_off in 0..self.spc as u64 {
                self.dev.read_block(lba + s_off, &mut sec).ok()?;
                for i in 0..(BLOCK_SIZE / 32) {
                    let o = i * 32;
                    if sec[o] == 0x00 {
                        return Some(()); // end of directory
                    }
                    if sec[o] == 0xE5 {
                        lfn_valid = false;
                        lfn_count = 0;
                        continue; // deleted
                    }
                    let attr = sec[o + 11];
                    if attr == ATTR_LFN {
                        let ordinal = sec[o] & 0x1F;
                        let is_last = sec[o] & 0x40 != 0;
                        if ordinal == 0 || ordinal as usize * 13 > MAX_LFN + 12 {
                            lfn_valid = false;
                            continue;
                        }
                        if is_last {
                            lfn.fill(0xFF);
                            lfn_checksum = sec[o + 13];
                            lfn_expected = ordinal;
                            lfn_valid = true;
                            lfn_count = 0;
                        }
                        if !lfn_valid
                            || ordinal != lfn_expected
                            || sec[o + 13] != lfn_checksum
                            || !decode_lfn_part(&sec[o..o + 32], ordinal, &mut lfn)
                        {
                            lfn_valid = false;
                        } else {
                            if (lfn_count as usize) < MAX_LFN_SLOTS {
                                lfn_locations[lfn_count as usize] = SlotLocation {
                                    lba: lba + s_off,
                                    offset: o as u16,
                                };
                                lfn_count += 1;
                            } else {
                                lfn_valid = false;
                            }
                            lfn_expected = lfn_expected.saturating_sub(1);
                        }
                        continue;
                    }
                    if attr & ATTR_VOLUME_ID != 0 {
                        lfn_valid = false;
                        continue;
                    }
                    let mut name = [0u8; 11];
                    name.copy_from_slice(&sec[o..o + 11]);
                    let mut display_name = [0u8; MAX_LFN];
                    let display_len = if lfn_valid
                        && lfn_expected == 0
                        && short_name_checksum(&name) == lfn_checksum
                    {
                        let len = lfn
                            .iter()
                            .position(|&byte| byte == 0 || byte == 0xFF)
                            .unwrap_or(MAX_LFN);
                        display_name[..len].copy_from_slice(&lfn[..len]);
                        len as u8
                    } else {
                        let mut short = [0u8; MAX_NAME_83];
                        let len = format_83(&name, &mut short);
                        display_name[..len].copy_from_slice(&short[..len]);
                        len as u8
                    };
                    let chi = u16::from_le_bytes([sec[o + 20], sec[o + 21]]) as u32;
                    let clo = u16::from_le_bytes([sec[o + 26], sec[o + 27]]) as u32;
                    let entry = DirEntry {
                        name,
                        display_name,
                        display_len,
                        cluster: (chi << 16) | clo,
                        size: u32::from_le_bytes([
                            sec[o + 28],
                            sec[o + 29],
                            sec[o + 30],
                            sec[o + 31],
                        ]),
                        attr,
                        modified: sec[o + 22..o + 26].try_into().unwrap(),
                        short_location: SlotLocation {
                            lba: lba + s_off,
                            offset: o as u16,
                        },
                        lfn_locations,
                        lfn_count: if lfn_valid { lfn_count } else { 0 },
                    };
                    lfn_valid = false;
                    lfn_count = 0;
                    if !f(&entry) {
                        return Some(());
                    }
                }
            }
            let next = self.read_fat_entry(cluster).ok()?;
            if next >= FAT_EOC {
                return Some(());
            }
            cluster = next;
        }
        None
    }

    /// Look up `name8` + `ext3` in the directory rooted at `cluster`.
    pub(super) fn find_in_dir(&mut self, cluster: u32, component: &[u8]) -> Option<DirEntry> {
        self.find_entry(cluster, component).ok()
    }

    fn find_entry(&mut self, cluster: u32, component: &[u8]) -> Result<DirEntry, FatError> {
        let mut found: Option<DirEntry> = None;
        self.walk_dir(cluster, &mut |entry| {
            if entry.display_name[..entry.display_len as usize].eq_ignore_ascii_case(component) {
                found = Some(*entry);
                false
            } else {
                true
            }
        }).ok_or(FatError::Io)?;
        found.ok_or(FatError::NotFound)
    }

    /// Resolve a path (bytes, '/'-separated, any depth) to its entry.
    /// `b"/"` and `b""` resolve to the root directory.
    pub fn stat_path(&mut self, path: &[u8]) -> Option<FatStat> {
        self.dev.admit().ok()?;
        let mut current = FatStat {
            first_cluster: self.rc,
            size: 0,
            is_dir: true,
            read_only: false,
            mtime_ns: 0,
        };
        for component in path.split(|&b| b == b'/') {
            if component.is_empty() {
                continue;
            }
            if !current.is_dir {
                return None; // path descends through a file
            }
            let entry = self.find_in_dir(current.first_cluster, component)?;
            current = FatStat {
                first_cluster: entry.cluster,
                size: entry.size,
                is_dir: entry.attr & ATTR_DIRECTORY != 0,
                read_only: entry.attr & 1 != 0,
                mtime_ns: timestamp::decode(entry.modified),
            };
        }
        Some(current)
    }

    /// Resolve a path to its on-disk spelling and short-entry locator.
    /// The root has no short entry and uses the reserved locator (0, 0).
    pub fn locate_path(
        &mut self,
        path: &[u8],
        output: &mut [u8],
    ) -> Result<(usize, (u64, u16)), FatError> {
        let mut directory = self.rc;
        let mut is_dir = true;
        let mut location = (0, 0);
        let mut len = 0;
        for component in path.split(|&byte| byte == b'/').filter(|part| !part.is_empty()) {
            if !is_dir {
                return Err(FatError::NotDirectory);
            }
            let entry = self.find_entry(directory, component)?;
            let name = &entry.display_name[..entry.display_len as usize];
            let end = len + 1 + name.len();
            if end > output.len() {
                return Err(FatError::InvalidName);
            }
            output[len] = b'/';
            output[len + 1..end].copy_from_slice(name);
            len = end;
            location = (entry.short_location.lba, entry.short_location.offset);
            directory = entry.cluster;
            is_dir = entry.attr & ATTR_DIRECTORY != 0;
        }
        if len == 0 {
            *output.first_mut().ok_or(FatError::InvalidName)? = b'/';
            len = 1;
        }
        Ok((len, location))
    }

    /// Read file content starting at `offset` into `out`, following the FAT
    /// cluster chain. `first_cluster`/`file_size` come from [`Fat32::stat_path`].
    /// Returns bytes read (0 when `offset` is at or past EOF).
    pub fn read_at(
        &mut self,
        first_cluster: u32,
        file_size: u32,
        offset: usize,
        out: &mut [u8],
    ) -> Option<usize> {
        let total = (file_size as usize).saturating_sub(offset).min(out.len());
        if total == 0 {
            return Some(0);
        }
        if first_cluster < 2 {
            return None; // non-empty file must have a data cluster
        }

        let cb = self.cluster_bytes();
        let mut cluster = first_cluster;
        // A positional read can walk many adjacent entries in one FAT sector.
        // Keep it only for this read, which holds exclusive access to the FAT.
        let mut cached_lba = None;
        let mut fat_sector = [0; BLOCK_SIZE];
        for _ in 0..offset / cb {
            cluster = self.next_cluster(cluster, &mut cached_lba, &mut fat_sector)?;
        }

        let mut pos = offset % cb; // byte position within the current cluster
        let mut written = 0usize;
        let mut sec = [0u8; BLOCK_SIZE];
        while written < total {
            let s_idx = (pos / BLOCK_SIZE) as u64;
            let s_off = pos % BLOCK_SIZE;
            self.dev
                .read_block(self.cluster_lba(cluster) + s_idx, &mut sec)
                .ok()?;

            let chunk = (BLOCK_SIZE - s_off).min(total - written);
            out[written..written + chunk].copy_from_slice(&sec[s_off..s_off + chunk]);
            written += chunk;
            pos += chunk;

            if pos == cb {
                pos = 0;
                cluster = match self.next_cluster(cluster, &mut cached_lba, &mut fat_sector) {
                    Some(c) => c,
                    None => break,
                };
            }
        }
        Some(written)
    }

    /// Read a whole file at `path` into `out`. Returns bytes read.
    pub fn read_file(&mut self, path: &[u8], out: &mut [u8]) -> Option<usize> {
        let stat = self.stat_path(path)?;
        if stat.is_dir {
            return None;
        }
        self.read_at(stat.first_cluster, stat.size, 0, out)
    }

    /// List the directory at `path`. Calls `f(name, is_dir, size)` per entry
    /// with the formatted 8.3 name (e.g. b"HELLO.TXT"); `f` returns false to
    /// stop early. Returns None if `path` is not a directory or on I/O error.
    pub fn read_dir_raw(
        &mut self,
        path: &[u8],
        f: &mut dyn FnMut(&[u8], bool, u32) -> bool,
    ) -> Option<()> {
        let stat = self.stat_path(path)?;
        if !stat.is_dir {
            return None;
        }
        self.read_dir_cluster(stat.first_cluster, &mut |name, dir, size, _| f(name, dir, size))
    }

    pub fn read_dir_cluster(
        &mut self,
        cluster: u32,
        f: &mut dyn FnMut(&[u8], bool, u32, (u64, u16)) -> bool,
    ) -> Option<()> {
        self.walk_dir(cluster, &mut |entry| {
            f(
                &entry.display_name[..entry.display_len as usize],
                entry.attr & ATTR_DIRECTORY != 0,
                entry.size,
                (entry.short_location.lba, entry.short_location.offset),
            )
        })
    }

    /// Complete all pending block writes and issue the device's stable-media
    /// barrier. This fails when the backing device cannot make that promise.
    pub fn flush(&mut self) -> bool {
        self.sync().is_ok()
    }

    /// Preserve the device's barrier error for lifecycle operations.
    pub fn sync(&mut self) -> Result<(), sunlight_block::BlockError> {
        self.dev.admit()?;
        match self.dev.inner.flush() {
            Ok(()) => Ok(()),
            Err(error) => {
                if !self.dev.inner.barrier_only_failure() {
                    self.dev.latch(error, true);
                }
                Err(error)
            }
        }
    }
}

fn decode_lfn_part(raw: &[u8], ordinal: u8, out: &mut [u8; MAX_LFN]) -> bool {
    const OFFSETS: [usize; 13] = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30];
    let base = (ordinal as usize - 1) * 13;
    for (index, offset) in OFFSETS.iter().copied().enumerate() {
        let unit = u16::from_le_bytes([raw[offset], raw[offset + 1]]);
        if unit == 0 || unit == 0xFFFF {
            if base + index < MAX_LFN {
                out[base + index] = if unit == 0 { 0 } else { 0xFF };
            }
        } else if unit <= 0x7F && base + index < MAX_LFN {
            out[base + index] = unit as u8;
        } else {
            return false;
        }
    }
    true
}

pub(super) fn short_name_checksum(name: &[u8; 11]) -> u8 {
    name.iter()
        .fold(0u8, |sum, byte| sum.rotate_right(1).wrapping_add(*byte))
}

/// Convert an ASCII filename component to FAT32 8.3 form (uppercase, space-padded).
pub(super) fn parse_83(component: &[u8]) -> Option<([u8; 8], [u8; 3])> {
    let mut name = [b' '; 8];
    let mut ext = [b' '; 3];

    if let Some(dot) = component.iter().position(|&b| b == b'.') {
        let base = &component[..dot];
        let xtn = &component[dot + 1..];
        if base.len() > 8 || xtn.len() > 3 || base.is_empty() {
            return None;
        }
        for (i, &c) in base.iter().enumerate() {
            name[i] = c.to_ascii_uppercase();
        }
        for (i, &c) in xtn.iter().enumerate() {
            ext[i] = c.to_ascii_uppercase();
        }
    } else {
        if component.len() > 8 || component.is_empty() {
            return None;
        }
        for (i, &c) in component.iter().enumerate() {
            name[i] = c.to_ascii_uppercase();
        }
    }
    Some((name, ext))
}

/// Format an on-disk 11-byte name as "NAME.EXT". Returns the length used.
pub(super) fn format_83(raw: &[u8; 11], out: &mut [u8; MAX_NAME_83]) -> usize {
    let base_len = raw[..8]
        .iter()
        .rposition(|&b| b != b' ')
        .map_or(0, |i| i + 1);
    let ext_len = raw[8..11]
        .iter()
        .rposition(|&b| b != b' ')
        .map_or(0, |i| i + 1);

    out[..base_len].copy_from_slice(&raw[..base_len]);
    let mut len = base_len;
    if ext_len > 0 {
        out[len] = b'.';
        out[len + 1..len + 1 + ext_len].copy_from_slice(&raw[8..8 + ext_len]);
        len += 1 + ext_len;
    }
    len
}
