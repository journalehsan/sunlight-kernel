//! Service-owned regular-file descriptions. This is a trusted lifecycle API,
//! not an ordinary IPC handle interface. Tokens alone never confer authority.
use alloc::sync::Arc;
use spin::Mutex;
use sunlight_fs::{BlockDevice, FileHandle, FileStat, FsError, NullDevice, Vfs};
use sunlight_ipc::vfs_rpc::lifecycle::{Caller, RequestIds};

mod snapshot;
pub(crate) use snapshot::Snapshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    ReadWrite,
}
impl Access {
    pub(crate) fn read(self) -> bool {
        matches!(self, Self::Read | Self::ReadWrite)
    }
    pub(crate) fn write(self) -> bool {
        matches!(self, Self::Write | Self::ReadWrite)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seek {
    Start(u64),
    Current(i64),
    End(i64),
}

/// Private backend ownership; only final description destruction closes it.
pub(crate) struct File<Device: BlockDevice> {
    filesystem: Arc<Mutex<Vfs<Device>>>,
    handle: FileHandle,
    directory: bool,
    #[cfg(feature = "vfs-c2e-candidate")]
    staging: Option<alloc::string::String>,
    #[cfg(feature = "vfs-c2e-candidate")]
    sealed: bool,
    executable: Option<(Snapshot, FileStat)>,
}
impl<Device: BlockDevice> File<Device> {
    pub(crate) fn backing_addresses(&self, offset: usize, count: usize) -> Result<alloc::vec::Vec<u8>, FsError> {
        let mut bytes = alloc::vec::Vec::new();
        bytes.try_reserve_exact(count * 8).map_err(|_| FsError::NoMemory)?;
        let fs = self.filesystem.lock();
        for index in 0..count {
            let page = fs.sealed_file_page(self.handle, offset + index * 4096)?;
            bytes.extend_from_slice(&(page.as_ptr() as u64).to_le_bytes());
        }
        Ok(bytes)
    }

    pub(crate) fn trace_backing(&self, phase: &str) {
        if option_env!("SUNLIGHT_QT27") != Some("1") { return; }
        let mut fs = self.filesystem.lock();
        let pages: [usize; 5] = core::array::from_fn(|index| {
            fs.sealed_file_page(self.handle, index * 4096).expect("sealed provider page").as_ptr() as usize
        });
        let object = fs.metadata_handle(self.handle).unwrap().object_id;
        sunlight_ipc::debug_log(&alloc::format!(
            "[QT27-PAGES] {phase} object={object:?} slots={pages:?} resources={:?}",
            fs.tmpfs_resources(self.handle)));
    }
    pub(crate) fn new(filesystem: Arc<Mutex<Vfs<Device>>>, handle: FileHandle) -> Self {
        Self {
            filesystem, handle, directory: false, executable: None,
            #[cfg(feature = "vfs-c2e-candidate")]
            staging: None,
            #[cfg(feature = "vfs-c2e-candidate")]
            sealed: false,
        }
    }
}
impl<Device: BlockDevice> File<Device> {
    pub(crate) fn directory(filesystem: Arc<Mutex<Vfs<Device>>>, handle: FileHandle) -> Self {
        Self {
            filesystem, handle, directory: true, executable: None,
            #[cfg(feature = "vfs-c2e-candidate")]
            staging: None,
            #[cfg(feature = "vfs-c2e-candidate")]
            sealed: false,
        }
    }
}
impl<Device: BlockDevice> File<Device> {
    pub(crate) fn executable(mut self, bytes: Snapshot, stat: FileStat) -> Self {
        self.executable = Some((bytes, stat));
        self
    }

    pub(crate) fn executable_size(&self) -> usize {
        self.executable.as_ref().map_or(0, |(_, stat)| stat.size)
    }
}
#[cfg(feature = "vfs-c2e-candidate")]
impl<Device: BlockDevice> File<Device> {
    pub(crate) fn staging(mut self, path: alloc::string::String) -> Self {
        self.staging = Some(path);
        self
    }

    fn matches_staging(&self, fs: &mut Vfs<Device>, path: &str) -> Result<(), FsError> {
        let opened = fs.metadata_handle(self.handle)?;
        let named = fs.metadata(path)?;
        if opened.object_id.is_none() || opened.object_id != named.object_id
            || opened.mount_id != named.mount_id
        {
            return Err(FsError::BadHandle);
        }
        Ok(())
    }

    fn publish_private(
        &mut self, source: &str, destination: &str, uid: u32, gid: u32, replace: bool,
        acknowledge: impl FnOnce() -> bool,
    ) -> Result<(), FsError> {
        if self.staging.as_deref() != Some(source) {
            return Err(FsError::BadHandle);
        }
        let mut fs = self.filesystem.lock();
        self.matches_staging(&mut fs, source)?;
        fs.publish_private_if(source, destination, uid, gid,
            sunlight_ipc::vfs_rpc::file_transport::PRIVATE_MODE, replace, acknowledge)?;
        self.staging = None;
        self.sealed = true;
        Ok(())
    }
}
impl<Device: BlockDevice> Drop for File<Device> {
    fn drop(&mut self) {
        let mut fs = self.filesystem.lock();
        #[cfg(feature = "vfs-c2e-candidate")]
        if let Some(path) = self.staging.as_deref() {
            if self.matches_staging(&mut fs, path).is_ok() {
                let _ = fs.unlink(path);
            }
        }
        #[cfg(all(feature = "vfs-c2e-candidate", target_os = "none"))]
        let before = (self.staging.as_deref() == Some(sunlight_ipc::storage::runtime_resource::STAGE))
            .then(|| (fs.metadata_handle(self.handle).ok().and_then(|m| m.object_id),
                fs.tmpfs_resources(self.handle)));
        fs.close(self.handle)
            .expect("private open handle remains owned");
        if option_env!("SUNLIGHT_QT27") == Some("1") {
            if let Some(counts) = fs.tmpfs_resources(self.handle) {
                sunlight_ipc::debug_log(&alloc::format!("[QT27-CLOSE] resources={counts:?}"));
            }
        }
        #[cfg(all(feature = "vfs-c2e-candidate", target_os = "none"))]
        if let Some((object, Some(before))) = before {
            if let Some(after) = fs.tmpfs_resources(self.handle) {
                sunlight_ipc::debug_log(&alloc::format!(
                    "[RUNTIME] close object={object:?} (inodes,data,index) {before:?} -> {after:?}"));
            }
        }
    }
}
struct Description<Device: BlockDevice> {
    file: File<Device>,
    access: Access,
    offset: usize,
}
struct Entry<Device: BlockDevice> {
    owner: Caller,
    opener: Option<Caller>,
    token: u64,
    description: Arc<Mutex<Description<Device>>>,
}

/// Each registration has a bounded descriptor inventory and a nonreusing token
/// allocator. Duplicates own separate rows and share one offset and backend pin.
pub(crate) struct Table<const N: usize, Device: BlockDevice = NullDevice> {
    entries: [Option<Entry<Device>>; N],
    ids: RequestIds,
}
impl<const N: usize, Device: BlockDevice> Table<N, Device> {
    pub(crate) const fn new() -> Self {
        Self {
            entries: [const { None }; N],
            ids: RequestIds::new(),
        }
    }
    #[cfg(feature = "vfs-d1b-test")]
    pub(crate) fn len(&self) -> usize {
        self.entries.iter().flatten().count()
    }

    #[cfg(feature = "vfs-c1e2-test")]
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.iter().all(Option::is_none)
    }

    pub(crate) fn capacity(&self) -> Result<(), FsError> {
        if self.entries.iter().any(Option::is_none) {
            Ok(())
        } else {
            Err(FsError::TooManyOpenFiles)
        }
    }
    pub(crate) fn insert(
        &mut self,
        owner: Caller,
        file: File<Device>,
        access: Access,
    ) -> Result<u64, FsError> {
        self.capacity()?;
        let description = Arc::try_new(Mutex::new(Description {
            file,
            access,
            offset: 0,
        }))
        .map_err(|_| FsError::NoMemory)?;
        self.publish(owner, description)
    }
    fn publish(
        &mut self,
        owner: Caller,
        description: Arc<Mutex<Description<Device>>>,
    ) -> Result<u64, FsError> {
        let slot = self
            .entries
            .iter()
            .position(Option::is_none)
            .ok_or(FsError::TooManyOpenFiles)?;
        let token = self.ids.allocate().ok_or(FsError::TooManyOpenFiles)?;
        self.entries[slot] = Some(Entry {
            owner,
            opener: None,
            token,
            description,
        });
        Ok(token)
    }
    /// Resolve an opaque token for its exact accepted owner.
    fn index(&self, owner: Caller, token: u64) -> Result<usize, FsError> {
        self.entries
            .iter()
            .position(|entry| {
                entry.as_ref().is_some_and(|e| {
                    e.token == token && (e.owner == owner || e.opener == Some(owner))
                })
            })
            .ok_or(FsError::BadHandle)
    }
    /// Resolve a token for CLOSE only. The exact owner wins; otherwise the
    /// requester must share the owner's address space (and so its descriptor
    /// table, per the kernel transfer rule). Unrelated callers never match and
    /// an ambiguous relation is refused rather than guessed.
    fn close_index(&self, owner: Caller, token: u64) -> Result<usize, FsError> {
        if let Ok(exact) = self.index(owner, token) {
            return Ok(exact);
        }
        let mut related = self.entries.iter().enumerate().filter(|(_, entry)| {
            entry.as_ref().is_some_and(|e| {
                e.token == token && crate::runtime::transfer_owner_relation(e.owner, owner)
            })
        });
        match (related.next(), related.next()) {
            (Some((slot, _)), None) => Ok(slot),
            _ => Err(FsError::BadHandle),
        }
    }
    fn description(&self, owner: Caller, token: u64) -> Result<&Mutex<Description<Device>>, FsError> {
        Ok(&self.entries[self.index(owner, token)?]
            .as_ref()
            .unwrap()
            .description)
    }

    pub(crate) fn publish_runtime(
        &self,
        owner: Caller,
        token: u64,
        source: &str,
        destination: &str,
        authorize_commit: impl FnOnce() -> bool,
    ) -> Result<(), FsError> {
        let description = self.description(owner, token)?.lock();
        let file = &description.file;
        if !description.access.write() || file.directory || file.executable.is_some() {
            return Err(FsError::PermissionDenied);
        }
        let mut filesystem = file.filesystem.lock();
        filesystem.publish_runtime_if(
            file.handle,
            source,
            destination,
            authorize_commit,
        )
    }

    pub(crate) fn publish_verified(
        &self, owner: Caller, token: u64, artifact: u64,
        acknowledge: impl FnOnce(u64, u64) -> bool,
    ) -> Result<(), FsError> {
        use sha2::{Digest, Sha256};
        use sunlight_ipc::storage::runtime_resource as manifest;
        let resource = manifest::resources().find(|entry| entry.id == artifact)
            .ok_or(FsError::PermissionDenied)?;
        let description = self.description(owner, token)?.lock();
        let file = &description.file;
        if !description.access.write() || file.directory || file.executable.is_some() {
            return Err(FsError::PermissionDenied);
        }
        let mut fs = file.filesystem.lock();
        let metadata = fs.metadata_handle(file.handle)?;
        let generation = metadata.object_id.and_then(|id| id.checked_add(1))
            .ok_or(FsError::BadHandle)?;
        if metadata.native.size != resource.size { return Err(FsError::InsecureMetadata); }
        let mut hash = Sha256::new();
        let mut buffer = [0; 512];
        let mut offset = 0;
        while offset < resource.size {
            let length = buffer.len().min(resource.size - offset);
            let count = fs.read(file.handle, offset, &mut buffer[..length])?;
            if count == 0 || count > length { return Err(FsError::Io); }
            hash.update(&buffer[..count]);
            offset += count;
        }
        if <[u8; 32]>::from(hash.finalize()) != resource.sha256 {
            return Err(FsError::InsecureMetadata);
        }
        fs.publish_runtime_if(file.handle, manifest::STAGE, resource.destination,
            || acknowledge(generation, metadata.mount_id))
    }

    pub(crate) fn retire_verified(
        &self, owner: Caller, token: u64, expected: u64,
        acknowledge: impl FnOnce(u64, u64) -> bool,
    ) -> Result<(), FsError> {
        let description = self.description(owner, token)?.lock();
        if !description.access.write() { return Err(FsError::PermissionDenied); }
        let file = &description.file;
        let mut fs = file.filesystem.lock();
        let metadata = fs.metadata_handle(file.handle)?;
        if metadata.object_id.and_then(|id| id.checked_add(1)) != Some(expected) {
            return Err(FsError::BadHandle);
        }
        use sunlight_ipc::storage::runtime_resource as manifest;
        let name = manifest::resources().map(|entry| entry.destination).find(|name|
            fs.metadata(name).is_ok_and(|named| named.mount_id == metadata.mount_id
                && named.object_id == metadata.object_id)).ok_or(FsError::BadHandle)?;
        fs.retire_runtime_if(file.handle, name,
            || acknowledge(expected, metadata.mount_id))
    }

    pub(crate) fn retain_backing(
        &self, owner: Caller, token: u64, offset: usize, length: usize,
    ) -> Result<File<Device>, FsError> {
        let description = self.description(owner, token)?.lock();
        if !description.access.read() {
            return Err(FsError::PermissionDenied);
        }
        let file = &description.file;
        let mut fs = file.filesystem.lock();
        if option_env!("SUNLIGHT_QT32_TRACE") == Some("1") {
            let meta = fs.metadata_handle(file.handle)?;
            sunlight_ipc::debug_log(&alloc::format!(
                "[QT33-BACKING] pid={} token={} handle={} mount={} object={:?} size={} tmpfs={} offset={} length={}",
                owner.pid, token, file.handle.0, meta.mount_id, meta.object_id, meta.native.size,
                fs.tmpfs_resources(file.handle).is_some(), offset, length));
        }
        let handle = fs.retain_sealed_file_range(file.handle, offset, length)?;
        Ok(File::new(Arc::clone(&file.filesystem), handle))
    }

    pub(crate) fn retire_runtime(
        &self,
        owner: Caller,
        token: u64,
        name: &str,
    ) -> Result<(), FsError> {
        let description = self.description(owner, token)?.lock();
        let file = &description.file;
        let mut filesystem = file.filesystem.lock();
        filesystem.retire_runtime_if(file.handle, name, || true)
    }
    #[cfg(feature = "vfs-c2e-candidate")]
    pub(crate) fn publish_private(
        &self, owner: Caller, token: u64, source: &str, destination: &str,
        uid: u32, gid: u32, replace: bool, acknowledge: impl FnOnce() -> bool,
    ) -> Result<(), FsError> {
        self.description(owner, token)?.lock().file
            .publish_private(source, destination, uid, gid, replace, acknowledge)
    }

    pub(crate) fn directory_handle(&self, owner: Caller, token: u64) -> Result<FileHandle, FsError> {
        let description = self.description(owner, token)?.lock();
        if !description.file.directory {
            return Err(FsError::NotDir);
        }
        Ok(description.file.handle)
    }

    #[cfg(feature = "vfs-c2e-candidate")]
    pub(crate) fn read_directory(
        &self, owner: Caller, token: u64, budget: usize,
    ) -> Result<alloc::vec::Vec<u8>, FsError> {
        use sunlight_ipc::vfs_rpc::file_transport::directory_record_len;

        let mut description = self.description(owner, token)?.lock();
        if !description.file.directory {
            return Err(FsError::NotDir);
        }
        if !description.access.read() {
            return Err(FsError::BadHandle);
        }
        let mut rows = alloc::vec::Vec::new();
        rows.try_reserve_exact(budget).map_err(|_| FsError::NoMemory)?;
        let mut next = description.offset;
        let mut too_small = false;
        description.file.filesystem.lock().read_dir_handle(
            description.file.handle, next, &mut |inode, name, kind| {
                let length = directory_record_len(name.len());
                if rows.len() + length > budget {
                    too_small = rows.is_empty();
                    return false;
                }
                next += 1;
                let start = rows.len();
                rows.resize(start + length, 0);
                let row = &mut rows[start..];
                row[..8].copy_from_slice(&inode.to_le_bytes());
                row[8..16].copy_from_slice(&(next as u64).to_le_bytes());
                row[16..18].copy_from_slice(&(length as u16).to_le_bytes());
                row[18] = match kind {
                    sunlight_fs::FileType::File => 1,
                    sunlight_fs::FileType::Directory => 2,
                };
                row[19] = name.len() as u8;
                row[20..20 + name.len()].copy_from_slice(name);
                true
            },
        )?;
        if too_small {
            return Err(FsError::InvalidPath);
        }
        description.offset = next;
        Ok(rows)
    }

    pub(crate) fn duplicate(&mut self, owner: Caller, token: u64) -> Result<u64, FsError> {
        let index = self.index(owner, token)?;
        let description = Arc::clone(&self.entries[index].as_ref().unwrap().description);
        self.publish(owner, description)
    }
    pub(crate) fn inherit_streams(
        &mut self, parent: Caller, child: Caller, tokens: [u64; 3],
    ) -> Result<(), FsError> {
        let mut aliases = [None, None, None];
        for (index, token) in tokens.into_iter().enumerate() {
            if token == 0 || tokens[..index].contains(&token) {
                continue;
            }
            let source = self.index(parent, token)?;
            if self.index(child, token).is_ok() {
                return Err(FsError::BadHandle);
            }
            aliases[index] = Some(Entry {
                owner: child,
                opener: None,
                token,
                description: self.entries[source].as_ref().unwrap().description.clone(),
            });
        }
        if self.entries.iter().filter(|slot| slot.is_none()).count()
            < aliases.iter().flatten().count()
        {
            return Err(FsError::TooManyOpenFiles);
        }
        for (slot, alias) in self.entries.iter_mut().filter(|slot| slot.is_none())
            .zip(aliases.into_iter().flatten())
        {
            *slot = Some(alias);
        }
        Ok(())
    }
    pub(crate) fn close(&mut self, owner: Caller, token: u64) -> Result<(), FsError> {
        let index = self.close_index(owner, token)?;
        self.entries[index] = None;
        Ok(())
    }
    /// Re-key one description to a replacement owner. The token and shared
    /// description (offset and backend pin) are preserved. The caller must have
    /// independently established that the new owner is the same process after
    /// exec or a thread in the same address space.
    pub(crate) fn transfer(
        &mut self,
        owner: Caller,
        token: u64,
        new_owner: Caller,
    ) -> Result<u64, FsError> {
        if owner == new_owner {
            return Err(FsError::InvalidPath);
        }
        let index = self.index(owner, token)?;
        let entry = self.entries[index].as_mut().unwrap();
        entry.owner = new_owner;
        entry.opener = None;
        Ok(token)
    }
    pub(crate) fn bind_shared(&mut self, opener: Caller, token: u64, owner: Caller) {
        let index = self.index(opener, token).expect("newly inserted file");
        let entry = self.entries[index].as_mut().unwrap();
        entry.owner = owner;
        entry.opener = Some(opener);
    }
    pub(crate) fn retire_caller(&mut self, owner: Caller) {
        for entry in &mut self.entries {
            if entry.as_ref().is_some_and(|e| e.owner == owner) {
                *entry = None;
            } else if let Some(row) = entry.as_mut().filter(|row| row.opener == Some(owner)) {
                row.opener = None;
            }
        }
    }
    pub(crate) fn clear(&mut self) {
        for entry in &mut self.entries {
            *entry = None;
        }
    }
    pub(crate) fn read(
        &self,
        owner: Caller,
        token: u64,
        output: &mut [u8],
    ) -> Result<usize, FsError> {
        let mut d = self.description(owner, token)?.lock();
        if d.file.directory {
            return Err(FsError::IsDir);
        }
        if !d.access.read() {
            return Err(FsError::PermissionDenied);
        }
        d.offset
            .checked_add(output.len())
            .ok_or(FsError::InvalidPath)?;
        let count = d
            .file
            .filesystem
            .lock()
            .read(d.file.handle, d.offset, output)?;
        d.offset += count;
        Ok(count)
    }
    /// Bounded positional read on the retained description. The explicit
    /// offset selects the bytes and never observes or advances the shared
    /// cursor, so duplicates keep one cursor and independent offsets. Access
    /// rights, the open backend pin and its rename/unlink identity are the
    /// same ones ordinary `read` uses; an unrepresentable range fails before
    /// any backend call and a short or empty count is reported unchanged.
    pub(crate) fn read_at(
        &self,
        owner: Caller,
        token: u64,
        offset: u64,
        output: &mut [u8],
    ) -> Result<usize, FsError> {
        let d = self.description(owner, token)?.lock();
        if d.file.directory {
            return Err(FsError::IsDir);
        }
        if !d.access.read() {
            return Err(FsError::PermissionDenied);
        }
        let offset = usize::try_from(offset).map_err(|_| FsError::InvalidPath)?;
        offset
            .checked_add(output.len())
            .ok_or(FsError::InvalidPath)?;
        if let Some((bytes, _)) = &d.file.executable {
            let remaining = bytes.as_slice().get(offset..).unwrap_or_default();
            let count = remaining.len().min(output.len());
            output[..count].copy_from_slice(&remaining[..count]);
            return Ok(count);
        }
        let count = d.file.filesystem.lock().read(d.file.handle, offset, output)?;
        // The shared cursor is deliberately not updated: the caller asked for
        // an independent positional read on this description.
        Ok(count)
    }
    pub(crate) fn write(&self, owner: Caller, token: u64, input: &[u8]) -> Result<usize, FsError> {
        self.write_with_mode(owner, token, input, false)
    }

    pub(crate) fn write_with_mode(
        &self,
        owner: Caller,
        token: u64,
        input: &[u8],
        append: bool,
    ) -> Result<usize, FsError> {
        let mut d = self.description(owner, token)?.lock();
        if d.file.directory {
            return Err(FsError::IsDir);
        }
        #[cfg(feature = "vfs-c2e-candidate")]
        if d.file.sealed {
            return Err(FsError::PermissionDenied);
        }
        if !d.access.write() {
            return Err(FsError::PermissionDenied);
        }
        if input.is_empty() {
            return Ok(0);
        }
        let (offset, count) = {
            let mut fs = d.file.filesystem.lock();
            let offset = if append {
                fs.fstat_handle(d.file.handle)?.size
            } else {
                d.offset
            };
            offset.checked_add(input.len()).ok_or(FsError::InvalidPath)?;
            (offset, fs.write(d.file.handle, offset, input)?)
        };
        if count != 0 {
            d.offset = offset + count;
        }
        Ok(count)
    }
    pub(crate) fn stat(&self, owner: Caller, token: u64) -> Result<FileStat, FsError> {
        let d = self.description(owner, token)?.lock();
        if let Some((_, stat)) = &d.file.executable {
            return Ok(*stat);
        }
        let result = d.file.filesystem.lock().fstat_handle(d.file.handle);
        result
    }
    pub(crate) fn sync(&self, owner: Caller, token: u64) -> Result<(), FsError> {
        let description = self.description(owner, token)?.lock();
        if description.file.directory {
            return Err(FsError::IsDir);
        }
        if !description.access.write() {
            return Err(FsError::PermissionDenied);
        }
        let result = description.file.filesystem.lock().sync_file(description.file.handle);
        result
    }
    pub(crate) fn truncate(&self, owner: Caller, token: u64) -> Result<(), FsError> {
        let d = self.description(owner, token)?.lock();
        if d.file.directory {
            return Err(FsError::IsDir);
        }
        #[cfg(feature = "vfs-c2e-candidate")]
        if d.file.sealed {
            return Err(FsError::PermissionDenied);
        }
        if !d.access.write() {
            return Err(FsError::PermissionDenied);
        }
        let result = d.file.filesystem.lock().truncate(d.file.handle);
        result
    }
    pub(crate) fn seek(&self, owner: Caller, token: u64, seek: Seek) -> Result<usize, FsError> {
        let mut d = self.description(owner, token)?.lock();
        if d.file.directory {
            return Err(FsError::IsDir);
        }
        let position = match seek {
            Seek::Start(offset) => i128::from(offset),
            Seek::Current(delta) => d.offset as i128 + i128::from(delta),
            Seek::End(delta) => {
                d.file.filesystem.lock().fstat_handle(d.file.handle)?.size as i128
                    + i128::from(delta)
            }
        };
        let position = usize::try_from(position).map_err(|_| FsError::InvalidPath)?;
        d.offset = position;
        Ok(position)
    }
}
