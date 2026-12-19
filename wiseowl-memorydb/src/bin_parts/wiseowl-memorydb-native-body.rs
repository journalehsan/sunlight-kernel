// Native SunlightOS body for wiseowl-memorydb.

use alloc::string::String;
use alloc::vec::Vec;

use sunlight_ipc::{
    debug_log, endpoint_create, ipc_recv, ipc_reply_and_wait, nameserver_register, process_yield,
    shm_alloc, shm_free, shm_map, CapabilityToken, IpcMsg, SHM_PAGE,
};
use sunlight_libc as libc;

use wiseowl_memorydb::attributes::AttributeValue;
use wiseowl_memorydb::database::{
    validate_store_read_only, Database, DbCaller, DurableStore, MemoryStore,
};
use wiseowl_memorydb::identity::{
    detect_store_state, ensure_identity, AdoptionPolicy, CreationBoundary, DetectedStoreState,
    IdentityDirEntry, IdentityStartupError, IdentityStorage, StoreDisposition,
};
use wiseowl_memorydb::activation::{reconcile_local, LocalActivationRecord, LOCAL_LEN};
use wiseowl_identity::{ActivationId, ActivationState, InstallationId};
use wiseowl_memorydb::native_ipc::{
    MemoryDbIpcHeader, MemoryDbOp, INLINE_PAYLOAD_THRESHOLD, MEMORYDB_IPC_HEADER_LEN,
    NATIVE_PROTOCOL_VERSION,
};
use wiseowl_memorydb::{DbCapabilitySet, DbQuotaConfig, ENDPOINT_NAME};

macro_rules! serial_println {
    ($($arg:tt)*) => {{
        use core::fmt::Write;
        let mut buf = heapless::String::<256>::new();
        let _ = write!(&mut buf, $($arg)*);
        debug_log(&buf);
    }};
}

const STATE_DIR: &[u8] = b"/state/wiseowl-memorydb";
const LOCAL_PATH: &str = "IDENTITY/LOCAL";
const LOCAL_TMP_PATH: &str = "IDENTITY/LOCAL.tmp";
const BOOT_EPOCH_PATH: &[u8] = b"/tmp/wiseowl-memorydb-boot-epoch";

struct NativeIdentityStorage;

impl NativeIdentityStorage {
    fn open() -> Result<Self, IdentityStartupError> {
        match libc::stat(STATE_DIR) {
            Ok(_) => {}
            Err(libc::Errno::NoEntry) => {
                libc::mkdir(STATE_DIR, 0o700).map_err(|error| {
                    serial_println!("[WISEOWL-DB] mkdir /state/wiseowl-memorydb: {:?}", error);
                    IdentityStartupError::Io
                })?;
            }
            Err(error) => {
                serial_println!("[WISEOWL-DB] stat /state/wiseowl-memorydb: {:?}", error);
                return Err(IdentityStartupError::Io);
            }
        }

        // `/state` also exists in the immutable initramfs as a mount-point
        // fallback. Prove that this service directory can reach stable media
        // before inspecting or creating identity state. RAMFS returns
        // Unsupported here, so a missing state volume cannot produce even a
        // volatile staged IdentityId.
        // FAT sync flushes all dirty sectors in the mounted volume, including
        // the /state directory entry created above, before the block barrier.
        libc::dir_sync(STATE_DIR).map_err(|error| {
            serial_println!("[WISEOWL-DB] dir_sync /state/wiseowl-memorydb: {:?}", error);
            IdentityStartupError::PersistenceUnavailable
        })?;
        Ok(Self)
    }

    fn path(relative: &str) -> String {
        if relative.is_empty() {
            String::from("/state/wiseowl-memorydb")
        } else {
            alloc::format!("/state/wiseowl-memorydb/{relative}")
        }
    }

    fn persist_local(&mut self, record: LocalActivationRecord) -> Result<(), IdentityStartupError> {
        let bytes = record.encode();
        if bytes.len() != LOCAL_LEN { return Err(IdentityStartupError::Io); }
        self.write_file(LOCAL_TMP_PATH, &bytes)?;
        self.sync_file(LOCAL_TMP_PATH)?;
        self.sync_dir("IDENTITY")?;
        libc::rename(Self::path(LOCAL_TMP_PATH).as_bytes(), Self::path(LOCAL_PATH).as_bytes())
            .map_err(|_| IdentityStartupError::Io)?;
        self.sync_dir("IDENTITY")?;
        Ok(())
    }

    fn boot_epoch() -> Result<[u8; 16], IdentityStartupError> {
        match libc::open_with_flags(BOOT_EPOCH_PATH, libc::O_RDONLY) {
            Ok(fd) => {
                let mut bytes = [0u8; 16];
                let read = libc::read(fd, &mut bytes).map_err(|_| IdentityStartupError::Io)?;
                let mut trailing = [0u8; 1];
                let tail = libc::read(fd, &mut trailing).map_err(|_| IdentityStartupError::Io)?;
                let _ = libc::close(fd);
                if read != bytes.len() || tail != 0 || bytes == [0; 16] { return Err(IdentityStartupError::CorruptStagedIdentity); }
                Ok(bytes)
            }
            Err(libc::Errno::NoEntry) => {
                let mut bytes = [0u8; 16];
                if libc::getrandom(&mut bytes, 0) != bytes.len() as isize || bytes == [0; 16] {
                    return Err(IdentityStartupError::EntropyUnavailable);
                }
                let fd = libc::open_with_flags_mode(BOOT_EPOCH_PATH, libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL, 0o600)
                    .map_err(|_| IdentityStartupError::Io)?;
                let wrote = libc::write(fd, &bytes).map_err(|_| IdentityStartupError::Io)?;
                let _ = libc::close(fd);
                if wrote != bytes.len() { return Err(IdentityStartupError::Io); }
                Ok(bytes)
            }
            Err(_) => Err(IdentityStartupError::Io),
        }
    }

    fn activate_local(&mut self, identity: wiseowl_identity::IdentityId, boot: [u8; 16]) -> Result<(ActivationId, ActivationState), IdentityStartupError> {
        for entry in self.list_dir("IDENTITY")? {
            if entry.name.starts_with("LOCAL.") && entry.name != "LOCAL.tmp" {
                return Err(IdentityStartupError::AmbiguousStagedIdentity);
            }
        }
        let current = self.read_file(LOCAL_PATH)?.map(|bytes| LocalActivationRecord::decode(&bytes)
            .map_err(|_| IdentityStartupError::CorruptCommittedIdentity)).transpose()?;
        let staged_bytes = self.read_file(LOCAL_TMP_PATH)?;
        let staged = staged_bytes.as_ref().and_then(|bytes| LocalActivationRecord::decode(bytes).ok());
        let (previous, promote_stage) = reconcile_local(current, staged, identity)
            .map_err(|_| IdentityStartupError::AmbiguousStagedIdentity)?;
        if staged_bytes.is_some() {
            if current.is_some() || !promote_stage {
                libc::unlink(Self::path(LOCAL_TMP_PATH).as_bytes()).map_err(|_| IdentityStartupError::Io)?;
                self.sync_dir("IDENTITY")?;
            } else {
                libc::rename(Self::path(LOCAL_TMP_PATH).as_bytes(), Self::path(LOCAL_PATH).as_bytes()).map_err(|_| IdentityStartupError::Io)?;
                self.sync_dir("IDENTITY")?;
            }
        }
        let mut record = match previous {
            Some(record) => record,
            None => {
                    let install = InstallationId::generate_with(|bytes| {
                        if libc::getrandom(bytes, 0) == bytes.len() as isize { Ok(()) } else { Err(wiseowl_identity::EntropyError) }
                    }).map_err(|_| IdentityStartupError::EntropyUnavailable)?;
                    let initial = LocalActivationRecord { identity_id: identity, installation_id: install, state: ActivationState::Activating,
                        activation_id: None, clean_stop: false, boot_epoch: boot, activation_sequence: 1 };
                    self.persist_local(initial)?;
                    initial
            }
        };
        if record.state == ActivationState::Suspended {
            return Err(IdentityStartupError::CorruptCommittedIdentity);
        }

        let preserve = wiseowl_memorydb::activation::restart_preserves_activation(&record, boot);
        let old_activation = if preserve { record.activation_id } else { None };
        let activation = match old_activation {
            Some(id) => id,
            None => ActivationId::generate_with(|bytes| {
                if libc::getrandom(bytes, 0) == bytes.len() as isize { Ok(()) } else { Err(wiseowl_identity::EntropyError) }
            }).map_err(|_| IdentityStartupError::EntropyUnavailable)?,
        };
        let recovery = record.activation_id.is_some()
            && matches!(record.state, ActivationState::Active | ActivationState::RecoveringLocal | ActivationState::Activating);
        if !preserve && (matches!(record.state, ActivationState::Active | ActivationState::Dormant | ActivationState::RecoveringLocal)
            || (record.state == ActivationState::Activating && record.activation_id.is_some())) {
            record.activation_sequence = record.activation_sequence.checked_add(1)
                .ok_or(IdentityStartupError::CorruptCommittedIdentity)?;
        }
        record.state = if recovery { ActivationState::RecoveringLocal } else { ActivationState::Activating };
        record.activation_id = Some(activation);
        record.clean_stop = false;
        record.boot_epoch = boot;
        let startup_state = record.state;
        self.persist_local(record)?;
        #[cfg(feature = "identity-phase-c-test")]
        {
            let install = record.installation_id.fingerprint();
            serial_println!("[WISEOWL-IDENTITY-C] installation={}",
                core::str::from_utf8(&install).unwrap_or("????????"));
        }
        // Database recovery/open occurs before final Active publication.
        Ok((activation, startup_state))
    }

    fn mark_local_active(&mut self, identity: wiseowl_identity::IdentityId, activation: ActivationId) -> Result<(), IdentityStartupError> {
        let bytes = self.read_file(LOCAL_PATH)?.ok_or(IdentityStartupError::CorruptCommittedIdentity)?;
        let mut record = LocalActivationRecord::decode(&bytes).map_err(|_| IdentityStartupError::CorruptCommittedIdentity)?;
        record.validate_identity(identity).map_err(|_| IdentityStartupError::CorruptCommittedIdentity)?;
        if record.activation_id != Some(activation) { return Err(IdentityStartupError::CorruptCommittedIdentity); }
        record.state = ActivationState::Active;
        self.persist_local(record)
    }
}

impl IdentityStorage for NativeIdentityStorage {
    fn exists(&self, relative: &str) -> Result<bool, IdentityStartupError> {
        Ok(libc::stat(Self::path(relative).as_bytes()).is_ok())
    }

    fn create_dir(&mut self, relative: &str) -> Result<(), IdentityStartupError> {
        libc::mkdir(Self::path(relative).as_bytes(), 0o700).map_err(|_| IdentityStartupError::Io)
    }

    fn list_dir(&self, relative: &str) -> Result<Vec<IdentityDirEntry>, IdentityStartupError> {
        let path = Self::path(relative);
        let mut output = Vec::new();
        let mut offset = 0usize;
        loop {
            let mut entries = [libc::DirEntry::zeroed(); 64];
            let count = libc::read_dir_from(path.as_bytes(), &mut entries, offset)
                .map_err(|_| IdentityStartupError::Io)?;
            if count == 0 {
                break;
            }
            for entry in entries.iter().take(count) {
                let name = core::str::from_utf8(entry.name_bytes())
                    .map_err(|_| IdentityStartupError::Io)?;
                output.push(IdentityDirEntry {
                    name: String::from(name),
                    is_dir: entry.file_type == libc::FT_DIR,
                });
            }
            offset = offset.saturating_add(count);
            if count < entries.len() {
                break;
            }
        }
        Ok(output)
    }

    fn read_file(&self, relative: &str) -> Result<Option<Vec<u8>>, IdentityStartupError> {
        let path = Self::path(relative);
        let fd = match libc::open_with_flags(path.as_bytes(), libc::O_RDONLY) {
            Ok(fd) => fd,
            Err(libc::Errno::NoEntry) => return Ok(None),
            Err(_) => return Err(IdentityStartupError::Io),
        };
        let mut output = Vec::new();
        let mut chunk = [0u8; 256];
        while output.len() <= 4096 {
            let count = libc::read(fd, &mut chunk).map_err(|_| IdentityStartupError::Io)?;
            if count == 0 {
                break;
            }
            output.extend_from_slice(&chunk[..count]);
        }
        let _ = libc::close(fd);
        Ok(Some(output))
    }

    fn write_file(&mut self, relative: &str, bytes: &[u8]) -> Result<(), IdentityStartupError> {
        let path = Self::path(relative);
        let fd = libc::open_with_flags_mode(
            path.as_bytes(),
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
            0o600,
        )
        .map_err(|_| IdentityStartupError::Io)?;
        let mut offset = 0usize;
        while offset < bytes.len() {
            let count = libc::write(fd, &bytes[offset..]).map_err(|_| IdentityStartupError::Io)?;
            if count == 0 {
                let _ = libc::close(fd);
                return Err(IdentityStartupError::Io);
            }
            offset += count;
        }
        libc::close(fd).map_err(|_| IdentityStartupError::Io)
    }

    fn sync_file(&mut self, relative: &str) -> Result<(), IdentityStartupError> {
        let fd = libc::open_with_flags(Self::path(relative).as_bytes(), libc::O_WRONLY)
            .map_err(|_| IdentityStartupError::Io)?;
        let result = libc::file_sync(fd).map_err(|_| IdentityStartupError::Io);
        let _ = libc::close(fd);
        #[cfg(feature = "identity-phase-a-fault-test")]
        serial_println!(
            "[WISEOWL-IDENTITY-A] file_sync path={} result={}",
            relative,
            if result.is_ok() { "ok" } else { "error" }
        );
        result
    }

    fn sync_dir(&mut self, relative: &str) -> Result<(), IdentityStartupError> {
        let result = libc::dir_sync(Self::path(relative).as_bytes())
            .map_err(|_| IdentityStartupError::Io);
        #[cfg(feature = "identity-phase-a-fault-test")]
        serial_println!(
            "[WISEOWL-IDENTITY-A] directory_sync path={} result={}",
            relative,
            if result.is_ok() { "ok" } else { "error" }
        );
        result
    }

    fn rename_no_replace(&mut self, old: &str, new: &str) -> Result<(), IdentityStartupError> {
        libc::rename_no_replace(Self::path(old).as_bytes(), Self::path(new).as_bytes())
            .map_err(|_| IdentityStartupError::Io)
    }
}

/// Native durable store using sunlight-libc file ops under /state/wiseowl-memorydb.
struct NativeFsStore {
    mem: MemoryStore,
}

impl NativeFsStore {
    fn open() -> Self {
        let _ = libc::mkdir(STATE_DIR, 0o700);
        let mut mem = MemoryStore::default();
        let _ = mem.ensure_layout();
        let mut s = Self { mem };
        s.hydrate();
        s
    }

    fn hydrate(&mut self) {
        for (path, rel) in [
            (b"/state/wiseowl-memorydb/MANIFEST".as_slice(), "MANIFEST"),
            (
                b"/state/wiseowl-memorydb/WAL/wal-000001".as_slice(),
                "WAL/wal-000001",
            ),
        ] {
            if let Ok(fd) = libc::open_with_flags(path, libc::O_RDONLY) {
                let mut buf = [0u8; 4096];
                let mut data = Vec::new();
                loop {
                    match libc::read(fd, &mut buf) {
                        Ok(0) => break,
                        Ok(n) => data.extend_from_slice(&buf[..n]),
                        Err(_) => break,
                    }
                    if data.len() > 2 * 1024 * 1024 {
                        break;
                    }
                }
                let _ = libc::close(fd);
                let _ = self.mem.write_file_atomic(rel, &data);
            }
        }
        // Native segment filenames are physical hash-derived names, while the
        // database recovery core discovers logical `SEGMENTS/data-*` names.
        // Rehydrate every bounded physical segment under a logical name; the
        // authoritative segment id is validated from its encoded header.
        let mut entries = [libc::DirEntry::zeroed(); 64];
        if let Ok(count) = libc::read_dir(b"/state/wiseowl-memorydb/SEGMENTS", &mut entries) {
            for (ordinal, entry) in entries.iter().take(count).enumerate() {
                if entry.file_type != libc::FT_FILE || entry.size > 2 * 1024 * 1024 {
                    continue;
                }
                let Ok(name) = core::str::from_utf8(entry.name_bytes()) else {
                    continue;
                };
                if !name.starts_with('s') || !name.ends_with(".owlseg") {
                    continue;
                }
                let physical = alloc::format!("/state/wiseowl-memorydb/SEGMENTS/{name}");
                let Ok(fd) = libc::open_with_flags(physical.as_bytes(), libc::O_RDONLY) else {
                    continue;
                };
                let mut data = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    match libc::read(fd, &mut buf) {
                        Ok(0) => break,
                        Ok(n) if data.len().saturating_add(n) <= 2 * 1024 * 1024 => {
                            data.extend_from_slice(&buf[..n]);
                        }
                        _ => {
                            data.clear();
                            break;
                        }
                    }
                }
                let _ = libc::close(fd);
                if !data.is_empty() {
                    let logical = alloc::format!("SEGMENTS/data-{ordinal:06}.owlseg");
                    let _ = self.mem.write_file_atomic(&logical, &data);
                }
            }
        }
    }

    fn persist_rel(&self, rel: &str, data: &[u8]) {
        let well_known: Option<&[u8]> = if rel == "MANIFEST" {
            Some(b"/state/wiseowl-memorydb/MANIFEST")
        } else if rel == "WAL/wal-000001" {
            Some(b"/state/wiseowl-memorydb/WAL/wal-000001")
        } else if rel.starts_with("SEGMENTS/") {
            // Fixed path for segments by hash.
            None
        } else {
            None
        };
        if let Some(p) = well_known {
            let _ = libc::mkdir(b"/state/wiseowl-memorydb/WAL", 0o700);
            if let Ok(fd) = libc::create(p) {
                let _ = libc::write(fd, data);
                let _ = libc::close(fd);
            }
        }
        if rel.starts_with("SEGMENTS/") {
            let _ = libc::mkdir(b"/state/wiseowl-memorydb/SEGMENTS", 0o700);
            // /state/wiseowl-memorydb/SEGMENTS/sXXXXXXXX.owlseg
            let mut path = *b"/state/wiseowl-memorydb/SEGMENTS/s00000000.owlseg\0";
            let hash = wiseowl_memorydb::codec::fnv1a64(rel.as_bytes()) as u32;
            let hex = b"0123456789abcdef";
            for i in 0..8 {
                let nibble = ((hash >> (28 - i * 4)) & 0xf) as usize;
                // Byte 33 is the literal `s`; the eight hex digits begin at
                // byte 34. Overwriting byte 33 made physical segment names
                // undiscoverable during native restart recovery.
                path[34 + i] = hex[nibble];
            }
            let path_bytes = &path[..path.len() - 1];
            if let Ok(fd) = libc::create(path_bytes) {
                let _ = libc::write(fd, data);
                let _ = libc::close(fd);
            }
        }
    }
}

impl DurableStore for NativeFsStore {
    fn read_file(&self, rel: &str) -> Result<Option<Vec<u8>>, wiseowl_memorydb::DbError> {
        self.mem.read_file(rel)
    }

    fn write_file_atomic(
        &mut self,
        rel: &str,
        data: &[u8],
    ) -> Result<(), wiseowl_memorydb::DbError> {
        self.mem.write_file_atomic(rel, data)?;
        self.persist_rel(rel, data);
        Ok(())
    }

    fn append_file(&mut self, rel: &str, data: &[u8]) -> Result<(), wiseowl_memorydb::DbError> {
        self.mem.append_file(rel, data)?;
        if let Ok(Some(all)) = self.mem.read_file(rel) {
            self.persist_rel(rel, &all);
        }
        Ok(())
    }

    fn remove_file(&mut self, rel: &str) -> Result<(), wiseowl_memorydb::DbError> {
        self.mem.remove_file(rel)
    }

    fn list_prefix(
        &self,
        dir: &str,
        prefix: &str,
    ) -> Result<Vec<String>, wiseowl_memorydb::DbError> {
        self.mem.list_prefix(dir, prefix)
    }

    fn ensure_layout(&mut self) -> Result<(), wiseowl_memorydb::DbError> {
        let _ = libc::mkdir(STATE_DIR, 0o700);
        let _ = libc::mkdir(b"/state/wiseowl-memorydb/WAL", 0o700);
        let _ = libc::mkdir(b"/state/wiseowl-memorydb/SEGMENTS", 0o700);
        let _ = libc::mkdir(b"/state/wiseowl-memorydb/INDEX", 0o700);
        let _ = libc::mkdir(b"/state/wiseowl-memorydb/QUARANTINE", 0o700);
        let _ = libc::mkdir(b"/state/wiseowl-memorydb/TMP", 0o700);
        self.mem.ensure_layout()
    }
}

fn suspend_startup() -> ! {
    let private = endpoint_create();
    if private.0 != 0 && sunlight_ipc::ipc_recv_result(private).is_ok() {
        serial_println!("[WISEOWL-DB] unexpected private message");
    } else {
        serial_println!("[WISEOWL-DB] private wait failed");
    }
    libc::exit(1)
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    serial_println!("[WISEOWL-DB] starting wiseowl-memorydb");
    let mut identity_storage = match NativeIdentityStorage::open() {
        Ok(storage) => storage,
        Err(error) => {
            serial_println!("[WISEOWL-DB] identity storage unavailable: {:?}; startup suspended until restart", error);
            suspend_startup();
        }
    };
    let detected = match detect_store_state(&identity_storage) {
        Ok(state) => state,
        Err(error) => {
            serial_println!("[WISEOWL-DB] identity detection failed: {:?}", error);
            suspend_startup();
        }
    };
    let mut preopened_store = None;
    let disposition = match detected {
        DetectedStoreState::Fresh => StoreDisposition::Fresh,
        DetectedStoreState::Uncertain => StoreDisposition::ExistingInvalidOrUncertain,
        DetectedStoreState::Existing => {
            let candidate = NativeFsStore::open();
            if validate_store_read_only(&candidate, DbQuotaConfig::default()).is_ok() {
                preopened_store = Some(candidate);
                StoreDisposition::ExistingValidated
            } else {
                StoreDisposition::ExistingInvalidOrUncertain
            }
        }
    };
    let adoption_policy = AdoptionPolicy::AllowValidatedExistingState;
    let mut inject_synced_stage_crash = cfg!(feature = "identity-phase-a-fault-test");
    let identity = match ensure_identity(
        &mut identity_storage,
        disposition,
        adoption_policy,
        |bytes| {
            if libc::getrandom(bytes, 0) == bytes.len() as isize {
                Ok(())
            } else {
                Err(wiseowl_identity::EntropyError)
            }
        },
        |boundary| {
            #[cfg(feature = "identity-phase-a-fault-test")]
            serial_println!("[WISEOWL-IDENTITY-A] boundary={:?}", boundary);
            if inject_synced_stage_crash && boundary == CreationBoundary::AfterRootFlush {
                inject_synced_stage_crash = false;
                serial_println!("[WISEOWL-IDENTITY-A] injected crash after durable staged ROOT");
                return Err(IdentityStartupError::InjectedCrash);
            }
            Ok(())
        },
    ) {
        Ok(identity) => identity,
        Err(error) => {
            serial_println!("[WISEOWL-DB] identity suspended: {:?}", error);
            suspend_startup();
        }
    };
    let fingerprint = identity.diagnostic_fingerprint();
    let fingerprint = core::str::from_utf8(&fingerprint).unwrap_or("????????");
    serial_println!("[WISEOWL-DB] identity loaded: {}", fingerprint);
    if identity.lineage_sequence().get() != 1 || identity.continuity_generation().get() != 1 {
        serial_println!("[WISEOWL-DB] Phase C continuity invariant failed; activation suspended");
        suspend_startup();
    }
    let genesis = match identity.genesis_event_kind() {
        wiseowl_identity::GenesisEventKind::Created => "Created",
        wiseowl_identity::GenesisEventKind::ExistingStateAdopted => "ExistingStateAdopted",
    };
    serial_println!(
        "[WISEOWL-DB] lineage sequence={} continuity_generation={} genesis={}",
        identity.lineage_sequence().get(),
        identity.continuity_generation().get(),
        genesis
    );
    if identity.recovered_from_staging() {
        serial_println!("[WISEOWL-DB] identity creation recovered from staged state");
    }
    if identity.genesis_event_kind() == wiseowl_identity::GenesisEventKind::ExistingStateAdopted {
        serial_println!("[WISEOWL-DB] existing Wise Owl state adopted");
    }

    // A process-owned nameserver endpoint is the volatile single-writer
    // lease. The kernel revokes it with the owner process; init rejects a
    // competing live registration and replaces stale endpoint registrations.
    let authority_ep = endpoint_create();
    if !nameserver_register("wiseowl.memorydb.authority.v1", authority_ep) {
        serial_println!("[WISEOWL-DB] local writer authority unavailable; activation suspended");
        #[cfg(feature = "identity-phase-c-test")]
        serial_println!("[WISEOWL-IDENTITY-C] writer rejected pid={} generation={}",
            sunlight_ipc::getpid(), sunlight_ipc::current_process_generation());
        suspend_startup();
    }
    #[cfg(feature = "identity-phase-c-test")]
    serial_println!("[WISEOWL-IDENTITY-C] writer accepted pid={} generation={}",
        sunlight_ipc::getpid(), sunlight_ipc::current_process_generation());
    let boot_epoch = match NativeIdentityStorage::boot_epoch() {
        Ok(epoch) => epoch,
        Err(error) => {
            serial_println!("[WISEOWL-DB] boot epoch unavailable: {:?}", error);
            suspend_startup();
        }
    };
    #[cfg(feature = "identity-phase-c-test")]
    serial_println!("[WISEOWL-IDENTITY-C] boot epoch={:02X}{:02X}{:02X}{:02X}",
        boot_epoch[0], boot_epoch[1], boot_epoch[2], boot_epoch[3]);
    let (activation_id, startup_state) = match identity_storage.activate_local(identity.identity_id(), boot_epoch) {
        Ok(result) => result,
        Err(error) => {
            serial_println!("[WISEOWL-DB] local activation suspended: {:?}", error);
            suspend_startup();
        }
    };
    let activation_fp = activation_id.fingerprint();
    let startup_state = match startup_state {
        ActivationState::Activating => "Activating",
        ActivationState::RecoveringLocal => "RecoveringLocal",
        ActivationState::Active => "Active",
        ActivationState::Dormant => "Dormant",
        ActivationState::Suspended => "Suspended",
    };
    serial_println!("[WISEOWL-ACTIVATION] state={} activation={:02X}{:02X}{:02X}{:02X}", startup_state,
        activation_fp[0], activation_fp[1], activation_fp[2], activation_fp[3]);
    #[cfg(feature = "identity-phase-a-test")]
    serial_println!("[WISEOWL-IDENTITY-A] native gate PASS");

    let store = preopened_store.unwrap_or_else(NativeFsStore::open);
    let mut db = match Database::open_with_store(store, DbQuotaConfig::default()) {
        Ok(d) => d,
        Err(_) => {
            serial_println!("[WISEOWL-DB] open failed");
            suspend_startup();
        }
    };
    db.bind_identity_context(identity);
    db.bind_activation(activation_fp);
    if db.identity_context().is_none() {
        serial_println!("[WISEOWL-DB] identity context unavailable; readiness withheld");
        suspend_startup();
    }
    if let Err(error) = identity_storage.mark_local_active(identity.identity_id(), activation_id) {
        serial_println!("[WISEOWL-DB] activation commit failed: {:?}", error);
        suspend_startup();
    }
    serial_println!("[WISEOWL-ACTIVATION] state=Active sequence-local");
    if let Some(status) = db.identity_status() {
        let fp = core::str::from_utf8(&status.fingerprint).unwrap_or("????????");
        let activation = core::str::from_utf8(&status.activation_fingerprint).unwrap_or("????????");
        serial_println!("[WISEOWL-DB] identity status Ready fingerprint={} activation={}", fp, activation);
    }

    let ep = endpoint_create();
    if nameserver_register(ENDPOINT_NAME, ep) {
        serial_println!("[WISEOWL-DB] registered {}", ENDPOINT_NAME);
    } else {
        // Also try short process-style name.
        let _ = nameserver_register("wiseowl-memorydb", ep);
        serial_println!("[WISEOWL-DB] registered wiseowl-memorydb");
    }

    // Native indexer authority: no compaction, elevated trust, arbitrary
    // system-scope insertion, or administrative escape hatch.
    let caller = DbCaller {
        caps: DbCapabilitySet::default_client()
            .grant(wiseowl_memorydb::DbCapability::ReadPayload)
            .grant(wiseowl_memorydb::DbCapability::DeleteSource)
            .grant(wiseowl_memorydb::DbCapability::InspectStats),
        owner: 0,
        is_system: false,
    };

    // Block on ipc_recv / reply-and-wait (no permanent busy poll).
    let mut crash_during_next_insert = false;
    let mut msg = ipc_recv(ep);
    loop {
        let reply = handle_msg(&mut db, &caller, &msg, &mut crash_during_next_insert);
        msg = ipc_reply_and_wait(ep, reply);
    }
}

fn handle_msg(
    db: &mut Database<NativeFsStore>,
    caller: &DbCaller,
    msg: &IpcMsg,
    crash_during_next_insert: &mut bool,
) -> IpcMsg {
    let op = MemoryDbOp::from_u16(msg.label as u16);
    match op {
        Some(MemoryDbOp::GetHealth) => {
            let h = db.health();
            IpcMsg::with_label(MemoryDbOp::Reply as u64)
                .word(0, if h.ready { 1 } else { 0 })
                .word(1, h.state as u8 as u64)
                .word(2, NATIVE_PROTOCOL_VERSION as u64)
        }
        Some(MemoryDbOp::GetIdentityStatus) => match db.identity_status() {
            Some(status) => {
                #[cfg(feature = "identity-phase-b-test")]
                serial_println!("[WISEOWL-DB] identity status request served");
                // Sanitized fixed-size fields; full IdentityId is never returned.
                let words = status.encode_native_words().unwrap_or([0; 4]);
                IpcMsg::with_label(MemoryDbOp::Reply as u64)
                    .word(0, words[0])
                    .word(1, words[1])
                    .word(2, words[2])
                    .word(3, words[3])
            }
            None => IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 1),
        },
        Some(MemoryDbOp::GetStats) => {
            let s = db.stats();
            IpcMsg::with_label(MemoryDbOp::Reply as u64)
                .word(0, s.database_generation)
                .word(1, s.last_committed_sequence)
                .word(2, s.record_count_active as u64)
                .word(3, s.wal_bytes)
                .word(4, s.segment_count as u64)
                .word(5, s.transaction_commits)
        }
        Some(MemoryDbOp::GenerationCensus) => {
            let source_filter = if msg.words[0] == 0 {
                None
            } else {
                wiseowl_memory::SourceId::from_raw(msg.words[0]).ok()
            };
            let max = msg.words[1].min(4096).max(1) as u32;
            let (global, _) = db.generation_census(source_filter, max);
            IpcMsg::with_label(MemoryDbOp::Reply as u64)
                .word(0, global.sources as u64)
                .word(1, global.active_document_generations)
                .word(2, global.superseded_document_generations)
                .word(3, global.sources_with_multiple_active_generations as u64)
                .word(4, global.duplicate_import_keys as u64)
                .word(5, global.orphan_chunks as u64)
        }
        Some(MemoryDbOp::VerifyGenerations) => {
            let v = db.verify_generations();
            IpcMsg::with_label(MemoryDbOp::Reply as u64)
                .word(0, if v.ok { 1 } else { 0 })
                .word(1, v.multi_active_sources as u64)
                .word(2, v.duplicate_import_keys as u64)
                .word(3, v.orphan_chunks as u64)
                .word(4, v.invalid_supersession_chains as u64)
                .word(5, v.census.active_document_generations)
        }
        Some(MemoryDbOp::CreateCheckpoint) => match db.create_checkpoint(caller) {
            Ok(()) => IpcMsg::with_label(MemoryDbOp::Reply as u64).word(0, 0),
            Err(_) => IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 1),
        },
        Some(MemoryDbOp::RunCompaction) => match db.run_compaction(caller) {
            Ok(n) => IpcMsg::with_label(MemoryDbOp::Reply as u64).word(0, n),
            Err(_) => IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 1),
        },
        Some(MemoryDbOp::BeginTransaction) => match db.begin_transaction(caller) {
            Ok(id) => IpcMsg::with_label(MemoryDbOp::Reply as u64).word(0, id),
            Err(_) => IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 1),
        },
        Some(MemoryDbOp::CommitTransaction) => {
            let tx = msg.words[0];
            match db.commit_transaction(caller, tx) {
                Ok(seq) => IpcMsg::with_label(MemoryDbOp::Reply as u64).word(0, seq),
                Err(_) => IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 1),
            }
        }
        Some(MemoryDbOp::AbortTransaction) => {
            let tx = msg.words[0];
            match db.abort_transaction(caller, tx) {
                Ok(()) => IpcMsg::with_label(MemoryDbOp::Reply as u64).word(0, 0),
                Err(_) => IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 1),
            }
        }
        Some(MemoryDbOp::GetRecord) => {
            let id_raw = msg.words[0];
            let want_payload = msg.words[1] != 0;
            let Ok(id) = wiseowl_memory::MemoryId::from_raw(id_raw) else {
                return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 2);
            };
            match db.get_record(caller, id, want_payload) {
                Ok(rec) => {
                    let mut reply = IpcMsg::with_label(MemoryDbOp::Reply as u64)
                        .word(0, rec.id.get())
                        .word(1, rec.revision as u64)
                        .word(2, rec.payload_ref.length as u64)
                        .word(3, rec.confidence as u64);
                    if want_payload && !rec.payload.is_empty() {
                        if rec.payload.len() <= INLINE_PAYLOAD_THRESHOLD as usize {
                            if let Ok((ptr, token)) = shm_alloc() {
                                let n = rec.payload.len().min(SHM_PAGE);
                                unsafe {
                                    core::ptr::copy_nonoverlapping(rec.payload.as_ptr(), ptr, n);
                                }
                                reply = reply.word(4, n as u64).with_cap(0, token);
                            }
                        }
                    }
                    reply
                }
                Err(_) => IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 3),
            }
        }
        Some(MemoryDbOp::InsertRecord) => {
            // Owner-retained contract: client owns allocation; this service
            // maps, validates/copies, unmaps, and never frees owner storage.
            let tx = msg.words[0];
            let body_len = msg.words[1] as usize;
            if body_len == 0 || body_len > MAX_BODY {
                return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 4);
            }
            let token = msg.caps[0];
            if token == CapabilityToken::INVALID {
                return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 5);
            }
            let Ok(ptr) = shm_map(token) else {
                return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 5);
            };
            #[cfg(feature = "phase375-test")]
            if *crash_during_next_insert {
                sunlight_ipc::ProcessExit::exit(75);
            }
            let body = unsafe { core::slice::from_raw_parts(ptr, body_len) };
            let quotas = wiseowl_memorydb::DbQuotaConfig::default();
            let decoded = wiseowl_memorydb::insert_wire::decode_insert_request(body, &quotas);
            let _ = shm_free(token); // unmap server view only
            let req = match decoded {
                Ok(req) => req,
                Err(_) => return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 7),
            };
            match db.insert_record(caller, tx, req) {
                Ok(id) => IpcMsg::with_label(MemoryDbOp::Reply as u64).word(0, id.get()),
                Err(_) => IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 6),
            }
        }
        Some(MemoryDbOp::SourceLookup) => {
            let Ok(sid) = wiseowl_memory::SourceId::from_raw(msg.words[0]) else {
                return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 2);
            };
            let offset = msg.words[1] as usize;
            let limit = (msg.words[2].min(64)) as usize;
            let token = msg.caps[0];
            if token == CapabilityToken::INVALID {
                return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 5);
            }
            match db.source_lookup(caller, sid, offset, limit) {
                Ok((ids, more)) => {
                    let Ok(ptr) = shm_map(token) else {
                        return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 5);
                    };
                    for (i, id) in ids.iter().enumerate() {
                        unsafe {
                            core::ptr::copy_nonoverlapping(
                                id.get().to_le_bytes().as_ptr(),
                                ptr.add(i * 8),
                                8,
                            );
                        }
                    }
                    let _ = shm_free(token);
                    IpcMsg::with_label(MemoryDbOp::Reply as u64)
                        .word(0, ids.len() as u64)
                        .word(2, if more { 1 } else { 0 })
                }
                Err(_) => IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 3),
            }
        }
        Some(MemoryDbOp::Query) => {
            let request_len = msg.words[0] as usize;
            let request_token = msg.caps[0];
            let result_token = msg.caps[1];
            if request_len == 0
                || request_len > SHM_PAGE
                || request_token == CapabilityToken::INVALID
                || result_token == CapabilityToken::INVALID
                || request_token == result_token
            {
                return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 8);
            }
            let Ok(request_ptr) = shm_map(request_token) else {
                return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 5);
            };
            let request = unsafe { core::slice::from_raw_parts(request_ptr, request_len) };
            let decoded = wiseowl_memorydb::native_ipc::decode_native_query(request);
            let _ = shm_free(request_token);
            let query = match decoded {
                Ok(query) => query,
                Err(_) => return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 8),
            };
            let result = match db.query(caller, query) {
                Ok(result) => result,
                Err(wiseowl_memorydb::DbError::StaleCursor) => {
                    return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 9)
                }
                Err(_) => return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 3),
            };
            let encoded = match wiseowl_memorydb::native_ipc::encode_native_query_result(&result) {
                Ok(encoded) if encoded.len() <= SHM_PAGE => encoded,
                _ => return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 8),
            };
            let Ok(result_ptr) = shm_map(result_token) else {
                return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 5);
            };
            unsafe {
                core::ptr::copy_nonoverlapping(encoded.as_ptr(), result_ptr, encoded.len());
            }
            let _ = shm_free(result_token);
            IpcMsg::with_label(MemoryDbOp::Reply as u64).word(0, encoded.len() as u64)
        }
        Some(MemoryDbOp::ReconcileImport) => {
            let Ok(sid) = wiseowl_memory::SourceId::from_raw(msg.words[0]) else {
                return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 2);
            };
            let revision = msg.words[1] as u32;
            let len = msg.words[2] as usize;
            let token = msg.caps[0];
            if revision == 0 || len != 64 || token == CapabilityToken::INVALID {
                return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 8);
            }
            let Ok(ptr) = shm_map(token) else {
                return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 5);
            };
            let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
            let key = core::str::from_utf8(bytes).ok().map(String::from);
            let _ = shm_free(token);
            let Some(key) = key else {
                return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 8);
            };
            let (ids, _) = match db.source_lookup(caller, sid, 0, 64) {
                Ok(page) => page,
                Err(_) => return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 3),
            };
            let mut found = None;
            let mut conflict = false;
            for id in ids {
                let Ok(rec) = db.get_record(caller, id, false) else {
                    continue;
                };
                let role = rec.attributes.get("record_role");
                if role != Some(&AttributeValue::Text(String::from("document"))) {
                    continue;
                }
                let rec_rev = match rec.attributes.get("source_revision") {
                    Some(AttributeValue::Unsigned(value)) => *value as u32,
                    _ => rec.revision,
                };
                match rec.attributes.get("import_key") {
                    Some(AttributeValue::Text(value)) if value == &key => {
                        found = Some((id.get(), rec_rev))
                    }
                    Some(AttributeValue::Text(value))
                        if !value.is_empty() && rec_rev == revision =>
                    {
                        conflict = true
                    }
                    _ => {}
                }
            }
            if let Some((id, rev)) = found {
                IpcMsg::with_label(MemoryDbOp::Reply as u64)
                    .word(0, 5)
                    .word(1, id)
                    .word(2, rev as u64)
            } else if conflict {
                IpcMsg::with_label(MemoryDbOp::Reply as u64)
                    .word(0, 4)
                    .word(2, revision as u64)
            } else {
                IpcMsg::with_label(MemoryDbOp::Reply as u64).word(0, 0)
            }
        }
        #[cfg(feature = "phase375-test")]
        Some(MemoryDbOp::TestArmShmCrash) => {
            *crash_during_next_insert = true;
            IpcMsg::with_label(MemoryDbOp::Reply as u64).word(0, 1)
        }
        Some(MemoryDbOp::DeleteSource) => {
            let Ok(sid) = wiseowl_memory::SourceId::from_raw(msg.words[0]) else {
                return IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 2);
            };
            let batch = msg.words[1].min(64) as u32;
            if msg.words[2] != 0 {
                match db.delete_source_dry_run(caller, sid) {
                    Ok(n) => IpcMsg::with_label(MemoryDbOp::Reply as u64).word(0, n as u64),
                    Err(_) => IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 3),
                }
            } else {
                match db.delete_source(caller, sid, batch) {
                    Ok((n, more)) => IpcMsg::with_label(MemoryDbOp::Reply as u64)
                        .word(0, n as u64)
                        .word(1, if more { 1 } else { 0 }),
                    Err(_) => IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 3),
                }
            }
        }
        Some(MemoryDbOp::ReleaseLease) => {
            let token = msg.caps[0];
            if token != CapabilityToken::INVALID {
                let _ = shm_free(token);
            }
            IpcMsg::with_label(MemoryDbOp::Reply as u64).word(0, 0)
        }
        _ => {
            let _ = (
                MemoryDbIpcHeader {
                    protocol_version: NATIVE_PROTOCOL_VERSION,
                    operation: 0,
                    flags: 0,
                    request_id: 0,
                    body_len: 0,
                    reserved: 0,
                }
                .encode(),
                MEMORYDB_IPC_HEADER_LEN,
            );
            IpcMsg::with_label(MemoryDbOp::Error as u64).word(0, 0xFF)
        }
    }
}

const MAX_BODY: usize = 64 * 1024;

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    use core::fmt::Write;
    let mut buf = heapless::String::<128>::new();
    let _ = write!(&mut buf, "panic: {info}");
    debug_log(&buf);
    loop {
        process_yield();
    }
}
