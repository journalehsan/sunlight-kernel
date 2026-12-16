use super::*;
use sunlight_ipc::gpu_comp::*;
#[derive(Default)]
pub(super) struct Gate {
    phase: u8,
    epoch: u64,
    peer: u32,
}
impl Gate {
    pub(super) fn poll(&mut self, services: &ServiceTable, spawn: CapabilityToken) {
        if self.phase == 3 {
            return;
        }
        let Some(pid) = services
            .find_by_name("sunlight-gpu-comp")
            .and_then(|idx| services.get(idx))
            .and_then(entry_pid)
        else {
            return;
        };
        let Some(cap) = nameserver_lookup(ENDPOINT) else {
            return;
        };
        let call = |msg| sunlight_ipc::ipc_call_timeout(cap, msg, 1000).unwrap();
        let hello = call(request(HELLO, 0, 0, 0));
        assert_eq!(hello.label, REPLY);
        let epoch = hello.words[1];
        let check = |op, handle, arg, label, value| {
            let reply = call(request(op, epoch, handle, arg));
            assert_eq!((reply.label, reply.words[3]), (label, value));
            reply.words[2]
        };
        match self.phase {
            0 => {
                self.epoch = epoch;
                assert_eq!(
                    check(CREATE, 0, size(32, 32), REPLY, State::Created as u64),
                    1
                );
                self.peer = spawn_named_with_identity(
                    spawn,
                    "/sbin/comp-peer",
                    "comp-peer",
                    0,
                    0,
                    0,
                    true,
                    false,
                )
                .unwrap()
                .0;
                self.phase = 1;
            }
            1 => {
                if process_is_alive(self.peer as u64) {
                    return;
                }
                check(QUERY, 2, 0, ERROR, Fault::Stale as u64);
                check(QUERY, 1, 0, REPLY, State::Ready as u64);
                check(RESIZE, 1, size(64, 64), REPLY, State::Ready as u64);
                check(SUBMIT, 1, 1, REPLY, State::Submitted as u64);
                check(SUBMIT, 1, 1, ERROR, Fault::Busy as u64);
                check(POLL, 1, 1, REPLY, State::InFlight as u64);
                check(CANCEL, 1, 1, REPLY, State::Cancelled as u64);
                check(POLL, 1, 1, ERROR, Fault::Transition as u64);
                check(DESTROY, 1, 0, REPLY, State::Destroyed as u64);
                let next = check(CREATE, 0, size(4, 4), REPLY, State::Created as u64);
                assert_eq!(next, 3);
                check(QUERY, 1, 0, ERROR, Fault::Stale as u64);
                check(QUERY, next, 0, REPLY, State::Ready as u64);
                check(SUBMIT, next, 2, REPLY, State::Submitted as u64);
                check(POLL, next, 2, REPLY, State::InFlight as u64);
                check(POLL, next, 2, COMPLETE, 2);
                check(DISCONNECT, 0, 0, REPLY, 0);
                check(QUERY, next, 0, ERROR, Fault::Stale as u64);
                debug_log("[GPU-COMP] lifecycle isolation cancellation cleanup PASS");
                libc::kill(pid as u64, 9).unwrap();
                self.phase = 2;
            }
            _ if epoch != self.epoch => {
                assert_eq!(
                    check(CREATE, 0, size(8, 8), REPLY, State::Created as u64),
                    1
                );
                let stale = call(request(QUERY, self.epoch, 1, 0));
                assert_eq!((stale.label, stale.words[3]), (ERROR, Fault::Stale as u64));
                check(DISCONNECT, 0, 0, REPLY, 0);
                self.phase = 3;
                debug_log("[GPU-COMP] supervised restart and epoch rejection PASS");
            }
            _ => {}
        }
    }
}
