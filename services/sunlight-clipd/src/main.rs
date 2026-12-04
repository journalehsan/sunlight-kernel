#![no_std]
#![no_main]
#![allow(static_mut_refs)]

extern crate alloc;

use alloc::vec::Vec;

use sunlight_clipd::{
    decode_set_request, encode_item, encode_summary_list, ClipError, ReplyLedger, SessionKey,
    SessionTable,
};
use sunlight_ipc::{
    clipboard_caller_credentials, clipboard_session_live, debug_log, endpoint_create, ipc_recv, ipc_recv_timeout,
    ipc_reply_and_recv_timeout, monotonic_millis, nameserver_register, shm_alloc, shm_free, shm_map,
    CapabilityToken, ClipMsg, IpcMsg, SHM_PAGE,
};

/// Periodic reclamation interval. Incoming IPC still wakes the loop
/// immediately; the timeout only bounds how long a revoked session's state can
/// linger after its owner logs out.
const SWEEP_INTERVAL_MS: u64 = 500;

#[global_allocator]
static ALLOCATOR: sunlight_libc::alloc::SunlightAlloc = sunlight_libc::alloc::SunlightAlloc;

/// Clipboard-specific shared-memory accounting.
///
/// Each category is counted independently; they are not interchangeable:
///
/// * `SHM_REQUEST_PAGES` / `SHM_REQUEST_RELEASES` count caller-owned request
///   pages clipd mapped and then released (one view in clipd's address space).
/// * `SHM_REPLY_ALLOCS` counts pages clipd allocated (one owner view each).
/// * `SHM_REPLY_TRANSFERS` counts reply pages whose token was handed to a
///   caller. A transfer does not free clipd's own view.
/// * `SHM_REPLY_RELEASES` counts clipd's own reply views released through the
///   per-caller ledger below. `outstanding_reply_views` is the only valid
///   alloc-minus-release comparison because both sides are clipd-owned views.
///
/// Counters are single-threaded, so plain statics are sufficient.
static mut SHM_REQUEST_PAGES: u64 = 0;
static mut SHM_REQUEST_RELEASES: u64 = 0;
static mut SHM_REQUEST_RELEASE_FAILURES: u64 = 0;
static mut SHM_REPLY_ALLOCS: u64 = 0;
static mut SHM_REPLY_ALLOC_FAILURES: u64 = 0;
static mut SHM_REPLY_TRANSFERS: u64 = 0;
static mut SHM_REPLY_RELEASES: u64 = 0;
static mut SHM_REPLY_RELEASE_FAILURES: u64 = 0;
static mut SHM_CENSUS_DIRTY: bool = false;

macro_rules! serial_println {
    ($($arg:tt)*) => {{
        use core::fmt::Write;
        let mut buf = heapless::String::<384>::new();
        let _ = write!(&mut buf, $($arg)*);
        debug_log(&buf);
    }};
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    serial_println!("[CLIPD] starting");
    let ep = endpoint_create();
    nameserver_register("clipd", ep);
    serial_println!("[CLIPD] registered");

    let mut table = SessionTable::new();
    let mut ledger = ReplyLedger::new();

    let mut msg = ipc_recv(ep);
    loop {
        // Reclaim clipboard state for sessions the broker no longer considers
        // live *before* serving the next request. This makes reclamation
        // deterministic on the first request after a session terminates rather
        // than waiting for an idle timeout, and guarantees a stale session's
        // content can never be observed by a request handled in the same pass.
        // The caller's own session is live (it is issuing the request), so the
        // pre-serve sweep never drops the state the request is about to use.
        sweep(&mut table, &mut ledger);
        // Release this caller's previous reply view before serving its next
        // request. The caller's synchronous `ipc_call` has already returned, so
        // it has mapped and freed its own view of that page.
        if let Some(token) = ledger.take(msg.badge) {
            release_reply_view(token);
        }
        let reply = match handle_request(&mut table, &msg) {
            Ok(reply) => reply,
            Err(err) => IpcMsg::with_label(ClipMsg::ERROR).word(0, err.code()),
        };
        if reply.cap_count > 0 && reply.caps[0] != CapabilityToken::INVALID {
            if let Some(displaced) = ledger.record(msg.badge, reply.caps[0]) {
                release_reply_view(displaced);
            }
            unsafe {
                SHM_REPLY_TRANSFERS = SHM_REPLY_TRANSFERS.saturating_add(1);
                SHM_CENSUS_DIRTY = true;
            }
        }
        serial_println!(
            "[CLIPD] reply label={:#x} w0={} w1={} caps={} sessions={}",
            reply.label,
            reply.words[0],
            reply.words[1],
            reply.cap_count,
            table.session_count()
        );
        match ipc_reply_and_recv_timeout(ep, reply, SWEEP_INTERVAL_MS) {
            Some(next) => msg = next,
            None => loop {
                sweep(&mut table, &mut ledger);
                if ledger.tracked() == 0 && table.session_count() == 0 {
                    msg = ipc_recv(ep);
                    break;
                }
                if let Some(next) = ipc_recv_timeout(ep, SWEEP_INTERVAL_MS) {
                    msg = next;
                    break;
                }
            },
        }
    }
}

/// Reclaim clipboard state for sessions the broker no longer considers live.
fn sweep(table: &mut SessionTable, ledger: &mut ReplyLedger) {
    let reclaimed = table.retain_live(|key| clipboard_session_live(key.id, key.epoch));
    let drained = ledger.drain_dead(
        |pid| clipboard_caller_credentials(pid).is_some(),
        release_reply_view,
    );
    if reclaimed > 0 {
        let (reply_allocs, request_releases, alloc_failures) = unsafe {
            (
                SHM_REPLY_ALLOCS,
                SHM_REQUEST_RELEASES,
                SHM_REPLY_ALLOC_FAILURES,
            )
        };
        // Preserve the CLIPBOARD-03 reclaim line the existing harness matches.
        serial_println!(
            "[CLIPD] reclaim sessions={} remaining={} shm_reply_allocs={} shm_request_frees={} shm_alloc_failures={}",
            reclaimed,
            table.session_count(),
            reply_allocs,
            request_releases,
            alloc_failures
        );
    }
    let dirty = unsafe { SHM_CENSUS_DIRTY };
    if reclaimed > 0 || drained > 0 || dirty {
        emit_shm_census(table, ledger);
    }
}

/// Release clipd's own view of a reply page. The caller owns a separate view
/// that it releases itself; the shared region is reclaimed when the last view
/// goes away.
fn release_reply_view(token: CapabilityToken) {
    match shm_free(token) {
        Ok(()) => unsafe {
            SHM_REPLY_RELEASES = SHM_REPLY_RELEASES.saturating_add(1);
            SHM_CENSUS_DIRTY = true;
        },
        Err(_) => unsafe {
            SHM_REPLY_RELEASE_FAILURES = SHM_REPLY_RELEASE_FAILURES.saturating_add(1);
            SHM_CENSUS_DIRTY = true;
        },
    }
}

fn emit_shm_census(table: &SessionTable, ledger: &ReplyLedger) {
    let (
        request_pages,
        request_releases,
        request_release_failures,
        reply_allocs,
        reply_alloc_failures,
        reply_transfers,
        reply_releases,
        reply_release_failures,
    ) = unsafe {
        (
            SHM_REQUEST_PAGES,
            SHM_REQUEST_RELEASES,
            SHM_REQUEST_RELEASE_FAILURES,
            SHM_REPLY_ALLOCS,
            SHM_REPLY_ALLOC_FAILURES,
            SHM_REPLY_TRANSFERS,
            SHM_REPLY_RELEASES,
            SHM_REPLY_RELEASE_FAILURES,
        )
    };
    let outstanding = reply_allocs.saturating_sub(reply_releases);
    let tracked = ledger.tracked();
    serial_println!(
        "[CLIPD] shm census request_pages={} request_releases={} request_release_failures={} reply_allocs={} reply_transfers={} reply_releases={} reply_release_failures={} reply_alloc_failures={} outstanding_reply_views={} tracked={} sessions={}",
        request_pages,
        request_releases,
        request_release_failures,
        reply_allocs,
        reply_transfers,
        reply_releases,
        reply_release_failures,
        reply_alloc_failures,
        outstanding,
        tracked,
        table.session_count()
    );
    unsafe {
        SHM_CENSUS_DIRTY = false;
    }
}

/// Resolve the kernel-authenticated session binding of the IPC caller.
///
/// The caller PID comes from the kernel-populated `msg.badge`; the session
/// identity comes from the clipboard credential syscall. No field in the
/// request is trusted as identity. A caller with no live authenticated session
/// is rejected before any clipboard state is touched.
fn caller_session(msg: &IpcMsg) -> Result<SessionKey, ClipError> {
    let credentials =
        clipboard_caller_credentials(msg.badge).ok_or(ClipError::Unauthorized)?;
    let key = SessionKey::new(credentials.session_id, credentials.session_epoch)
        .ok_or(ClipError::Unauthorized)?;
    serial_println!(
        "[CLIPD] request badge={} uid={} gen={} session={}/{} label={:#x}",
        credentials.pid,
        credentials.uid,
        credentials.generation,
        key.id,
        key.epoch,
        msg.label
    );
    Ok(key)
}

fn handle_request(table: &mut SessionTable, msg: &IpcMsg) -> Result<IpcMsg, ClipError> {
    let key = caller_session(msg)?;
    match msg.label {
        ClipMsg::SET_CLIPBOARD => {
            let request = decode_set_request(&take_request_page(msg)?)?;
            // Optional compare-and-set for a partially completed cut operation.
            let expected = if msg.word_count > 1 { msg.words[1] } else { 0 };
            let state = table.ensure(key)?;
            if !state.matches_expected_current(expected) {
                return Ok(IpcMsg::with_label(ClipMsg::REPLY));
            }
            let outcome = state.set_item(request, monotonic_millis())?;
            Ok(IpcMsg::with_label(ClipMsg::REPLY).word(0, outcome.current_id as u64))
        }
        ClipMsg::GET_CLIPBOARD => match table.get(key).and_then(|state| state.current()) {
            Some(item) => reply_with_bytes(ClipMsg::REPLY, item.id as u64, &encode_item(item)),
            None => Ok(IpcMsg::with_label(ClipMsg::REPLY).word(0, 0).word(1, 0)),
        },
        ClipMsg::GET_CLIPBOARD_SUMMARY => {
            let summary = table
                .get(key)
                .and_then(|state| state.summaries().into_iter().find(|entry| entry.is_current));
            match summary {
                Some(summary) => reply_with_bytes(
                    ClipMsg::REPLY,
                    summary.id as u64,
                    &encode_summary_list(core::slice::from_ref(&summary)),
                ),
                None => Ok(IpcMsg::with_label(ClipMsg::REPLY).word(0, 0).word(1, 0)),
            }
        }
        ClipMsg::LIST_CLIPBOARD_HISTORY => {
            let (summaries, current_id) = match table.get(key) {
                Some(state) => (state.summaries(), state.current_id().unwrap_or(0)),
                None => (Vec::new(), 0),
            };
            let reply = reply_with_bytes(
                ClipMsg::REPLY,
                summaries.len() as u64,
                &encode_summary_list(&summaries),
            )?;
            Ok(reply.word(2, u64::from(current_id)))
        }
        ClipMsg::SELECT_CLIPBOARD_HISTORY_ITEM => {
            if msg.word_count < 2 {
                return Err(ClipError::BadRequest);
            }
            let state = table.get_mut(key).ok_or(ClipError::NotFound)?;
            let id = match msg.words[0] {
                ClipMsg::SELECT_BY_INDEX => state.select_by_index(msg.words[1] as usize)?,
                ClipMsg::SELECT_BY_ID => {
                    let id = u32::try_from(msg.words[1]).map_err(|_| ClipError::BadRequest)?;
                    let created_at_ms = (msg.word_count > 2).then_some(msg.words[2]);
                    state.select_listed_item(id, created_at_ms)?
                }
                _ => return Err(ClipError::BadRequest),
            };
            Ok(IpcMsg::with_label(ClipMsg::REPLY).word(0, id as u64))
        }
        ClipMsg::CLEAR_CLIPBOARD => {
            // Zero preserves the unconditional CLI operation.
            let expected = if msg.word_count > 0 { msg.words[0] } else { 0 };
            let Some(state) = table.get_mut(key) else {
                return Ok(IpcMsg::with_label(ClipMsg::REPLY).word(0, 0));
            };
            if !state.matches_expected_current(expected) {
                return Ok(IpcMsg::with_label(ClipMsg::REPLY));
            }
            state.clear_current();
            Ok(IpcMsg::with_label(ClipMsg::REPLY).word(0, 0))
        }
        ClipMsg::CLEAR_CLIPBOARD_HISTORY => {
            if let Some(state) = table.get_mut(key) {
                let _ = state.clear_history();
            }
            Ok(IpcMsg::with_label(ClipMsg::REPLY).word(0, 0))
        }
        _ => Err(ClipError::BadRequest),
    }
}

fn take_request_page(msg: &IpcMsg) -> Result<Vec<u8>, ClipError> {
    let len = msg.words[0] as usize;
    let token = msg.caps[0];
    if len == 0 || len > SHM_PAGE || token == CapabilityToken::INVALID {
        return Err(ClipError::BadRequest);
    }
    let ptr = shm_map(token).map_err(|_| ClipError::BadRequest)?;
    unsafe {
        SHM_REQUEST_PAGES = SHM_REQUEST_PAGES.saturating_add(1);
        SHM_CENSUS_DIRTY = true;
    }
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len) }.to_vec();
    match shm_free(token) {
        Ok(()) => unsafe {
            SHM_REQUEST_RELEASES = SHM_REQUEST_RELEASES.saturating_add(1);
        },
        Err(_) => unsafe {
            SHM_REQUEST_RELEASE_FAILURES = SHM_REQUEST_RELEASE_FAILURES.saturating_add(1);
        },
    }
    Ok(bytes)
}

fn reply_with_bytes(label: u64, value0: u64, bytes: &[u8]) -> Result<IpcMsg, ClipError> {
    if bytes.len() > SHM_PAGE {
        return Err(ClipError::TooLarge);
    }
    let (ptr, token) = match shm_alloc() {
        Ok(pair) => pair,
        Err(_) => {
            unsafe {
                SHM_REPLY_ALLOC_FAILURES = SHM_REPLY_ALLOC_FAILURES.saturating_add(1);
                SHM_CENSUS_DIRTY = true;
            }
            return Err(ClipError::Internal);
        }
    };
    unsafe {
        SHM_REPLY_ALLOCS = SHM_REPLY_ALLOCS.saturating_add(1);
        SHM_CENSUS_DIRTY = true;
    }
    unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
    }
    Ok(IpcMsg::with_label(label)
        .word(0, value0)
        .word(1, bytes.len() as u64)
        .with_cap(0, token))
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    debug_log("[CLIPD] PANIC\n");
    loop {}
}
