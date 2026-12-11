#![no_main]
#![no_std]
use sunlight_ipc::{
    debug_log, ipc_call_timeout, nameserver_lookup_timeout, usb_storage::*, IpcMsg, ProcessExit,
};

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    ProcessExit::exit(2)
}

fn probe() -> Option<()> {
    let ep = nameserver_lookup_timeout(ENDPOINT, 1000).filter(|ep| endpoint_is_owner(*ep))?;
    let call = |msg| ipc_call_timeout(ep, msg, 4000).ok();
    let grant = call(IpcMsg::with_label(LIST).word(0, 3))?;
    if grant.label == DENIED {
        debug_log("[BLOCK-PROBE] issuance denied\n");
        return Some(());
    }
    if grant.label != OK {
        return None;
    }
    let op = |label| IpcMsg::with_label(label).word(0, grant.words[0]);
    let request = call(op(READ).word(1, 0).word(2, 1))?;
    if request.label != OK {
        return None;
    }
    let retained = |label| IpcMsg::with_label(label).word(0, request.words[0]);
    let deadline = sunlight_ipc::monotonic_millis().checked_add(3000)?;
    let result = loop {
        let result = call(retained(STATUS))?;
        if result.label != PENDING {
            break result;
        }
        if sunlight_ipc::monotonic_millis() >= deadline {
            return None;
        }
        let delay = sunlight_libc::time::Timespec {
            tv_sec: 0,
            tv_nsec: 10_000_000,
        };
        unsafe { sunlight_libc::time::nanosleep(&delay, core::ptr::null_mut()) };
    };
    if result.label != OK || result.words[0] != 512 {
        return None;
    }
    for offset in (0..512).step_by(CHUNK_BYTES) {
        let reply = call(retained(CHUNK).word(1, offset as u64))?;
        if reply.label != OK || reply.word_count != 4 {
            return None;
        }
        for (word_index, word) in reply.words[..4].iter().enumerate() {
            for (byte_index, byte) in word.to_le_bytes().iter().enumerate() {
                if *byte != ((offset + 8 * word_index + byte_index) * 29) as u8 {
                    return None;
                }
            }
        }
    }
    debug_log("[BLOCK-PROBE] verified 512 fixture bytes\n");
    if call(retained(RELEASE))?.label != OK
        || call(op(READ).word(1, 8).word(2, 1))?.label != INVALID
        || call(op(WRITE).word(1, 0).word(2, 1))?.label != DENIED
        || call(op(FLUSH))?.label != DENIED
        || (option_env!("SUNLIGHT_USB_PROVISION") == Some("1") &&
            call(IpcMsg::with_label(REQUEST_WRITE).word(0, 3))?.label == OK)
        || call(op(REVOKE_GRANT))?.label != OK
        || call(op(READ).word(1, 0).word(2, 1))?.label != DENIED
    {
        return None;
    }
    debug_log("[BLOCK-PROBE] range/write/flush/revoke PASS\n");
    Some(())
}

#[no_mangle]
pub extern "C" fn _start() -> ! {
    debug_log("[BLOCK-PROBE] start\n");
    if probe().is_some() {
        ProcessExit::exit(0)
    }
    debug_log("[BLOCK-PROBE] FAIL\n");
    ProcessExit::exit(1)
}
