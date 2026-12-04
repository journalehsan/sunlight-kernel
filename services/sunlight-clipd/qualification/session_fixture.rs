//! SUNLIGHT-CLIPBOARD-03 two-session security fixture.
//!
//! Each entry point is run from a distinct authenticated account session. The
//! probes never send a session identifier: clipd derives the caller's session
//! from the kernel-authenticated IPC badge. The deterministic tokens below are
//! inert and exist only to distinguish one session's content from another's.
#![allow(dead_code)]

extern crate alloc;

use alloc::{string::String, vec::Vec};
use core::fmt::Write;
use sunlight_clipd::{decode_item, encode_set_request, ClipboardKind, ClipboardSetRequest};
use sunlight_ipc::{
    debug_log, ipc_call, monotonic_millis, nameserver_lookup_timeout, shm_alloc, shm_free, shm_map,
    ClipMsg, IpcMsg, ProcessExit, SHM_PAGE,
};

struct Arena;

#[global_allocator]
static ALLOCATOR: Arena = Arena;

unsafe impl core::alloc::GlobalAlloc for Arena {
    unsafe fn alloc(&self, layout: core::alloc::Layout) -> *mut u8 {
        #[repr(align(4096))]
        struct Buffer([u8; 32768]);
        static mut BUFFER: Buffer = Buffer([0; 32768]);
        static mut USED: usize = 0;
        let start = (USED + layout.align() - 1) & !(layout.align() - 1);
        let end = start + layout.size();
        if end > 32768 || layout.align() > 4096 {
            return core::ptr::null_mut();
        }
        USED = end;
        core::ptr::addr_of_mut!(BUFFER.0).cast::<u8>().add(start)
    }

    unsafe fn dealloc(&self, _: *mut u8, _: core::alloc::Layout) {}
}

const MIME: &str = "text/plain";
const TOKEN_A: &str = "clip03-session-a-token";
const TOKEN_B: &str = "clip03-session-b-token";

fn fnv64(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100_0000_01B3);
    }
    hash
}

fn log_line(args: core::fmt::Arguments<'_>) {
    let mut line = heapless::String::<192>::new();
    let _ = line.write_fmt(args);
    debug_log(&line);
}

fn exit(ok: bool) -> ! {
    ProcessExit::exit(if ok { 0 } else { 1 });
}

fn lookup() -> Option<sunlight_ipc::CapabilityToken> {
    nameserver_lookup_timeout("clipd", 1000)
}

fn set_text(text: &str) -> Result<u32, ()> {
    let cap = lookup().ok_or(())?;
    let body = encode_set_request(&ClipboardSetRequest {
        kind: ClipboardKind::Text,
        mime: String::from(MIME),
        payload: Vec::from(text.as_bytes()),
        source_app: Some(String::from("clip03-fixture")),
    });
    if body.len() > SHM_PAGE {
        return Err(());
    }
    let (ptr, token) = shm_alloc().map_err(|_| ())?;
    unsafe { core::ptr::copy_nonoverlapping(body.as_ptr(), ptr, body.len()) };
    let reply = ipc_call(
        cap,
        IpcMsg::with_label(ClipMsg::SET_CLIPBOARD)
            .word(0, body.len() as u64)
            .with_cap(0, token),
    );
    let _ = shm_free(token);
    if reply.label == ClipMsg::REPLY && reply.words[0] != 0 {
        Ok(reply.words[0] as u32)
    } else {
        Err(())
    }
}

/// GET with caller-supplied extra words. clipd must ignore them and use the
/// kernel-derived session binding instead.
fn get_item_with_words(words: &[u64]) -> Option<(u32, String, Vec<u8>)> {
    let cap = lookup()?;
    let mut msg = IpcMsg::with_label(ClipMsg::GET_CLIPBOARD);
    for (index, value) in words.iter().enumerate() {
        msg = msg.word(index, *value);
    }
    let reply = ipc_call(cap, msg);
    if reply.label != ClipMsg::REPLY {
        return None;
    }
    let len = reply.words[1] as usize;
    let token = reply.caps[0];
    if !(1..=SHM_PAGE).contains(&len) {
        return None;
    }
    let ptr = shm_map(token).ok()?;
    let item = decode_item(unsafe { core::slice::from_raw_parts(ptr, len) }).ok()?;
    let _ = shm_free(token);
    Some((item.id, item.mime, item.payload))
}

fn get_item() -> Option<(u32, String, Vec<u8>)> {
    get_item_with_words(&[])
}

fn is_empty(reply: Option<(u32, String, Vec<u8>)>) -> bool {
    reply.is_none()
}

/// Spawn a detached child that outlives this probe and this session. It keeps
/// the inherited nameserver capability but loses the session binding once the
/// broker revokes the session, which is exactly the unauthorized-caller shape.
fn spawn_orphan() {
    let _ = sunlight_libc::spawn(
        b"/mnt/clip-session-orphan",
        &[b"clip-session-orphan"],
        None,
    );
}

/// Session A: publish the deterministic token and read it back exactly. The
/// process then exits, so a later A-check proves the item outlives the source.
pub fn run_a() -> ! {
    log_line(format_args!("[CLIP03] A START pid={}", sunlight_libc::getpid()));
    let set_ok = set_text(TOKEN_A).is_ok();
    log_line(format_args!(
        "[CLIP03] A SET {}",
        if set_ok { "PASS" } else { "FAIL" }
    ));
    let get_ok = match get_item() {
        Some((id, mime, payload)) => {
            let ok = mime == MIME && payload.as_slice() == TOKEN_A.as_bytes();
            log_line(format_args!(
                "[CLIP03] A GET id={id} len={} fnv={:#018x} {}",
                payload.len(),
                fnv64(&payload),
                if ok { "PASS" } else { "FAIL" }
            ));
            ok
        }
        None => {
            log_line(format_args!("[CLIP03] A GET FAIL empty"));
            false
        }
    };
    exit(set_ok && get_ok);
}

/// Session A (later process): the item must still be present and unchanged
/// after Session B published its own token.
pub fn run_a_check() -> ! {
    log_line(format_args!(
        "[CLIP03] A CHECK START pid={}",
        sunlight_libc::getpid()
    ));
    let ok = match get_item() {
        Some((id, mime, payload)) => {
            let ok = mime == MIME && payload.as_slice() == TOKEN_A.as_bytes();
            log_line(format_args!(
                "[CLIP03] A ISOLATED id={id} len={} fnv={:#018x} {}",
                payload.len(),
                fnv64(&payload),
                if ok { "PASS" } else { "FAIL" }
            ));
            ok
        }
        None => {
            log_line(format_args!("[CLIP03] A ISOLATED FAIL empty"));
            false
        }
    };
    exit(ok);
}

/// Session B: must not see Session A's item, must own its own item, and must
/// still resolve to its own item when the request carries forged session words.
pub fn run_b() -> ! {
    log_line(format_args!("[CLIP03] B START pid={}", sunlight_libc::getpid()));
    let cross_empty = is_empty(get_item());
    log_line(format_args!(
        "[CLIP03] B CROSS-SESSION-GET {}",
        if cross_empty { "PASS" } else { "FAIL" }
    ));
    let set_ok = set_text(TOKEN_B).is_ok();
    log_line(format_args!(
        "[CLIP03] B SET {}",
        if set_ok { "PASS" } else { "FAIL" }
    ));
    let own_ok = match get_item() {
        Some((id, mime, payload)) => {
            let ok = mime == MIME && payload.as_slice() == TOKEN_B.as_bytes();
            log_line(format_args!(
                "[CLIP03] B GET id={id} len={} fnv={:#018x} {}",
                payload.len(),
                fnv64(&payload),
                if ok { "PASS" } else { "FAIL" }
            ));
            ok
        }
        None => {
            log_line(format_args!("[CLIP03] B GET FAIL empty"));
            false
        }
    };
    // Forge a session-looking word pair. clipd must ignore it and answer for B.
    let forged_ok = match get_item_with_words(&[0xDEAD_BEEF, 0xFEED_FACE]) {
        Some((_, mime, payload)) => {
            mime == MIME && payload.as_slice() == TOKEN_B.as_bytes()
        }
        None => false,
    };
    log_line(format_args!(
        "[CLIP03] B FORGED-METADATA {}",
        if forged_ok { "PASS" } else { "FAIL" }
    ));
    // Leave a child behind that will attempt clipboard access after this
    // session is revoked.
    spawn_orphan();
    log_line(format_args!("[CLIP03] B ORPHAN-SPAWNED"));
    exit(cross_empty && set_ok && own_ok && forged_ok);
}

/// Orphan child of Session B. It holds the inherited nameserver capability but
/// its session is revoked when Session B logs out. It must therefore be
/// rejected with `ERR_UNAUTHORIZED` rather than served Session B's content.
pub fn run_orphan() -> ! {
    log_line(format_args!(
        "[CLIP03] ORPHAN START pid={}",
        sunlight_libc::getpid()
    ));
    let start = monotonic_millis();
    loop {
        if let Some(cap) = lookup() {
            let reply = ipc_call(cap, IpcMsg::with_label(ClipMsg::GET_CLIPBOARD));
            if reply.label == ClipMsg::ERROR && reply.words[0] == ClipMsg::ERR_UNAUTHORIZED {
                log_line(format_args!("[CLIP03] ORPHAN UNAUTHORIZED PASS"));
                exit(true);
            }
        }
        if monotonic_millis().saturating_sub(start) > 40_000 {
            log_line(format_args!("[CLIP03] ORPHAN UNAUTHORIZED FAIL timeout"));
            exit(false);
        }
        let req = sunlight_libc::time::Timespec {
            tv_sec: 0,
            tv_nsec: 400_000_000,
        };
        unsafe {
            sunlight_libc::time::nanosleep(&req, core::ptr::null_mut());
        }
    }
}

/// Session C (new session after B logged out): B's content must be reclaimed,
/// so a fresh session starts with an empty clipboard.
pub fn run_c() -> ! {
    log_line(format_args!("[CLIP03] C START pid={}", sunlight_libc::getpid()));
    let reclaimed = is_empty(get_item());
    log_line(format_args!(
        "[CLIP03] C RECLAIM {}",
        if reclaimed { "PASS" } else { "FAIL" }
    ));
    exit(reclaimed);
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    debug_log("[CLIP03] PANIC\n");
    ProcessExit::exit(1)
}
