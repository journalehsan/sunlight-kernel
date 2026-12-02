//! Restartable source acquisition shared by native spawn and native/Linux exec.
use super::{sched, SyscallFrame};
use crate::capability::CAP_BROKER;
use crate::ipc::vfs_registration::executable::{self, Source};
use alloc::{string::String, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering};
use sunlight_ipc::vfs_rpc::lifecycle::Caller;

static PENDING: spin::Mutex<Option<(Caller, bool, Source)>> = spin::Mutex::new(None);
// User PIDs start at 1, leaving 0 for an empty slot. The scheduler guard
// serializes publication and retirement with the owner's next syscall entry.
// The relaxed hint only filters callers; the slot validates the full identity.
static PENDING_PID: AtomicU64 = AtomicU64::new(0);

pub(crate) fn retire(caller: Caller) -> bool {
    let mut pending = PENDING.lock();
    if pending
        .as_ref()
        .is_some_and(|(owner, _, _)| *owner == caller)
    {
        PENDING_PID.store(0, Ordering::Relaxed);
        pending.take();
        return true;
    }
    false
}

pub(super) fn abandon_if_different_syscall(number: u64, pid: usize, cpu: usize) {
    if pid == 0 || PENDING_PID.load(Ordering::Relaxed) != pid as u64 {
        return;
    }
    if PENDING.lock().as_ref().is_none_or(|(owner, spawn, _)| {
        owner.pid != pid as u64 || number == if *spawn { 39 } else { 31 }
    }) {
        return;
    }
    let sched = sched::SCHEDULER.lock();
    let index = sched.current_process_index_on(cpu).unwrap_or(0);
    let caller = crate::ipc::vfs_process_identity(&sched.processes[index]);
    if retire(caller) {
        executable::settle(caller);
    }
}

pub(super) struct Acquisition {
    caller: Caller,
    spawn: bool,
    parked: bool,
    authority: Option<executable::Authority>,
    buffer_slot: Option<executable::BufferSlot>,
    pub(super) interpreter: Option<crate::process::elf_loader::MuslInterpreter>,
}

impl Acquisition {
    pub(super) fn new(spawn: bool) -> Self {
        Self {
            caller: sched::with_scheduler(|s| {
                crate::ipc::vfs_process_identity(s.current_process())
            }),
            spawn,
            parked: false,
            authority: None,
            buffer_slot: None,
            interpreter: None,
        }
    }

    pub(super) fn step(&mut self, path: &str) -> Option<Result<Option<Vec<u8>>, ()>> {
        let mut sched = sched::SCHEDULER.lock();
        let process = sched.current_process();
        let shared = sched.current_shared_process();
        let route = if cfg!(feature = "vfs_c2j3a_candidate")
            && (process.vfs_file_routed || shared.vfs_file_routed)
        {
            Some(alloc::borrow::Cow::Borrowed(path))
        } else {
            executable::route(path, &shared.cwd, shared.vfs_downloads_cwd)
        };
        let mut pending = PENDING.lock();
        let replay = pending
            .as_ref()
            .is_some_and(|(caller, _, _)| *caller == self.caller);
        if !replay && route.is_none() {
            return None;
        }
        let Some(path) = route else {
            return Some(Err(()));
        };
        if (!path.starts_with('/') && process.pid != shared.pid)
            || process.vfs_root_rebased
            || shared.vfs_root_rebased
            || process.is_exiting()
            || process.foreground.cancel != 0
        {
            return Some(Err(()));
        }
        if replay && process.state == crate::process::ProcessState::Ready {
            return Some(Ok(None));
        }
        if !replay && pending.is_some() {
            return Some(Err(()));
        }
        let caps = CAP_BROKER.lock();
        let pid = sched.current_pid();
        let Some(authority) = executable::admission(pid, &sched, &caps) else {
            return Some(Err(()));
        };
        let mut source = if replay {
            let (_, spawn, source) = pending.as_ref().unwrap();
            if *spawn != self.spawn || source.launch_path() != path || source.authority != authority {
                return Some(Err(()));
            }
            pending.take().unwrap().2
        } else {
            Source::new(String::from(path), authority)
        };
        let result = loop {
            let result = source.step(|operation, descriptor| {
                crate::ipc::vfs_file_call(
                    pid,
                    operation,
                    descriptor,
                    &mut sched,
                    &caps,
                    |_, token, _| Ok(token),
                )
            });
            let Ok(Some(bytes)) = result else {
                break result;
            };
            if let Some((launch_path, application)) = source.application.take() {
                let Some(interpreter) =
                    crate::process::elf_loader::MuslInterpreter::authenticate(bytes, launch_path)
                else {
                    crate::serial_println!("[MUSL] interpreter identity rejected path={}", source.path);
                    break Err(executable::Error::Protocol);
                };
                crate::serial_println!("[MUSL] authenticated interpreter path={}", source.path);
                self.interpreter = Some(interpreter);
                break Ok(Some(application));
            }
            if self.spawn {
                if let Some(interpreter_path) =
                    crate::process::elf_loader::musl_interpreter_path(&bytes, &source.path)
                {
                    // VFS consumes the app CLOSE before the next OPEN. The launch
                    // keeps its caller receipt, snapshot and buffer reservation.
                    executable::settle(self.caller);
                    source.select_interpreter(interpreter_path, bytes);
                    continue;
                }
            }
            break Ok(Some(bytes));
        };
        if matches!(result, Ok(None)) {
            *pending = Some((self.caller, self.spawn, source));
            if !replay {
                PENDING_PID.store(self.caller.pid, Ordering::Relaxed);
            }
            sched.account_and_apply_churn_penalty();
            let tick = sched.global_tick;
            if let Some(idx) = sched.current_process_index() {
                sched.processes[idx].block_start_tick = tick;
                sched.remove_from_ready_queues(idx);
            }
        } else {
            if replay {
                PENDING_PID.store(0, Ordering::Relaxed);
            }
            executable::settle(self.caller);
            self.authority = Some(authority);
            if matches!(result, Ok(Some(_))) {
                self.buffer_slot = source.buffer_slot.take();
            }
        }
        Some(result.map_err(|error| {
            crate::serial_println!("[EXEC] authenticated acquisition error={:?}", error);
        }))
    }

    pub(super) fn park(&mut self, frame: &mut SyscallFrame) -> u64 {
        self.parked = true;
        super::park_ordinary_spawn(frame)
    }

    pub(super) fn release_loaded_input(&mut self) {
        self.interpreter = None;
        self.buffer_slot = None;
    }

    pub(super) fn live(&self, sched: &sched::Scheduler) -> bool {
        self.authority.is_none_or(|authority| {
            let process = sched.current_process();
            !process.is_exiting()
                && process.foreground.cancel == 0
                && !process.vfs_root_rebased
                && !sched.current_shared_process().vfs_root_rebased
                && executable::admission(sched.current_pid(), sched, &CAP_BROKER.lock())
                    == Some(authority)
        })
    }
}

impl Drop for Acquisition {
    fn drop(&mut self) {
        if !self.parked
            && PENDING
                .lock()
                .as_ref()
                .is_some_and(|(owner, _, _)| *owner == self.caller)
        {
            let _sched = sched::SCHEDULER.lock();
            if retire(self.caller) {
                executable::settle(self.caller);
            }
        }
    }
}
