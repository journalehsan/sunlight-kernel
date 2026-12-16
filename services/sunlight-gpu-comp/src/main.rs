#![no_std]
#![no_main]
use sunlight_gpu_comp::Service;
use sunlight_ipc::{gpu_comp::*, *};
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    ProcessExit::exit(1)
}
#[no_mangle]
pub extern "C" fn _start() -> ! {
    let mut service = Service::new(current_process_generation());
    let endpoint = endpoint_create();
    if !nameserver_register(ENDPOINT, endpoint) {
        ProcessExit::exit(1)
    }
    debug_log("[GPU-COMP] registered ready");
    loop {
        let incoming = ipc_recv_timeout(endpoint, 250);
        service.reap(|(pid, generation)| process_is_alive_generation(pid, generation));
        if let Some(msg) = incoming {
            let generation = if matches!(msg.label, BIND_CUBE | RENDER | ACQUIRE) {
                display_caller(msg.badge)
            } else {
                caller_incarnation(msg.badge)
            };
            let reply = service.dispatch(msg, generation);
            let sent = ipc_reply_result(reply).is_ok();
            if sent && reply.label == REPLY && msg.label == RENDER {
                service.render(reply.words[2]);
            }
            if !sent && reply.label == REPLY && matches!(msg.label, CREATE | BIND_CUBE | RENDER) {
                service.dispatch(
                    IpcMsg {
                        badge: msg.badge,
                        ..request(DESTROY, reply.words[1], reply.words[2], 0)
                    },
                    generation,
                );
            }
        }
    }
}
