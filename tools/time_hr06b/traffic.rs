//! Optional native peer for the HR-06A message/STOP transaction contract.
use super::*;
use core::sync::atomic::{AtomicBool, Ordering};
pub const MSG: u64 = 0x48520600;
pub const STOP: u64 = MSG + 1;
static BURST: AtomicBool = AtomicBool::new(false);
static COMPLETE: AtomicBool = AtomicBool::new(false);
pub fn completed() -> bool {
    COMPLETE.load(Ordering::Acquire)
}
pub fn start(send: CapabilityToken, burst: bool) -> Option<sunlight_libc::thread::JoinHandle> {
    BURST.store(burst, Ordering::Release);
    unsafe {
        sunlight_libc::thread::spawn_with_stack(sender, send.0 as *mut u8, 128 * 1024, false).ok()
    }
}
extern "C" fn sender(arg: *mut u8) -> *mut u8 {
    let sink = CapabilityToken(arg as u64);
    let at = monotonic_now_ns().unwrap() + 3 * SECOND;
    if sleep_until_ns(at).is_err() {
        return core::ptr::null_mut();
    }
    let mut seq = 0;
    #[cfg(feature = "wait-trace")]
    let mut admission = Samples::default();
    let burst = BURST.load(Ordering::Acquire);
    loop {
        let stamp = monotonic_now_ns().unwrap();
        let stop = !burst || stamp >= at + 4 * SECOND;
        let id = if stop { u64::MAX } else { seq };
        if stop {
            debug_log(&format!("HR06-TX v=1 id={id} stamp={stamp} stage=submit\n"));
        }
        let mut msg = IpcMsg::with_label(if stop { STOP } else { MSG })
            .word(0, id)
            .word(1, stamp);
        msg.caps[0] = sink;
        msg.cap_count = 1;
        if !ipc_call_timeout(sink, msg, 2000).is_ok_and(|r| r.label == MSG && r.words[0] == id) {
            break;
        }
        #[cfg(feature = "wait-trace")]
        {
            let entry = trace::read(127, 0);
            let queued = trace::read(127, 4);
            if queued >= entry && entry != 0 {
                admission.record(queued - entry);
            }
        }
        if stop {
            debug_log(&format!(
                "HR06-TX v=1 id={id} stamp={stamp} stage=reply-complete\n"
            ));
            #[cfg(feature = "wait-trace")]
            admission.report("admission");
            COMPLETE.store(true, Ordering::Release);
            break;
        }
        seq += 1;
    }
    core::ptr::null_mut()
}
