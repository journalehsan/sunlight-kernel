"""Prepare or restore the temporary C2K8C5 diagnostic build inputs.

Run from the repository root. The original and diagnostic copies are retained
under target/vfs-c2k8c5/instrument-source for artifact provenance.
"""
import argparse
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("action", choices=("apply", "restore"))
parser.add_argument("--ipc", action="store_true", help="include the supplemental IPC census")
args = parser.parse_args()
root = Path("target/vfs-c2k8c5") / ("ipc-source" if args.ipc else "instrument-source")
root.mkdir(exist_ok=True, parents=True)
edits = {
"sunlight-fs/src/tmpfs.rs": [
("    pub fn usage(&self)", """    #[doc(hidden)]
    pub fn lifecycle_probe_metadata_pages(&self) -> usize {
        self.limits.as_ref().map_or(0, |limits| limits.metadata_pages())
    }

    pub fn usage(&self)""")],
"sunlight-fs/src/vfs.rs": [
("    pub fn open_handle_count(&self)", """    #[doc(hidden)]
    pub fn lifecycle_probe_pages(&self) -> (usize, usize) {
        self.mounts.iter().flatten().fold((0, 0), |(data, metadata), mount| {
            match &mount.fs {
                FsNode::Ram(fs) => (data + fs.usage().0 / sunlight_mm::PAGE_SIZE,
                    metadata + fs.lifecycle_probe_metadata_pages()),
                FsNode::Fat(_) => (data, metadata),
            }
        })
    }

    pub fn open_handle_count(&self)""")],
"services/vfs_server/src/main.rs": [
("fn init_tmpfs_pages() {\n    use sunlight_mm::PAGE_SIZE;\n    const CHUNK_BYTES: usize = u128::BITS as usize * PAGE_SIZE;\n\n    struct Chunk {\n        base: u64,\n        used: u128,\n    }\n\n    static CHUNKS: spin::Mutex<Vec<Chunk>> = spin::Mutex::new(Vec::new());",
"""struct Chunk {
    base: u64,
    used: u128,
}

static CHUNKS: spin::Mutex<Vec<Chunk>> = spin::Mutex::new(Vec::new());
static FAIL_FRAME: core::sync::atomic::AtomicIsize = core::sync::atomic::AtomicIsize::new(-1);
static FAIL_CHUNK: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

fn init_tmpfs_pages() {
    use sunlight_mm::PAGE_SIZE;
    const CHUNK_BYTES: usize = u128::BITS as usize * PAGE_SIZE;"""),
("    fn allocate() -> Option<u64> {\n        use sunlight_libc::mman::*;",
"""    fn allocate() -> Option<u64> {
        use sunlight_libc::mman::*;
        use core::sync::atomic::Ordering::Relaxed;
        let budget = FAIL_FRAME.load(Relaxed);
        if budget == 0 {
            debug_log("[C2K8C5-FAULT] frame");
            return None;
        }
        if budget > 0 {
            FAIL_FRAME.store(budget - 1, Relaxed);
        }"""),
("        let mapped = mmap(\n            core::ptr::null_mut(),\n            CHUNK_BYTES,",
"""        let mapped = if FAIL_CHUNK.load(Relaxed) {
            debug_log("[C2K8C5-FAULT] chunk");
            Err(sunlight_libc::sys::Errno::NoMemory)
        } else { mmap(
            core::ptr::null_mut(),
            CHUNK_BYTES,"""),
("        );\n        let base = match mapped {", "        ) };\n        let base = match mapped {"),
("        let accepted = state.retention.dispatch_file(&mut control, registration, &frame);",
"""        use sunlight_ipc::vfs_rpc::file_transport as api;
        if let Ok(request) = api::Request::decode(&frame) {
            if request.op == api::OPEN {
                if let Some(phase) = request.payload.strip_prefix(b"/tmp/census-")
                    .and_then(|phase| core::str::from_utf8(phase).ok())
                {
                    let heap = sunlight_libc::alloc::heap_stats();
                    let (pages, handles) = {
                        let vfs = state.vfs.lock();
                        (vfs.lifecycle_probe_pages(), vfs.open_handle_count())
                    };
                    let (chunks, slots, capacity) = {
                        let pool = CHUNKS.lock();
                        (pool.len(), pool.iter().map(|chunk| chunk.used.count_ones()).sum::<u32>(),
                            pool.capacity())
                    };
                    debug_log(&alloc::format!("[C2K8C5-CENSUS] phase={phase} data={} metadata={} chunks={chunks} slots={slots} vector_capacity={capacity} handles={handles} heap_live={} heap_backing={} heap_free={} heap_largest={}",
                        pages.0, pages.1, heap.live_allocation_count, heap.allocated_backing_bytes,
                        heap.free_bytes, heap.largest_free_block));
                }
            }
        }
        use core::sync::atomic::Ordering::Relaxed;
        if let Ok(request) = api::Request::decode(&frame) {
            if request.op == api::WRITE {
                match request.payload {
                    b"C2K8C5:metadata" => FAIL_FRAME.store(0, Relaxed),
                    b"C2K8C5:data" => FAIL_FRAME.store(1, Relaxed),
                    b"C2K8C5:index" => FAIL_FRAME.store(2, Relaxed),
                    b"C2K8C5:chunk" => FAIL_CHUNK.store(true, Relaxed),
                    _ => {}
                }
            }
        }
        let accepted = state.retention.dispatch_file(&mut control, registration, &frame);
        FAIL_FRAME.store(-1, Relaxed);
        FAIL_CHUNK.store(false, Relaxed);""")],
"kernel/src/ipc/vfs_registration.rs": [
("static RUNTIME: spin::Mutex<Runtime> = spin::Mutex::new(Runtime::new());",
"""static RUNTIME: spin::Mutex<Runtime> = spin::Mutex::new(Runtime::new());

pub(crate) fn lifecycle_probe_obligations() -> (usize, usize, usize, usize, usize) {
    let runtime = RUNTIME.lock();
    (runtime.pending.len(), runtime.publications.iter().flatten().count(),
        runtime.file_publications.iter().flatten().count(),
        runtime.chdirs.iter().flatten().count(), runtime.spawns.iter().flatten().count())
}""")],
"kernel/src/arch/x86_64/syscall.rs": [
("    if let Ok(s) = core::str::from_utf8(&bytes[..copy_len]) {\n        #[cfg(feature = \"boot_resources\")]",
"""    if let Ok(s) = core::str::from_utf8(&bytes[..copy_len]) {
        if let Some(phase) = s.strip_prefix("[C2K8C5-CENSUS] phase=")
            .and_then(|rest| rest.split_whitespace().next())
        {
            let (pid, regions, queue, reply, deferred, reply_target) = {
                let sched = crate::sched::SCHEDULER.lock();
                let service = sched.current_process();
                (service.pid, service.address_space.region_count(), service.ipc_queue.len(),
                    usize::from(service.ipc_reply.is_some()), service.deferred_reply_targets.len(),
                    usize::from(service.ipc_reply_target.is_some()))
            };
            let (free, owned) = {
                let pmm = crate::PMM.lock();
                (pmm.free_page_count(), pmm.owned_frame_count(pid as u32))
            };
            let (descriptions, refs) = crate::process::fd_table::FdTable::service_description_counts();
            let (pending, stat, file, chdir, spawn) = crate::ipc::vfs_registration::lifecycle_probe_obligations();
            let endpoints = crate::capability::CAP_BROKER.lock().endpoints_owned_by(pid);
            let (endpoint_messages, endpoint_waiters) = endpoints.iter().fold((0, 0), |total, &endpoint| {
                let (messages, waiters) = crate::ipc::with_shard(endpoint, |bus|
                    (bus.pending_count(endpoint), bus.pending_callers_count(endpoint)));
                (total.0 + messages, total.1 + waiters)
            });
            crate::serial_println!("[C2K8C5-KERNEL] phase={phase} pid={pid} regions={regions} free_frames={free} owned_frames={owned} descriptions={descriptions} refs={refs} pending_stat={pending} published_stat={stat} files={file} chdirs={chdir} spawns={spawn} queue={queue} reply={reply} deferred={deferred} reply_target={reply_target} endpoints={} endpoint_messages={endpoint_messages} endpoint_waiters={endpoint_waiters}", endpoints.len());
        }
        #[cfg(feature = "boot_resources")]""")]
}
if args.ipc:
    edits["kernel/src/ipc/vfs_registration.rs"].append((
        "pub(crate) fn lifecycle_probe_obligations()",
        """pub(crate) fn lifecycle_probe_remote_ipc() -> (usize, usize, usize) {
    let runtime = RUNTIME.lock();
    runtime.remote.iter().flatten().fold((0, 0, 0), |(unsent, delivered, callers), remote| {
        (unsent + remote.unsent.iter().flatten().count(),
            delivered + usize::from(remote.delivered.is_some()),
            callers + remote.callers.iter().flatten().filter(|caller| caller.pending()).count())
    })
}

pub(crate) fn lifecycle_probe_obligations()""",
    ))
    edits["kernel/src/arch/x86_64/syscall.rs"].append((
        '            crate::serial_println!("[C2K8C5-KERNEL]',
        """            let mut pid_references = 0;
            crate::ipc::for_all_shards(|bus| pid_references += bus.pending_count_for_pid(pid));
            let (unsent, delivered, callers) = crate::ipc::vfs_registration::lifecycle_probe_remote_ipc();
            crate::serial_println!("[C2K8C5-IPC] phase={phase} pid_references={pid_references} remote_unsent={unsent} remote_delivered={delivered} remote_pending_callers={callers}");
            crate::serial_println!("[C2K8C5-KERNEL]""",
    ))

restore = args.action == "restore"
changes = []
for name, replacements in edits.items():
    path = Path(name)
    key = name.replace("/", "_")
    backup = root / f"{key}.original"
    modified = root / f"{key}.diagnostic"
    original = path.read_bytes()
    if restore:
        assert original == modified.read_bytes(), name
        changes.append((path, backup, modified, original, backup.read_bytes()))
    else:
        source = original.decode()
        for old, new in replacements:
            assert source.count(old) == 1, name
            source = source.replace(old, new)
        if backup.exists():
            assert original == backup.read_bytes(), name
        changes.append((path, backup, modified, original, source.encode()))

for path, backup, modified, original, replacement in changes:
    if not restore:
        backup.write_bytes(original)
        modified.write_bytes(replacement)
    path.write_bytes(replacement)
