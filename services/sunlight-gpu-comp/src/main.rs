#![no_std]
#![no_main]
use sunlight_gpu_comp::{advance_burst, Receive, Service, WaitPolicy};
use sunlight_ipc::{gpu_comp::*, *};
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    ProcessExit::exit(1)
}
#[no_mangle]
pub extern "C" fn _start() -> ! {
    let mut service = Service::new(current_process_generation());
    use sunlight_ipc::gpu_3d::cube::{self, FrameStep};
    let endpoint = endpoint_create();
    let mut recovering = true;
    let mut wait = WaitPolicy::default();
    if !nameserver_register(ENDPOINT, endpoint) {
        ProcessExit::exit(1)
    }
    debug_log("[GPU-COMP] registered ready");
    #[cfg(feature = "gpu-comp-test")]
    let mut samples = 0u32;
    #[cfg(feature = "gpu-comp-test")]
    let mut draw = (0, 0, 0, 0);
    #[cfg(feature = "gpu-comp-test")]
    let mut profile = None::<LoopSample>;
    loop {
        #[cfg(feature = "gpu-comp-test")]
        let active = service.active();
        #[cfg(feature = "gpu-comp-test")]
        let advance_start = profile.as_ref().map(|_| frame_clock());
        let (last, checks) = advance_burst(|| {
            if recovering {
                return match cube::frame_step(cube::RECOVER, 0, None, 0, None) {
                    Ok(FrameStep::Pending) => FrameStep::Pending,
                    Ok(FrameStep::Submitted) => FrameStep::Submitted,
                    result => {
                        if result.is_err() {
                            debug_log("[GPU-COMP] recovery failed");
                        }
                        recovering = false;
                        FrameStep::Complete
                    }
                };
            }
            let (state, reply) = service.advance();
            if let Some((token, reply)) = reply {
                if let Err(status) = ipc_complete_deferred_reply(token, reply) {
                    sunlight_gpu_comp::failure(format_args!(
                        "[GPU-COMP] deferred ACQUIRE failed {status:?}\n"
                    ));
                }
            }
            state
        });
        #[cfg(feature = "gpu-comp-test")]
        if let Some(sample) = profile.as_mut() {
            sample.checks += checks;
        }
        #[cfg(feature = "gpu-comp-test")]
        if active && !service.active() {
            draw.3 = monotonic_millis();
            if let Some(mut sample) = profile.take() {
                sample.advance += frame_clock() - advance_start.unwrap();
                sample.turns += 1;
                sample.report();
            }
        }
        #[cfg(feature = "gpu-comp-test")]
        let receive_start = profile.as_mut().map(|sample| {
            sample.turns += 1;
            sample.advance += frame_clock() - advance_start.unwrap();
            frame_clock()
        });
        let receive = wait.after_advance(service.active() || recovering, last, checks);
        let incoming = match receive {
            Receive::Idle => ipc_recv_timeout(endpoint, 250),
            Receive::PendingTimeout => ipc_recv_timeout(endpoint, 1),
            Receive::Try => ipc_try_recv(endpoint),
        };
        #[cfg(feature = "gpu-comp-test")]
        if let (Some(sample), Some(start)) = (profile.as_mut(), receive_start) {
            let cycles = frame_clock() - start;
            sample.receive += cycles;
            sample.peak_receive = sample.peak_receive.max(cycles);
            if receive == Receive::PendingTimeout {
                sample.timed += 1;
                sample.timed_cycles += cycles;
                sample.empty_timed += u32::from(incoming.is_none());
            }
        }
        #[cfg(feature = "gpu-comp-test")]
        let received = monotonic_millis();
        if incoming.is_some() || receive != Receive::Try {
            service.reap(|(pid, generation)| process_is_alive_generation(pid, generation));
        }
        if let Some(msg) = incoming {
            let generation = if matches!(msg.label, BIND_CUBE | RENDER | ACQUIRE) {
                display_caller(msg.badge)
            } else {
                caller_incarnation(msg.badge)
            };
            if service.defer_acquire(&msg, generation, || ipc_defer_reply().ok()) {
                continue;
            }
            let reply = if recovering && msg.label == RENDER {
                request(ERROR, current_process_generation(), 0, Fault::Busy as u64)
            } else {
                service.dispatch(msg, generation)
            };
            #[cfg(feature = "gpu-comp-test")]
            let replying = monotonic_millis();
            let result = ipc_reply_result(reply);
            #[cfg(feature = "gpu-comp-test")]
            if msg.label == QUERY && msg.words[3] == 1 {
                sunlight_gpu_comp::failure(format_args!(
                    "[05H] QUERY key={}/{} rx={} reply={} result={result:?} active={}\n",
                    msg.words[1],
                    msg.words[2],
                    received,
                    replying,
                    service.active()
                ));
            }
            #[cfg(feature = "gpu-comp-test")]
            if matches!(msg.label, ACQUIRE | DESTROY) && samples < 1024 {
                let done = monotonic_millis();
                if msg.label == DESTROY
                    || msg.words[3] == 1
                    || result.is_err()
                    || reply.label == ERROR
                    || done.saturating_sub(draw.2) >= 400
                {
                    samples += 1;
                    sunlight_gpu_comp::failure(format_args!(
                        "[COMP05A] client={}/{} op={} key={}/{}/{} rx={} reply={} end={} result={:?} slots={:?} draw={:?}\n",
                        msg.badge, generation, msg.label, msg.words[1], msg.words[2],
                        msg.words[3], received, replying, done, result, service.occupancy(), draw
                    ));
                }
            }
            if let Err(status) = result {
                if generation != 0 && matches!(msg.label, RENDER | ACQUIRE) {
                    let op = if msg.label == RENDER {
                        "RENDER"
                    } else {
                        "ACQUIRE"
                    };
                    sunlight_gpu_comp::failure(format_args!(
                        "[GPU-COMP] reply failed op={op} epoch={} handle={} seq={} status={status:?}\n",
                        msg.words[1], msg.words[2], msg.words[3]
                    ));
                }
            }
            let sent = result.is_ok();
            if sent && reply.label == REPLY && msg.label == RENDER {
                #[cfg(feature = "gpu-comp-test")]
                if msg.words[3] % 4 == 0 {
                    profile = Some(LoopSample {
                        epoch: msg.words[1],
                        handle: msg.words[2],
                        seq: msg.words[3],
                        ..LoopSample::default()
                    });
                }
                #[cfg(feature = "gpu-comp-test")]
                let start = monotonic_millis();
                service.start(reply.words[2]);
                #[cfg(feature = "gpu-comp-test")]
                {
                    draw = (msg.words[2], msg.words[3], start, monotonic_millis());
                    if !service.active() {
                        profile = None;
                    }
                }
                #[cfg(feature = "gpu-comp-test")]
                if msg.words[3] == u64::MAX {
                    debug_log("[GPU-COMP] test exit with outstanding resize draw");
                    ProcessExit::exit(1);
                }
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

#[cfg(feature = "gpu-comp-test")]
#[derive(Default)]
struct LoopSample {
    epoch: u64,
    handle: u64,
    seq: u64,
    turns: u32,
    checks: usize,
    timed: u32,
    empty_timed: u32,
    timed_cycles: u64,
    advance: u64,
    receive: u64,
    peak_receive: u64,
}

#[cfg(feature = "gpu-comp-test")]
impl LoopSample {
    fn report(self) {
        sunlight_gpu_comp::failure(format_args!(
            "[05I-LOOP] key={}/{}/{} turns={} checks={} timed={} empty={} timed_cycles={} advance={} receive={} peak_receive={}\n",
            self.epoch, self.handle, self.seq, self.turns, self.checks, self.timed, self.empty_timed,
            self.timed_cycles, self.advance, self.receive, self.peak_receive
        ));
    }
}

#[cfg(feature = "gpu-comp-test")]
#[inline]
fn frame_clock() -> u64 {
    unsafe {
        core::arch::asm!("lfence", options(nostack, preserves_flags));
        core::arch::x86_64::_rdtsc()
    }
}
