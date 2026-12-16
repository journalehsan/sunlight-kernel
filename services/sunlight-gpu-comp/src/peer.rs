#![no_std]
#![no_main]
use sunlight_ipc::{gpu_comp::*, *};
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    debug_log("[GPU-COMP] peer FAIL");
    ProcessExit::exit(1)
}
#[no_mangle]
pub extern "C" fn _start() -> ! {
    let cap = nameserver_lookup(ENDPOINT).unwrap();
    let call = |msg| ipc_call_timeout(cap, msg, 1000).unwrap();
    let epoch = call(request(HELLO, 0, 0, 0)).words[1];
    let denied = call(request(DESTROY, epoch, 1, 0));
    assert_eq!(
        (denied.label, denied.words[3]),
        (ERROR, Fault::Denied as u64)
    );
    let handle = call(request(CREATE, epoch, 0, size(8, 8))).words[2];
    assert_eq!(handle, 2);
    for (op, arg, state) in [
        (QUERY, 0, State::Ready),
        (SUBMIT, 1, State::Submitted),
        (POLL, 1, State::InFlight),
    ] {
        let reply = call(request(op, epoch, handle, arg));
        assert_eq!((reply.label, reply.words[3]), (REPLY, state as u64));
    }
    debug_log("[GPU-COMP] cross-client denied, exiting in-flight PASS");
    ProcessExit::exit(0)
}
