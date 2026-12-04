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

const TEXT: &str = "clip01 Latin فارسی العربية Cafe\u{301} 😀\nsecond line";
const MIME: &str = "text/plain";
const SOURCE: &str = "clip-publish";

pub fn run(publish: bool) -> ! {
    let result = exchange(publish);
    debug_log(if result.is_ok() {
        "[CLIP01] PASS\n"
    } else {
        "[CLIP01] FAIL\n"
    });
    ProcessExit::exit(if result.is_ok() { 0 } else { 1 });
}

fn exchange(publish: bool) -> Result<(), ()> {
    let mut log = heapless::String::<512>::new();
    let request = if publish {
        ClipMsg::SET_CLIPBOARD
    } else {
        ClipMsg::GET_CLIPBOARD
    };
    let _ = writeln!(
        log,
        "[CLIP01] pid={} request={request:#x}",
        sunlight_libc::getpid()
    );
    debug_log(&log);
    let cap = nameserver_lookup_timeout("clipd", 1000).ok_or(())?;
    let mut msg = IpcMsg::with_label(request);
    let token = if publish {
        let body = encode_set_request(&ClipboardSetRequest {
            kind: ClipboardKind::Text,
            mime: String::from(MIME),
            payload: Vec::from(TEXT.as_bytes()),
            source_app: Some(String::from(SOURCE)),
        });
        let (ptr, token) = shm_alloc().map_err(|_| ())?;
        unsafe { core::ptr::copy_nonoverlapping(body.as_ptr(), ptr, body.len()) };
        msg = msg.word(0, body.len() as u64).with_cap(0, token);
        Some(token)
    } else {
        None
    };
    let reply = ipc_call(cap, msg);
    log.clear();
    let _ = writeln!(
        log,
        "[CLIP01] reply={:#x} word0={} word1={}",
        reply.label, reply.words[0], reply.words[1]
    );
    debug_log(&log);
    if let Some(token) = token {
        shm_free(token).map_err(|_| ())?;
    }
    if reply.label != ClipMsg::REPLY || reply.words[0] == 0 {
        return Err(());
    }
    if publish {
        return Ok(());
    }
    let len = reply.words[1] as usize;
    let token = reply.caps[0];
    let item = if (1..=SHM_PAGE).contains(&len) {
        shm_map(token).map_err(|_| ()).and_then(|ptr| {
            decode_item(unsafe { core::slice::from_raw_parts(ptr, len) }).map_err(|_| ())
        })
    } else {
        Err(())
    };
    shm_free(token).map_err(|_| ())?;
    let item = item?;
    log.clear();
    let _ = write!(
        log,
        "[CLIP01] id={} mime={} source={:?} len={} hex=",
        item.id,
        item.mime,
        item.source_app,
        item.payload.len()
    );
    for byte in item.payload.iter().take(96) {
        let _ = write!(log, "{byte:02x}");
    }
    let _ = writeln!(log);
    debug_log(&log);
    if item.id as u64 == reply.words[0]
        && item.kind == ClipboardKind::Text
        && item.mime == MIME
        && item.source_app.as_deref() == Some(SOURCE)
        && item.payload == TEXT.as_bytes()
    {
        Ok(())
    } else {
        Err(())
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    debug_log("[CLIP01] PANIC\n");
    ProcessExit::exit(1)
}
