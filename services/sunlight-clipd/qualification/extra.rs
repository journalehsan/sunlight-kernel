extern crate alloc;

use alloc::{string::String, vec::Vec};
use core::fmt::Write;
use sunlight_clipd::{decode_item, encode_set_request, ClipboardKind, ClipboardSetRequest};
use sunlight_ipc::{
    debug_log, ipc_call, nameserver_lookup_timeout, shm_alloc, shm_free, shm_map, ClipMsg, IpcMsg,
    ProcessExit, SHM_PAGE,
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
const SOURCE: &str = "clip-publish-line";

/// Publish one text item and report the service verdict.
///
/// `expect_too_large` selects the bounded-payload case: the encoded request
/// still fits one SHM page, so the service must reject the text payload itself.
pub fn publish(tag: &str, text: &str, expect_too_large: bool) -> ! {
    let result = exchange(tag, text, expect_too_large);
    let mut log = heapless::String::<128>::new();
    let _ = writeln!(
        log,
        "[CLIP02] {tag} {}",
        if result.is_ok() { "PASS" } else { "FAIL" }
    );
    debug_log(&log);
    ProcessExit::exit(if result.is_ok() { 0 } else { 1 });
}

/// Read the current item and compare its payload with `expected`, ignoring the
/// source application so a widget copy can be verified after republishing.
pub fn verify(tag: &str, expected: &str) -> ! {
    let item = current_item();
    let mut log = heapless::String::<160>::new();
    let ok = match &item {
        Some((id, mime, payload)) => {
            let _ = writeln!(
                log,
                "[CLIP02] {tag} id={id} mime={mime} len={}",
                payload.len()
            );
            debug_log(&log);
            mime.as_str() == MIME && payload.as_slice() == expected.as_bytes()
        }
        None => false,
    };
    log.clear();
    let _ = writeln!(log, "[CLIP02] {tag} {}", if ok { "PASS" } else { "FAIL" });
    debug_log(&log);
    ProcessExit::exit(if ok { 0 } else { 1 });
}

fn current_item() -> Option<(u32, String, Vec<u8>)> {
    let cap = nameserver_lookup_timeout("clipd", 1000)?;
    let reply = ipc_call(cap, IpcMsg::with_label(ClipMsg::GET_CLIPBOARD));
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

fn exchange(tag: &str, text: &str, expect_too_large: bool) -> Result<(), ()> {
    let mut log = heapless::String::<128>::new();
    let _ = writeln!(
        log,
        "[CLIP02] {tag} pid={} bytes={}",
        sunlight_libc::getpid(),
        text.len()
    );
    debug_log(&log);
    let cap = nameserver_lookup_timeout("clipd", 1000).ok_or(())?;
    let body = encode_set_request(&ClipboardSetRequest {
        kind: ClipboardKind::Text,
        mime: String::from(MIME),
        payload: Vec::from(text.as_bytes()),
        source_app: Some(String::from(SOURCE)),
    });
    if body.len() > SHM_PAGE {
        // The probe deliberately keeps the request page-sized so the service
        // exercises its payload bound rather than the transport bound.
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
    log.clear();
    let _ = writeln!(
        log,
        "[CLIP02] {tag} reply={:#x} word0={} word1={}",
        reply.label, reply.words[0], reply.words[1]
    );
    debug_log(&log);
    if expect_too_large {
        if reply.label == ClipMsg::ERROR && reply.words[0] == ClipMsg::ERR_TOO_LARGE {
            Ok(())
        } else {
            Err(())
        }
    } else if reply.label == ClipMsg::REPLY && reply.words[0] != 0 {
        Ok(())
    } else {
        Err(())
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    debug_log("[CLIP02] PANIC\n");
    ProcessExit::exit(1)
}
