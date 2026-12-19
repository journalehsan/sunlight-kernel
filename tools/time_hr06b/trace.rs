use super::*;

pub fn read(op: u64, index: u64) -> u64 {
    unsafe { sunlight_libc::sys::syscall3(0x48520a, op, index, 0) }
}

pub struct Waits {
    initial: u64,
    registered: u64,
    settled: u64,
    dispatch: Samples,
}

impl Waits {
    pub fn new() -> Self {
        Self {
            initial: read(123, 23),
            registered: 0,
            settled: 0,
            dispatch: Samples::default(),
        }
    }

    pub fn observe(&mut self) {
        if read(123, 2) != 0 {
            self.registered += 1;
            self.settled += u64::from(read(123, 17) == 1);
            let ready = read(123, 4);
            let dispatched = read(123, 5);
            if ready != 0 && dispatched >= ready {
                self.dispatch.record(dispatched - ready);
            }
        }
    }

    pub fn finish(&mut self, endpoint: EndpointId) -> bool {
        let revoked = read(129, endpoint.0) == u64::MAX;
        let outstanding = read(131, 0);
        let dispatches = read(123, 23).saturating_sub(self.initial);
        debug_log(&format!(
            "HR06B trace registered={} settled={} dispatches={dispatches} global_pending={outstanding} revoked={revoked}\n",
            self.registered, self.settled
        ));
        self.dispatch.report("dispatch");
        self.initial != u64::MAX && self.registered == self.settled && revoked
    }
}
