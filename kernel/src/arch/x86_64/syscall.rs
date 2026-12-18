#[path = "syscall_procfs.rs"]
mod procfs;
use crate::arch::x86_64::interrupts::now_ns;
use core::arch::naked_asm;
use sunlight_net as sunlight_ipc;
use x86_64::structures::paging::{Page, PageTableFlags, PhysFrame, Size4KiB};
use x86_64::{PhysAddr, VirtAddr};

/// Syscall numbers for SunlightOS
#[repr(u64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SunlightSyscall {
    IpcCall = 1,
    IpcReply = 2,
    IpcReplyWait = 3,
    IpcRecv = 4,
    IpcNotifySend = 5,
    IpcNotifyWait = 6,
    IpcCancel = 7,
    IpcSetDeadline = 8,
    EndpointCreate = 10,
    EndpointBind = 11,
    ProcessExit = 20,
    ProcessYield = 21,
    ThreadSpawn = 22,
    NativeFutex = 155,
    NativeThreadReaped = 156,
    NativeSignal = 174,
    NativeSocket = 175,
    NativeTerminal = 176,
    /// Read-only calling native group/task identity; rdi selects pid/ppid/tid.
    NativeProcessIdentity = 178,
    /// Canonical path: rdi input, rsi output, rdx capacity incl NUL; r10 bit0 requires searchable directory.
    ResolvePath = 179,
    NativeExitGroup = 157,
    NativeStdThreadSpawn = 158,
    NativePoll = 159,
    /// TTY mux (foreground input routing). tty_server pushes keyboard bytes
    /// into a tab's kernel stdin ring; the foreground app reads them via fd0.
    /// rdi=tab, rsi=buf, rdx=len. Returns bytes accepted.
    TtyStdinPush = 23,
    /// tty_server drains a tab's kernel stdout ring (written by the app's fd1)
    /// to render. rdi=tab, rsi=buf, rdx=len. Returns bytes pulled.
    TtyStdoutPull = 24,
    /// Non-reaping liveness probe used by tty_server to detect when the
    /// foreground app exits. rdi=pid. Returns 1 if alive, 0 otherwise.
    ProcessIsAlive = 25,
    TtyPublishWinsize = 104,
    TtyAttachProcess = 105,
    TtyGetWinsize = 106,

    // Process management (Phase 4)
    Fork = 30,
    Exec = 31,
    Waitpid = 32,
    Getpid = 33,
    Getppid = 34,
    Getuid = 35,
    Getgid = 36,
    Setuid = 37,
    Setgid = 38,
    /// posix_spawn-style: create a new child process from an ELF path
    /// (Phase 6.5 Step 3). rdi=path, rsi=argv, rdx=fd to install as the
    /// child's stdout (u64::MAX for none).
    Spawn = 39,

    // File descriptor management
    Open = 40,
    Close = 41,
    Read = 42,
    Write = 43,
    Lseek = 44,
    Dup = 45,
    Dup2 = 46,
    Pipe = 47,
    Fstat = 48,
    Fcntl = 49,

    // Memory management (Phase 4.1)
    Mmap = 50,
    Munmap = 51,
    Mprotect = 52,
    Mremap = 53,

    // Kernel-VFS path syscalls (Phase 6.5 Step 3)
    ReadDir = 60,
    StatPath = 61,
    Mkdir = 62,
    Unlink = 65,
    Rename = 66,
    Chmod = 67,
    Chown = 68,
    /// Create a private, mode-at-create, exclusive staging file under the
    /// privileged secret directory.
    SecretCreate = 69,

    // Signal handling (Phase 4.3)
    Sigaction = 70,
    Sigprocmask = 71,
    Kill = 72,
    Pause = 73,
    Sigreturn = 74,
    /// Atomically publish a validated private staging file.
    SecretPublish = 75,
    /// Remove an exact secret-storage staging file after a failed operation.
    SecretRemoveTemp = 76,

    // Power management (Phase 5.11)
    PowerCtl = 80,
    SetNice = 83,
    GetNice = 84,
    /// One conditioned secure entropy word. Callers must first check
    /// `SecureEntropyReady`; no timing-derived fallback exists.
    GetEntropy = 87,
    /// Returns 1 only after the approved-source collector is ready.
    SecureEntropyReady = 89,
    /// UAC-only: mint a short-lived authenticated-session spawn grant.
    MintAuthSessionGrant = 102,
    /// Session-manager-only: consume a UAC grant bound to the login caller PID.
    SessionAuthConsume = 138,
    /// Session-manager-only validation of trusted login/session callers.
    ValidateSessionCaller = 139,
    /// Session-manager-only credentials + generation lookup for a live process PID.
    SessionGetCredentials = 140,
    MintAccountGrant = 151,
    ConsumeAccountGrant = 152,
    /// Current process generation (address-space identity generation).
    GetProcessGeneration = 141,
    WiseOwlDelegateCaller = 142,
    WiseOwlValidateDelegatedCaller = 143,
    WiseOwlSetActiveSession = 144,
    WiseOwlConsumeSessionProof = 145,
    WiseOwlValidateLifecycleSource = 146,
    ClockGetTime = 88,
    /// Administrative UTC wall-clock step (gated to `timed`). Does not move
    /// monotonic time. rdi = new Unix UTC seconds.
    SetTimeUtc = 97,
    NetInfo = 96,

    // Shared memory grant (Bite 4)
    ShmAlloc = 92,
    ShmMap = 93,
    ShmFree = 94,
    MapTelemetry = 95,
    GrantCapability = 100,
    SetFsBase = 101,

    // Keyboard driver (Ring 3 migration)
    KbdRegister = 110,
    KbdUnregister = 111,
    KbdPopScancode = 112,
    KbdGetStats = 113,

    // Mouse driver (Ring 3)
    MouseRegister = 114,
    MousePopByte = 115,
    MouseInit = 116,
    MousePortRead = 117,

    // GUI / Display (Phase 3+): allow the compositor to map the Limine physical framebuffer
    MapFramebuffer = 118,

    // VirtIO GPU proxy syscalls (Phase VirtIO-GPU). Only display_server (by process name) can call.
    /// Returns (width u32, height u32) from cached GET_DISPLAY_INFO, packed in rax and frame.r8.
    GpuGetInfo = 119,
    /// Walk back_buffer VA → phys pages and send RESOURCE_ATTACH_BACKING for the scanout resource.
    /// rdi = user VA of back_buffer start, rsi = number of 4KiB pages.
    GpuAttachBacking = 120,
    /// Send SET_SCANOUT to wire resource 1 to scanout 0.
    GpuSetScanout = 121,
    /// TRANSFER_TO_HOST_2D + RESOURCE_FLUSH for a dirty rect.
    /// rdi = x | (y << 32), rsi = w | (h << 32).
    GpuFlush = 122,
    /// Upload cursor pixels and issue UPDATE_CURSOR.
    /// rdi = user VA of 64×64 BGRA pixels, rsi = num_pixels (≤4096),
    /// rdx = hot_x | (hot_y << 32).
    GpuUpdateCursor = 123,
    /// MOVE_CURSOR to new position. rdi = x | (y << 32).
    GpuMoveCursor = 124,

    /// VMware SVGA II: return ready geometry when the kernel driver is Active.
    /// On success: rax=1, r8=width|(height<<32), r9=pitch|(bpp<<32),
    /// r10=flags (bit0=boot_fb_in_vram).
    SvgaGetInfo = 127,
    /// VMware SVGA II: SVGA_CMD_UPDATE for a damage rect.
    /// rdi = x | (y << 32), rsi = w | (h << 32).
    SvgaUpdate = 128,
    /// VMware SVGA II: apply VM resolution policy / modeset.
    /// rdi = host_w | (host_h << 32). Returns 1 changed, 2 unchanged, 0 fail.
    SvgaSetMode = 129,

    // Ring-3 device grants. These calls are restricted to the owning driver.
    XhciInfo = 130,
    MapMmio = 131,
    DmaAlloc = 132,
    HdaInfo = 147,
    Es1371Info = 161,
    IoPortRead = 162,
    IoPortWrite = 163,
    StorageCtl = 168,
    ReadDirFrom = 148,
    RenameNoReplace = 149,
    FileReserve = 150,
    /// Stable-media barrier for an open VFS file.
    FileSync = 153,
    /// Stable-media barrier for a VFS directory and its namespace entries.
    DirSync = 154,

    DebugLog = 99,
}

/// Setup SYSCALL/SYSRET MSRs once at boot.
/// SAFETY: Must be called exactly once before any user-space code runs.
pub unsafe fn setup_syscall_msrs(handler: VirtAddr) {
    let star_val: u64 = (0x001Bu64 << 48) | (0x0008u64 << 32);
    // SAFETY: MSRs are safe to write during early boot.
    unsafe {
        // Enable SYSCALL/SYSRET (EFER.SCE = bit 0).
        let efer = x86_64::registers::model_specific::Msr::new(0xC0000080).read();
        x86_64::registers::model_specific::Msr::new(0xC0000080).write(efer | 1);

        x86_64::registers::model_specific::Msr::new(0xC0000081).write(star_val);
        x86_64::registers::model_specific::Msr::new(0xC0000082).write(handler.as_u64());
        // Mask IF, TF, DF, NT and AC before the first instruction. Saved R11
        // retains the user flags. In particular, no single-step trap can use
        // the untrusted pre-pivot RSP, and Rust always sees DF=0.
        x86_64::registers::model_specific::Msr::new(0xC0000084).write(0x44700);
        super::syscall_stack::init();
    }
    crate::serial_println!("[SYSCALL] LSTAR = {:#x}", handler.as_u64());
}

/// Raw syscall entry point (naked).
/// Saves all GPRs, calls dispatch, restores, sysretq.
#[unsafe(naked)]
pub unsafe extern "C" fn syscall_entry() {
    naked_asm!(
        // FMASK has already disabled IRQs/TF/DF. No push/call or user
        // memory access until RSP names this dispatched task's kernel stack.
        // NMI uses a dedicated IST and never touches this short-lived scratch.
        "swapgs",
        "mov gs:[8], rsp",
        "cmp qword ptr gs:[0], 0",
        "je 3f",
        "mov rsp, gs:[0]",
        // Leave init_context's top 160 bytes untouched during exec commit.
        "sub rsp, 256",
        "and rsp, -16",
        "push qword ptr gs:[8]",
        "swapgs",
        // All continuation state is private to this thread from here on.
        // Keep the established 120-byte register ABI unchanged.
        "push r15",
        "push r14",
        "push r13",
        "push r12",
        "push r11",
        "push r10",
        "push r9",
        "push r8",
        "push rbp",
        "push rdi",
        "push rsi",
        "push rdx",
        "push rcx",
        "push rbx",
        "push rax",
        // Pass pointer to saved frame as first argument
        "mov rdi, rsp",
        "mov rsi, [rsp + 120]", // Original user RSP for rt_sigreturn.
        // Keep the frame in a callee-saved register and align the Rust call.
        "mov rbx, rsp",
        "and rsp, -16",
        "call syscall_dispatch",
        "mov rsp, rbx",
        // rax now holds the return value. Store it into the rax slot on stack.
        "mov [rsp], rax",
        // Restore all GPRs
        "pop rax",
        "pop rbx",
        "pop rcx",
        "pop rdx",
        "pop rsi",
        "pop rdi",
        "pop rbp",
        "pop r8",
        "pop r9",
        "pop r10",
        "pop r11",
        "pop r12",
        "pop r13",
        "pop r14",
        "pop r15",
        // Ensure IF is set in R11 so user space returns with interrupts enabled.
        "or r11, 0x200",
        // Last trusted-stack access. NMI uses IST even in this return window.
        "pop rsp",
        "sysretq",
        // An unarmed entry is a kernel invariant failure. Stop without
        // raising an exception on the still-untrusted RSP. NMI remains on IST.
        "3:",
        "cli",
        "hlt",
        "jmp 3b",
    );
}

/// Saved register frame layout (matches push order in syscall_entry).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct SyscallRegs {
    pub rax: u64,
    pub rbx: u64,
    pub rcx: u64,
    pub rdx: u64,
    pub rsi: u64,
    pub rdi: u64,
    pub rbp: u64,
    pub r8: u64,
    pub r9: u64,
    pub r10: u64,
    pub r11: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
}

pub type SyscallFrame = SyscallRegs;

enum SignalPostAction {
    Exit(i32),
}

/// Deliver pending signals before returning to user space.
///
/// SIGKILL is uncatchable. Default-disposition fatal signals terminate.
/// Success of `kill(2)` means the request was accepted (queued or force-applied),
/// not that userspace has already observed death for catchable signals.
fn deliver_pending_signals(
    process: &mut crate::process::Process,
    dispositions: &[crate::process::signal::SigAction; 32],
) -> Option<SignalPostAction> {
    use crate::process::signal::{SigHandler, Signal};

    if let Some(code) = process.foreground.forced_exit.take() {
        return Some(SignalPostAction::Exit(code));
    }

    // Forced kill first — never blocked, never ignorable.
    if process.signal_state.is_pending(Signal::SIGKILL) {
        process.signal_state.clear_pending(Signal::SIGKILL);
        crate::serial_println!("[SIG] 9 delivered: forced termination");
        return Some(SignalPostAction::Exit(Signal::SIGKILL.default_exit_code()));
    }

    // Include TTY hangup at syscall return: a woken blocking writer may park
    // again before a timer tick can observe a Running task with pending HUP.
    for sig_num in [2u32, 15, 1, 17, 6] {
        let Some(sig) = Signal::try_from_u32(sig_num) else {
            continue;
        };
        if !process.signal_state.is_pending(sig) || process.signal_state.is_blocked(sig) {
            continue;
        }
        let action = dispositions[(sig.as_u32() - 1) as usize];
        if sig == Signal::SIGABRT && matches!(action.handler, SigHandler::UserHandler(_)) {
            continue;
        }
        process.signal_state.clear_pending(sig);
        match action.handler {
            SigHandler::Ignore => {
                crate::serial_println!("[SIG] {} ignored", sig_num);
            }
            SigHandler::Default => {
                if sig.default_terminates() {
                    crate::serial_println!("[SIG] {} delivered: terminating process", sig_num);
                    return Some(SignalPostAction::Exit(sig.default_exit_code()));
                }
                crate::serial_println!("[SIG] {} default action (non-fatal)", sig_num);
            }
            SigHandler::UserHandler(_handler_addr) => {
                // Would need to setup signal frame on user stack
                crate::serial_println!(
                    "[SIG] {} would call user handler at {:#x}",
                    sig_num,
                    _handler_addr
                );
                // TODO: Setup signal frame and jump to handler
            }
        }
    }

    None
}

fn send_signal(pid: usize, signal: crate::process::signal::Signal) -> Result<(), ()> {
    send_signal_generation(pid, signal, None, false)
}

fn send_signal_generation(
    pid: usize,
    signal: crate::process::signal::Signal,
    generation: Option<u64>,
    linux_thread_caught: bool,
) -> Result<(), ()> {
    use crate::process::signal::Signal;

    #[cfg(feature = "native_session_h4_test")]
    crate::capability::session_h4::signal_attempt(pid, signal as u64, generation);
    #[cfg(not(all(debug_assertions, feature = "fastlane_doorbell_test")))]
    let mut sched = crate::sched::SCHEDULER.lock();
    #[cfg(all(debug_assertions, feature = "fastlane_lifecycle_trace"))]
    let (mut sched, lifecycle_signal_actor) = crate::capability::channel_race::acquire(
        if matches!(signal, Signal::SIGKILL) {
            21
        } else {
            0
        },
        pid as u64,
    );
    #[cfg(all(debug_assertions, feature = "fastlane_lifecycle_trace"))]
    let bell_signal_actor = 0;
    #[cfg(all(
        debug_assertions,
        feature = "fastlane_doorbell_test",
        not(feature = "fastlane_lifecycle_trace")
    ))]
    let (mut sched, bell_signal_actor) = crate::capability::bell_race::acquire(
        if matches!(signal, Signal::SIGCONT) {
            98
        } else {
            0
        },
        pid as u64,
    );
    let Some(idx) = sched.process_index_by_pid(pid) else {
        return Err(());
    };

    #[cfg(all(debug_assertions, feature = "fastlane_lifecycle_trace"))]
    if lifecycle_signal_actor != 0 {
        crate::capability::lifecycle_trace::retirement_contender(
            &sched.processes[idx],
            crate::capability::lifecycle_trace::RETIREMENT_CONTENDER_ACQUIRED,
        );
    }
    let retained_group_kill = matches!(signal, Signal::SIGKILL)
        && sched.processes[idx].native_group_owner()
        && sched.processes[idx].native_group_exit.is_none()
        && sched.processes[idx].state == ProcessState::Finished;
    if !retained_group_kill
        && matches!(
            sched.processes[idx].state,
            crate::process::ProcessState::Finished | crate::process::ProcessState::Reaped
        )
    {
        #[cfg(all(debug_assertions, feature = "fastlane_lifecycle_trace"))]
        if lifecycle_signal_actor != 0 {
            crate::capability::lifecycle_trace::retirement_contender(
                &sched.processes[idx],
                crate::capability::lifecycle_trace::RETIREMENT_CONTENDER_REJECTED,
            );
            crate::capability::channel_race::finished(lifecycle_signal_actor, 1);
        }
        return Err(());
    }

    let sender = sched.current_process_index().ok_or(())?;
    if sched.processes[sender].trusted_service_manager
        && !sched.active_manager(&sched.processes[sender])
    {
        return Err(());
    }

    if let Some(generation) = generation {
        if !sched.active_manager(&sched.processes[sender])
            || sched.processes[idx].address_space.identity().generation != generation
        {
            return Err(());
        }
    }
    let trusted = (generation.is_some() && sched.active_manager(&sched.processes[sender]))
        || sched.processes[sender].trusted_pty_service
        || sched.processes[sender].trusted_tty_session_service
        || sched.processes[sender].trusted_session_service
        || sched.processes[sender].trusted_display_service;
    if !trusted && !sched.can_signal_foreground(sender, idx) {
        return Err(());
    }
    #[cfg(feature = "native_session_h4_test")]
    if sched.active_manager(&sched.processes[sender]) {
        crate::capability::session_h4::signal_authorized(
            &sched.processes[sender],
            &sched.processes[idx],
            signal as u64,
        );
    }

    // Self-SIGKILL: exit on this core immediately (never returns).
    let current_idx = sched.current_process_index().unwrap_or(usize::MAX);
    if idx == current_idx && matches!(signal, Signal::SIGKILL) {
        drop(sched);
        process_exit(signal.default_exit_code());
    }

    // Forced kill: mark Finished even if the task is live on another core.
    // terminate_process_by_pid is idempotent and IPIs the owner core when needed.
    if matches!(signal, Signal::SIGKILL) {
        #[cfg(feature = "production_grant_test")]
        crate::capability::production_gate::before_race_exit(&sched, idx);
        if !sched.terminate_process_by_pid(pid, signal.default_exit_code(), "signal(SIGKILL)") {
            return Err(());
        }
        return Ok(());
    }

    if linux_thread_caught {
        let from = &sched.processes[sender];
        let to = &sched.processes[idx];
        let group = from.linux_tgid.unwrap_or(from.pid);
        if !from.is_linux_compat() || !to.is_linux_compat()
            || group != to.linux_tgid.unwrap_or(to.pid)
            || from.address_space.identity() != to.address_space.identity()
        {
            return Err(());
        }
        let uid = from.uid;
        let owner = sched.shared_process_index(idx);
        let state = &sched.processes[owner].signal_state;
        let slot = super::linux_signal::slot(signal).ok_or(())?;
        let action = state.get_handler(signal);
        match action.handler {
            crate::process::signal::SigHandler::Ignore => return Ok(()),
            crate::process::signal::SigHandler::UserHandler(_) => {
                if !super::linux_signal::supported_action(action.flags, state.linux_restorers[slot]) {
                    return Err(());
                }
                let target = &mut sched.processes[idx];
                target.linux_signal.queue(slot, group as u32, uid);
                let wake = target.linux_signal.wait.is_some() && !target.signal_state.is_blocked(signal);
                if option_env!("SUNLIGHT_BTOP06_WAIT_TRACE") == Some("1") {
                    crate::serial_println!(
                        "[PSELECT] enqueue tid={} sender={} cpu={} state={:?} registered={} wake={}",
                        pid, sched.processes[sender].pid, sched::current_cpu_id(),
                        sched.processes[idx].state, sched.processes[idx].linux_signal.wait.is_some(), wake,
                    );
                }
                if wake {
                    sched.wake_for_signal(pid);
                }
                return Ok(());
            }
            _ if idx != sender => return Err(()),
            _ => {}
        }
    }

    // Catchable / cooperative signals: queue and wake blocked tasks so they
    // re-enter a syscall (or timer tick) where Default disposition is applied.
    sched.processes[idx].signal_state.deliver_signal(signal);
    #[cfg(feature = "native_session_race_test")]
    if sched.processes[idx].trusted_auth_broker && sched.active_manager(&sched.processes[sender]) {
        crate::serial_println!("[SESSION-E3] seq={} checkpoint=n4-manager-signal issuer={} issuer_inc={} issuer_vm={} manager={} manager_inc={} manager_vm={} signal={} cpu={}", crate::capability::session_race::sequence(), sched.processes[idx].pid, sched.processes[idx].foreground.incarnation, sched.processes[idx].address_space.identity().generation, sched.processes[sender].pid, sched.processes[sender].foreground.incarnation, sched.processes[sender].address_space.identity().generation, signal as u64, crate::sched::current_cpu_id());
    }
    sched.wake_for_signal(pid);
    // If the target is running, ensure a timer preemption notices fatal
    // Default disposition without waiting for the next voluntary syscall.
    if let Some(cpu) = sched.live_owner_core(idx) {
        crate::sched::request_reschedule_on(cpu);
    }
    #[cfg(all(debug_assertions, feature = "fastlane_doorbell_test"))]
    crate::capability::bell_race::finished(bell_signal_actor, 0);
    Ok(())
}

/// Syscall dispatch — called from assembly with pointer to saved frame.
/// Returns the value to put in RAX.
/// SAFETY: `frame` must point to a valid SyscallFrame on the stack.
#[no_mangle]
pub extern "C" fn syscall_dispatch(frame: &mut SyscallFrame, user_rsp: u64) -> u64 {
    #[cfg(feature = "ipc_performance_trace")]
    let trace_entry = (frame.rax == 1 && crate::ipc::performance::selected(frame.rdi, frame.r8))
        .then(crate::ipc::performance::stamp);
    // TSS and entry top are installed together by the scheduler after
    // validating the Box allocation. IRQs remain masked; no scheduler lock is
    // needed to validate this local frame against the selected stack.
    let (entry_cpu, top) = super::smp::current_cpu_tss_rsp0();
    assert_eq!(frame as *mut SyscallFrame as u64, ((top - 256) & !15) - 128);
    // SYSRET faults at CPL0 for a noncanonical RCX. Reject it while still
    // on the trusted stack. RSP itself is opaque and is never dereferenced.
    if frame.rcx >= 0x0000_8000_0000_0000 {
        process_exit(139);
    }
    #[cfg(all(debug_assertions, feature = "fastlane_shared_ring_test"))]
    crate::capability::channel_shared_ring::syscall(frame.rax, frame.rdi);
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::syscall_enter(frame.rax, frame.rdi, frame.rsi);
    // Isolated fixture control transport, including Linux-personality actors.
    // Production never compiles this bypass; futex 202 still uses translation.
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    if frame.rax == 99 {
        return debug_log(frame.rdi, frame.rsi);
    }
    let mut num = frame.rax;
    let original_linux_num = num;
    let entry_ip = frame.rcx;
    let original_args = [
        frame.rdi, frame.rsi, frame.rdx, frame.r10, frame.r8, frame.r9,
    ];
    let mut linux_compat = false;

    if option_env!("SUNLIGHT_INJECT_PHASE") == Some("yazi-phase1") && num == 45 {
        use core::sync::atomic::{AtomicUsize, Ordering};
        static RECV_TRACE_COUNT: AtomicUsize = AtomicUsize::new(0);
        if RECV_TRACE_COUNT.fetch_add(1, Ordering::Relaxed) < 24 {
            let s = crate::sched::SCHEDULER.lock();
            let fd = frame.rdi as i32;
            if let Some(entry) = s.current_shared_process().fd_table.get(fd) {
                let ring = if entry.handle.is_socket() {
                    crate::process::pipe::socket_stream(
                        entry.handle.socket_index(),
                        entry.handle.socket_endpoint(),
                    )
                    .map(|(read, _)| read)
                } else if entry.handle.is_pipe() {
                    Some(entry.handle.pipe_index())
                } else {
                    None
                };
                if let Some(ring) = ring {
                    crate::serial_println!(
                    "[HELIOS-FD-TRACE] recvfrom fd={} socket={} nonblock={} ring={} queued/readers/writers={:?}",
                    fd, entry.handle.is_socket(),
                    s.current_shared_process().fd_table.status_flags(fd).unwrap_or(0) & 0x800 != 0,
                    ring, crate::process::pipe::pipe_state(ring)
                );
                }
            }
        }
    }

    // The Phase 1 compatibility gate captures only the first few observed
    // runtime calls. Keep normal boots and other Linux processes quiet.
    if option_env!("SUNLIGHT_INJECT_PHASE") == Some("yazi-phase1")
        && matches!(num, 9 | 28 | 56 | 204 | 290)
    {
        use core::sync::atomic::{AtomicUsize, Ordering};
        static TRACE_COUNT: AtomicUsize = AtomicUsize::new(0);
        if TRACE_COUNT.fetch_add(1, Ordering::Relaxed) < 64 {
            crate::serial_println!(
                "[HELIOS-ABI-TRACE] syscall={} args={:#x},{:#x},{:#x},{:#x},{:#x},{:#x}",
                num,
                frame.rdi,
                frame.rsi,
                frame.rdx,
                frame.r10,
                frame.r8,
                frame.r9
            );
        }
    }

    // Phase 4.5: Check if this is a Linux-compat process and translate syscall
    let (denied, identity, _entry_pid) = sched::with_scheduler(|sched| {
        let current = sched.current_process_index_on(entry_cpu);
        let index = current.unwrap_or(0);
        let process = &sched.processes[index];
        let diagnostic_manager = process.trusted_service_manager && !sched.active_manager(process);
        linux_compat = process.is_linux_compat();
        #[cfg(all(debug_assertions, feature = "fastlane_measurement_test"))]
        sched.processes[index].measurement.syscall(frame.rax, frame.rdi);
        // Native IPC/shared-memory bridge for std userspace engines. A tag
        // selects the native register ABI and bypasses Linux errno conversion;
        // capabilities and existing per-syscall permissions still apply.
        if linux_compat && num & ::sunlight_ipc::NATIVE_SYSCALL_TAG != 0 {
            let native = num & !::sunlight_ipc::NATIVE_SYSCALL_TAG;
            let capture_control =
                cfg!(all(debug_assertions, feature = "helios_wayland_test")) && native == 0x574c;
            let fat_mapping_checkpoint =
                cfg!(all(debug_assertions, feature = "vfs_c1e12_test")) && native == 0xf1c7;
            let shell_pointer_trace = native == ::sunlight_ipc::input_diag::SYSCALL
                && frame.rdi == ::sunlight_ipc::input_diag::EMIT
                && process.service_identity == ::sunlight_ipc::service_identity::VORTEX_SHELL;
            num = if capture_control || fat_mapping_checkpoint || shell_pointer_trace
                || matches!(native, 1..=8 | 10..=18 | 21 | 25 | 32 | 33 | 39 | 72 | 86 | 92..=94 | 99)
            {
                native
            } else {
                u64::MAX
            };
            linux_compat = false;
        }
        if linux_compat {
            // Translate Linux syscall number to SunlightOS number
            let linux_num = num as u64;
            match sunlight_compat_linux::translate_syscall(linux_num) {
                native_num if native_num >= 0 => {
                    num = native_num as u64;
                    #[cfg(feature = "vfs_c1e2_test")]
                    if (sched.processes[index].vfs_stat_routed
                        || sched.processes[sched.shared_process_index(index)].vfs_stat_routed)
                        && matches!(linux_num, 82 | 87)
                    {
                        num = if linux_num == 82 { 1066 } else { 1067 };
                    }
                }
                -2 => {
                    if linux_num == 12 {
                        num = 1000; // Internal code for sys_brk
                    }
                }
                -3 => {
                    if linux_num == 158 {
                        num = 1001; // Internal code for sys_arch_prctl
                    }
                }
                -4 => {
                    if linux_num == 218 {
                        num = 1002; // Internal code for Linux set_tid_address
                    }
                }
                -5 => {
                    if linux_num == 273 {
                        num = 1003; // Internal code for Linux set_robust_list
                    }
                }
                -6 => {
                    if linux_num == 334 {
                        num = 1004; // Internal code for Linux rseq
                    }
                }
                -7 => {
                    if linux_num == 7 {
                        num = 1006; // Internal code for Linux poll
                    } else if linux_num == sunlight_compat_linux::abi::SYS_PPOLL {
                        num = 1047; // Linux ppoll with timespec timeout
                    } else if linux_num == sunlight_compat_linux::abi::SYS_PSELECT6 {
                        num = 1059; // Linux pselect6
                    }
                }
                -8 => {
                    if linux_num == 13 {
                        num = 1007; // Internal code for Linux rt_sigaction
                    }
                }
                -9 => {
                    if linux_num == 14 {
                        num = 1008; // Internal code for Linux rt_sigprocmask
                    }
                }
                -10 => {
                    if linux_num == 200 {
                        num = 1009; // Internal code for Linux tkill
                    }
                }
                -11 => {
                    if linux_num == 9 {
                        num = 1010; // Internal code for Linux mmap
                    }
                }
                -12 => {
                    if linux_num == 131 {
                        num = 1011; // Internal code for Linux sigaltstack
                    }
                }
                -13 => {
                    if linux_num == 16 {
                        num = 1012; // Internal code for Linux ioctl
                    }
                }
                -14 => {
                    if linux_num == 20 {
                        num = 1013; // Internal code for Linux writev
                    } else if linux_num == sunlight_compat_linux::abi::SYS_READV {
                        num = 1049;
                    }
                }
                -15 => {
                    if linux_num == 257 {
                        // openat(dirfd, path, flags, mode). The 4th syscall
                        // argument is r10, not rdx; sys_open reads mode from rdx.
                        num = 1028;
                    }
                }
                -16 => {
                    if linux_num == 318 {
                        num = 1014; // Internal code for Linux getrandom
                    }
                }
                -17 => {
                    if linux_num == 58 {
                        num = 1015; // Linux vfork containment
                    }
                }
                -18 => {
                    if linux_num == 56 {
                        num = 1016; // Linux raw clone
                    }
                }
                -43 => {
                    if linux_num == 186 {
                        num = 1041; // Linux gettid, distinct from group getpid
                    }
                }
                -44 => {
                    if linux_num == 202 {
                        num = 1042; // Linux futex wait/wake
                    }
                }
                -45 => {
                    if linux_num == 231 {
                        num = 1043; // Linux exit_group
                    }
                }
                -19 => {
                    if linux_num == 228 {
                        num = 1017; // Linux clock_gettime
                    }
                }
                -20 => {
                    if linux_num == 264 {
                        num = 1018; // Linux renameat
                    }
                }
                -21 => {
                    if linux_num == 35 {
                        num = 1019; // Linux nanosleep
                    } else if linux_num == sunlight_compat_linux::abi::SYS_CLOCK_NANOSLEEP {
                        num = 1048;
                    }
                }
                -22 => {
                    if linux_num == 213 || linux_num == 291 {
                        // Preserve create1 vs create: flags live in rdi for create1,
                        // size in rdi for legacy create (ignored).
                        if linux_num == 213 {
                            frame.rdi = 0; // no flags
                        }
                        num = 1020; // Linux epoll_create / epoll_create1
                    }
                }
                -23 => {
                    if linux_num == 233 {
                        num = 1021; // Linux epoll_ctl
                    }
                }
                -24 => {
                    if linux_num == 232 || linux_num == 281 {
                        num = 1022; // Linux epoll_wait / epoll_pwait
                    }
                }
                -25 => {
                    if linux_num == 293 {
                        num = 1023; // Linux pipe2
                    }
                }
                -26 => {
                    if linux_num == 53 {
                        num = 1024; // Linux socketpair
                    }
                }
                -27 => {
                    if linux_num == 263 {
                        num = 1025; // Linux unlinkat
                    }
                }
                -48 => {
                    if linux_num == sunlight_compat_linux::abi::SYS_FCHMOD {
                        num = 1046; // Linux fchmod by open VFS descriptor
                    }
                }
                -29 => {
                    if linux_num == 61 {
                        num = 1027; // Linux wait4: ABI mismatch with native waitpid
                    }
                }
                -28 => {
                    if linux_num == 4 || linux_num == 6 {
                        // stat(path, buf) / lstat(path, buf) → the normalized
                        // newfstatat-style register layout used by our shim.
                        frame.rdx = frame.rsi;
                        frame.rsi = frame.rdi;
                        frame.rdi = (-100i64) as u64; // AT_FDCWD
                        frame.r10 = if linux_num == 6 { 0x100 } else { 0 };
                        num = 1026;
                    } else if linux_num == 262 {
                        num = 1026; // Linux newfstatat
                    }
                }
                -30 => {
                    if linux_num == 63 {
                        num = 1029; // Linux uname
                    }
                }
                -31 => {
                    if linux_num == 96 {
                        num = 1030; // Linux gettimeofday
                    }
                }
                -32 => {
                    if linux_num == 292 {
                        num = 1031; // Linux dup3
                    }
                }
                -33 => {
                    if linux_num == 17 {
                        num = 1032; // Linux pread64
                    }
                }
                -34 => {
                    if linux_num == 18 {
                        num = 1033; // Linux pwrite64
                    }
                }
                -35 => {
                    if linux_num == 217 {
                        num = 1034; // Linux getdents64
                    }
                }
                -36 => {
                    if linux_num == 21 {
                        // access(path, mode) → faccessat(AT_FDCWD, path, mode, 0)
                        frame.r10 = 0;
                        frame.rdx = frame.rsi;
                        frame.rsi = frame.rdi;
                        frame.rdi = (-100i64) as u64;
                    }
                    if linux_num == 21 || linux_num == 269 {
                        num = 1035;
                    }
                }
                -37 => {
                    if linux_num == 83 {
                        // mkdir(path, mode) → mkdirat(AT_FDCWD, path, mode)
                        frame.rdx = frame.rsi;
                        frame.rsi = frame.rdi;
                        frame.rdi = (-100i64) as u64;
                    }
                    if linux_num == 83 || linux_num == 258 {
                        num = 1036;
                    }
                }
                -39 => {
                    if linux_num == 89 {
                        // readlink(path, buf, bufsiz) →
                        // readlinkat(AT_FDCWD, path, buf, bufsiz)
                        frame.r10 = frame.rdx;
                        frame.rdx = frame.rsi;
                        frame.rsi = frame.rdi;
                        frame.rdi = (-100i64) as u64;
                    }
                    if linux_num == 89 || linux_num == 267 {
                        num = 1037;
                    }
                }
                -40 => {
                    if linux_num == sunlight_compat_linux::abi::SYS_EVENTFD2 {
                        num = 1038;
                    }
                }
                -41 => {
                    if linux_num == sunlight_compat_linux::abi::SYS_SCHED_GETAFFINITY {
                        num = 1039;
                    }
                }
                -42 => {
                    if linux_num == sunlight_compat_linux::abi::SYS_MADVISE {
                        num = 1040;
                    }
                }
                -46 => {
                    if linux_num == sunlight_compat_linux::abi::SYS_RECVFROM {
                        num = 1044;
                    }
                }
                -47 => {
                    if linux_num == sunlight_compat_linux::abi::SYS_SENDTO {
                        num = 1045;
                    }
                }
                -49 => {
                    if linux_num == sunlight_compat_linux::abi::SYS_SOCKET {
                        num = 1050; // Linux socket
                    }
                }
                -50 => {
                    if linux_num == sunlight_compat_linux::abi::SYS_CONNECT {
                        num = 1051; // Linux connect
                    }
                }
                -51 => {
                    if linux_num == sunlight_compat_linux::abi::SYS_BIND {
                        num = 1052; // Linux bind
                    }
                }
                -52 => {
                    if linux_num == sunlight_compat_linux::abi::SYS_LISTEN {
                        num = 1053; // Linux listen
                    }
                }
                -53 => {
                    if linux_num == sunlight_compat_linux::abi::SYS_ACCEPT {
                        num = 1054; // Linux accept
                    }
                }
                -54 => {
                    if linux_num == sunlight_compat_linux::abi::SYS_ACCEPT4 {
                        num = 1055; // Linux accept4
                    }
                }
                -55 => {
                    if linux_num == sunlight_compat_linux::abi::SYS_GETSOCKNAME {
                        num = 1056; // Linux getsockname
                    }
                }
                -56 => {
                    if linux_num == sunlight_compat_linux::abi::SYS_GETPEERNAME {
                        num = 1057; // Linux getpeername
                    }
                }
                -57 => {
                    if linux_num == sunlight_compat_linux::abi::SYS_SHUTDOWN {
                        num = 1058; // Linux shutdown
                    }
                }
                sunlight_compat_linux::abi::SHIM_RT_SIGRETURN => num = 1060,
                sunlight_compat_linux::abi::SHIM_STATFS => num = 1061,
                sunlight_compat_linux::abi::SHIM_SENDMSG => num = 1062,
                sunlight_compat_linux::abi::SHIM_FTRUNCATE => num = 1063,
                sunlight_compat_linux::abi::SHIM_MEMFD_CREATE => num = 1064,
                sunlight_compat_linux::abi::SHIM_RECVMSG => num = 1065,
                sunlight_compat_linux::abi::SHIM_FSYNC => num = 1068,
                -38 => {
                    crate::serial_println!(
                        "[HELIOS] Unsupported Linux syscall {} args={:#x},{:#x},{:#x},{:#x},{:#x},{:#x}",
                        linux_num,
                        original_args[0],
                        original_args[1],
                        original_args[2],
                        original_args[3],
                        original_args[4],
                        original_args[5]
                    );
                    num = 1005; // Linux ENOSYS
                }
                _ => {
                    crate::serial_println!(
                        "[HELIOS] Unsupported Linux syscall {} args={:#x},{:#x},{:#x},{:#x},{:#x},{:#x}",
                        linux_num,
                        original_args[0],
                        original_args[1],
                        original_args[2],
                        original_args[3],
                        original_args[4],
                        original_args[5]
                    );
                    num = 1005;
                }
            }
        }
        let denied = diagnostic_manager
            && !::sunlight_ipc::supervision::diagnostic_syscall_allowed(num);
        let identity = matches!(num, 33 | 178).then(|| {
            if let Some(code) = sched.processes[index].foreground.forced_exit.take() {
                return Err(code);
            }
            let result = if denied {
                u64::MAX
            } else if num == 33 {
                let process = &sched.processes[index];
                process.linux_tgid.unwrap_or(process.pid) as u64
            } else {
                native_process_identity(sched, current, frame.rdi)
            };
            Ok(result)
        });
        (denied, identity, sched.processes[index].pid)
    });
    // A forced scope exit wins over an in-flight syscall. Identity calls
    // already consumed it under the ABI and admission guard.
    let identity_result = match identity {
        Some(Ok(result)) => result,
        Some(Err(code)) => process_exit(code),
        None => {
            let forced = sched::with_scheduler(|sched| {
                let index = sched.current_process_index_on(entry_cpu).unwrap_or(0);
                sched.processes[index].foreground.forced_exit.take()
            });
            if let Some(code) = forced {
                process_exit(code);
            }
            0
        }
    };
    let linux_special = linux_compat && (num >= 1000 || matches!(num, 40 | 67));

    #[cfg(feature = "vfs_c2e_candidate")]
    executable_source::abandon_if_different_syscall(num, _entry_pid, entry_cpu);

    #[cfg(feature = "ipc_performance_trace")]
    let trace_dispatch = trace_entry.map(|start| crate::ipc::performance::stamp() - start);
    let result = match num {
        33 | 178 => identity_result,
        _ if denied => u64::MAX,
        1 => ipc_call(frame, entry_cpu),
        2 => ipc_reply(frame),
        3 => ipc_reply_wait(frame),
        4 => ipc_recv(frame),
        number if !linux_compat
            && number == ::sunlight_ipc::SunlightSyscall::IpcRecvUntil as u64 =>
        {
            ipc_recv_until(frame)
        }
        5 => ipc_notify_send(frame.rdi),
        6 => ipc_notify_wait(frame.rdi),
        7 => ipc_cancel(),
        8 => ipc_set_deadline(frame.rdi),
        10 => endpoint_create(),
        11 => endpoint_bind(frame.rdi),
        12 => nameserver_endpoint_validate(frame.rdi, frame.rsi, frame.rdx),
        13 => endpoint_destroy(frame.rdi),
        14 => nameserver_diagnostic_event(frame.rdi),
        15 => ipc_defer_reply(),
        16 => ipc_complete_deferred_reply(frame),
        17 => ipc_deferred_reply_is_live(frame.rdi),
        18 => ipc_try_recv(frame),
        20 => native_thread_exit(frame.rdi as i32),
        21 => process_yield(),
        #[cfg(feature = "sfs5b4-test")]
        0xf5b4 => crate::sfs5b4_test::syscall(frame.rdi),
        #[cfg(all(debug_assertions, feature = "native_doorbell_test"))]
        0xf1a0 => unsafe { crate::sched::doorbell_fixture_on_kernel_stack(frame) },
        #[cfg(all(debug_assertions, feature = "fastlane_channel_test"))]
        0xf1c1 => sys_fastlane_channel(frame),
        #[cfg(all(debug_assertions, feature = "fastlane_doorbell_test"))]
        0xf1c2 => unsafe { crate::sched::fastlane_bell_on_kernel_stack(frame) },
        #[cfg(all(debug_assertions, feature = "fastlane_channel_test"))]
        0xf1c3 => {
            // Fixture placement only; no channel state or role is installed.
            let mut sched = sched::SCHEDULER.lock();
            let p = sched.current_process_mut();
            let fixture = matches!(p.name_str(), "session-racer" | "session-race-probe");
            #[cfg(all(debug_assertions, feature = "fastlane_hybrid_lifecycle_test"))]
            let fixture = fixture
                || p.contract_service
                    == Some(crate::capability::channel_contract::Service::RequiredStream);
            if frame.rdi <= 1 && p.uid == 0 && fixture {
                p.cpu_mask = 1 << frame.rdi;
                #[cfg(feature = "fastlane_coord_diag")]
                if frame.rdi == 0 {
                    p.cpu_mask = u64::MAX;
                }
                sched::request_park_after_sysret();
                0
            } else {
                u64::MAX
            }
        }
        22 => thread_spawn(frame, false),
        #[cfg(feature = "scheduler_guest_bench")]
        0x5342 => crate::scheduler_bench_diag::syscall(frame.rdi, frame.rsi),
        155 => sys_native_futex(frame),
        156 => sys_native_thread_reaped(frame),
        157 => sys_native_exit_group(frame.rdi as i32),
        158 => thread_spawn(frame, true),
        159 => sys_native_pipe_poll(frame),
        166 => sys_native_socketpair(frame),
        169 => sys_native_send(frame),
        170 => sys_native_recv(frame),
        171 => sys_native_epoll_create(frame),
        172 => sys_native_epoll_ctl(frame),
        173 => sys_native_epoll_wait(frame),
        174 => sys_native_signal(frame),
        175 => sys_native_socket(frame),
        176 => sys_native_terminal(frame),
        177 => sys_native_epoll_bridge(frame),
        179 => sys_resolve_path(frame),
        183 if !linux_compat => sys_native_unix_listen(frame),
        184 if !linux_compat => sys_native_unix_accept(frame.rdi as i32),
        185 if !linux_compat => sys_native_unix_recv_fd(frame.rdi as i32),
        188 if !linux_compat => sys_native_unix_send_fd(frame),
        160 => sys_foreground(frame),
        23 => sys_tty_stdin_push(frame),
        24 => sys_tty_stdout_pull(frame),
        25 => sys_process_is_alive(frame),
        30 => sys_fork(frame),
        31 => unsafe { exec_on_kernel_stack(frame) },
        32 => sys_waitpid(frame),
        34 => sys_getppid(frame),
        35 => sys_getuid(),
        36 => sys_getgid(),
        37 => sys_setuid(frame),
        38 => sys_setgid(frame),
        39 => sys_spawn(frame),
        40 => sys_open(frame),
        41 => sys_close(frame),
        42 => sys_read(frame),
        43 => sys_write(frame),
        44 => sys_lseek(frame),
        45 => sys_dup(frame),
        46 => sys_dup2(frame),
        47 => sys_pipe(frame),
        48 => sys_fstat(frame),
        191 if !linux_compat => sys_fstat_with_times(frame, true),
        49 => sys_fcntl(frame),
        50 => sys_mmap(frame),
        51 => sys_munmap(frame),
        52 => sys_mprotect(frame),
        53 => sys_mremap(frame),
        60 => sys_readdir(frame, 0),
        148 => sys_readdir(frame, frame.r10 as usize),
        149 => sys_rename(frame, true),
        150 => sys_file_reserve(frame),
        153 => sys_file_sync(frame),
        154 => sys_dir_sync(frame),
        61 => sys_stat_path(frame, false),
        190 if !linux_compat => sys_stat_path(frame, true),
        62 => sys_mkdir(frame),
        63 => sys_chdir(frame),
        64 => sys_getcwd(frame),
        65 => sys_unlink(frame),
        66 => sys_rename(frame, false),
        67 => sys_chmod(frame),
        68 => sys_chown(frame),
        69 => sys_secret_create(frame),
        70 => sys_sigaction(frame),
        71 => sys_sigprocmask(frame),
        72 => sys_kill(frame),
        73 => sys_pause(),
        74 => sys_sigreturn(frame),
        75 => sys_secret_publish(frame),
        76 => sys_secret_remove_temp(frame),
        80 => sys_powerctl(frame),
        81 => sys_get_time_utc(),
        86 => sys_monotonic_ms(),
        ::sunlight_ipc::monotonic::SLEEP_SYSCALL if !linux_compat => {
            #[cfg(feature = "time_hr_smp_test")]
            let before = unsafe { core::arch::x86_64::_rdtsc() };
            let mut scheduler = sched::SCHEDULER.lock();
            #[cfg(feature = "time_hr_smp_test")]
            {
                scheduler.sleep_stats[10] += unsafe { core::arch::x86_64::_rdtsc() } - before;
                scheduler.sleep_stats[11] += 1;
            }
            match scheduler.sleep_monotonic(frame.rdi, frame.rsi) {
                Some(result) => result,
                None => {
                    frame.rcx = frame.rcx.saturating_sub(2);
                    sched::request_park_after_sysret();
                    #[cfg(feature = "time_hr_oneshot")]
                    {
                        drop(scheduler);
                        super::clock_event::notify();
                    }
                    ::sunlight_ipc::monotonic::SLEEP_SYSCALL
                }
            }
        }
        ::sunlight_ipc::monotonic::SYSCALL if !linux_compat => match frame.rdi {
            0 => super::shadow_clock::monotonic_now_ns(),
            1 => super::shadow_clock::info_v1(),
            _ => u64::MAX,
        },
        #[cfg(feature = "time_hr_test")]
        0x485202 => super::shadow_clock::monotonic_now_ns(),
        #[cfg(feature = "time_hr_smp_test")]
        0x48520a if !linux_compat => {
            let mut scheduler = sched::SCHEDULER.lock();
            let online = scheduler.online_cores;
            let process = scheduler.current_process_mut();
            if process.uid != 0 {
                return u64::MAX;
            }
            match frame.rdi {
                64 => online as u64,
                op @ 71..=86 => scheduler.sleep_stats[(op - 71) as usize],
                op @ 87..=90 => process.sleep_trace[(op - 87) as usize],
                91 => scheduler.sleep_count(),
                123 => process.absolute_receive_trace.get(frame.rsi as usize).copied().unwrap_or(u64::MAX),
                127 => process.hr06a_send.get(frame.rsi as usize).copied().unwrap_or(u64::MAX),
                128 => process.hr06a_close.get(frame.rsi as usize).copied().unwrap_or(u64::MAX),
                129 => {
                    let caps = crate::capability::CAP_BROKER.lock();
                    caps.token_owner(CapabilityToken(frame.rsi), CapabilityRights::RECV_ONLY)
                        .ok().map_or(u64::MAX, |(id, owner)| match frame.rdx {
                            0 => id.into(),
                            1 => crate::ipc::with_shard(id, |bus| bus.pending_count(id) as u64),
                            2 => owner as u64,
                            3 => caps.hr_endpoint_row(id).map_or(u64::MAX, |row| row as u64),
                            _ => u64::MAX,
                        })
                }
                130 => scheduler.process_index_by_pid(frame.rsi as usize).map_or(u64::MAX, |slot| {
                    let task = &scheduler.processes[slot];
                    match frame.rdx {
                        0..=23 => task.absolute_receive_trace[frame.rdx as usize],
                        24 => slot as u64,
                        25 => task.foreground.incarnation,
                        26 => task.address_space.identity().generation,
                        27 => u64::from(task.absolute_receive.is_some()),
                        28 => u64::from(task.state == ProcessState::BlockedOnIpc),
                        _ => u64::MAX,
                    }
                }),
                131 => scheduler.processes.iter().filter(|task| task.absolute_receive.is_some()).count() as u64,
                #[cfg(feature = "time_hr_oneshot")]
                132 => scheduler.first_absolute_deadline().unwrap_or(0),
                133 => scheduler.hr06a_waits.get(frame.rsi as usize).copied().unwrap_or(u64::MAX),
                134 => {
                    let (endpoint_rows, capability_rows) = crate::capability::CAP_BROKER.lock().ipc_table_sizes();
                    match frame.rsi {
                        0 => endpoint_rows as u64,
                        1 => capability_rows as u64,
                        2 => crate::ipc::diagnostic_snapshot().current_queue_depth as u64,
                        _ => u64::MAX,
                    }
                }
                124 => scheduler.process_index_by_pid(frame.rsi as usize).map_or(0, |slot| {
                    scheduler.processes[slot].absolute_receive.map_or(0, |wait| {
                        u64::from(scheduler.absolute_receive_pending(slot, wait.endpoint))
                    })
                }),
                125 => {
                    let vm = process.address_space.identity();
                    let token = frame.rdx;
                    let Some(slot) = scheduler.process_index_by_pid(frame.rsi as usize) else {
                        return u64::MAX;
                    };
                    let target = &scheduler.processes[slot];
                    if target.address_space.identity() != vm
                        || !target.absolute_receive.is_some_and(|wait| {
                            wait.token == token && scheduler.absolute_receive_pending(slot, wait.endpoint)
                        })
                    {
                        return u64::MAX;
                    }
                    destroy_owned_endpoint(&mut scheduler, slot, token)
                }
                126 => {
                    let parent = process.pid;
                    let Some(slot) = scheduler.process_index_by_pid(frame.rsi as usize) else {
                        return u64::MAX;
                    };
                    let target = &scheduler.processes[slot];
                    let Some(wait) = target.absolute_receive.filter(|wait| {
                        wait.token == frame.rdx
                            && target.ppid == parent
                            && scheduler.absolute_receive_pending(slot, wait.endpoint)
                    }) else {
                        return u64::MAX;
                    };
                    scheduler.processes[slot].absolute_receive_kill_ticket = Some(wait.generation);
                    0
                }
                114 => super::clock_event::trace::read(
                    frame.rsi, scheduler.current_process_index().unwrap(),
                ),
                #[cfg(feature = "time_hr_oneshot")]
                115 => {
                    super::clock_event::stop();
                    0
                }
                #[cfg(feature = "time_hr_tsc_deadline")]
                116 => super::clock_event::request(frame.rsi),
                #[cfg(feature = "time_hr_tsc_deadline")]
                117 => super::clock_event::mode(),
                #[cfg(feature = "time_hr_supervision")]
                118 => super::clock_event::stat(frame.rsi),
                #[cfg(feature = "time_hr_supervision_inject")]
                119 => super::clock_event::inject(frame.rsi),
                #[cfg(feature = "time_hr_auto_qualification")]
                op @ 120..=121 => scheduler
                    .processes
                    .iter()
                    .position(|task| task.pid as u64 == frame.rsi)
                    .map_or(u64::MAX, |index| {
                        if op == 120 {
                            scheduler.effective_runtime_at(index, now_ns())
                        } else {
                            scheduler.processes[index].timeslice_used as u64
                        }
                    }),
                #[cfg(feature = "time_hr_auto_qualification")]
                122 => scheduler.fastlane_context_switches(),
                op @ (92..=100 | 109..=111) => sched::hr_trace::read(op, frame.rsi),
                // Start injection and interrupt one pending wait in the caller's VM.
                // Clock readers on other CPUs remain concurrent throughout.
                op @ 112..=113 => {
                    let vm = process.address_space.identity().generation;
                    let tid = frame.rsi as usize;
                    if !scheduler.processes.iter().any(|p| {
                        p.pid == tid && p.address_space.identity().generation == vm
                            && p.state == crate::process::ProcessState::BlockedOnDeadline
                    }) || super::shadow_clock::diagnostic(op - 43) == u64::MAX {
                        return u64::MAX;
                    }
                    scheduler.wake_for_signal(tid);
                    scheduler.sleep_stats[14]
                }
                op @ 101..=108 => scheduler.hr_resources(op),
                op @ 66..=70 => {
                    drop(scheduler);
                    super::shadow_clock::diagnostic(op)
                }
                65 => {
                    drop(scheduler);
                    super::shadow_clock::reference()
                }
                cpu if cpu < online.min(64) as u64 => {
                    process.cpu_mask = 1 << cpu;
                    sched::request_park_after_sysret();
                    0
                }
                _ => u64::MAX,
            }
        }
        #[cfg(all(debug_assertions, feature = "fastlane_measurement_test"))]
        167 => sys_measurement_stamp(frame),
        168 => sys_storage_ctl(frame),
        #[cfg(feature = "vfs_c2j3a_candidate")]
        ::sunlight_ipc::storage::PROTECTED_BOOT_HANDOFF_SYSCALL => sys_protected_boot_handoff(frame),
        #[cfg(any(feature = "vfs_boot_publication_failure_test", feature = "vfs_boot_service_loss_test"))]
        0xf1d0 if !linux_compat && frame.rsi == 3 => {
            if !crate::sched::with_scheduler(|sched| {
                sched.supervision.is_bootstrap(crate::sched::Scheduler::supervision_identity(
                    sched.current_process(),
                ))
            }) {
                return ERR_EACCES;
            }
            u64::from(crate::vfs_n1j_test::shutdown_inventory("fault fixture", true))
        }
        #[cfg(feature = "vfs_boot_service_loss_test")]
        0xf1d0 if !linux_compat && frame.rsi == 8 => {
            let (rows, refs) = crate::process::fd_table::FdTable::service_description_counts();
            crate::serial_println!("[BOOT-LOSS] before withdrawal descriptions={} refs={}", rows, refs);
            u64::from((rows as u64, refs as u64) == (frame.rdi, frame.rdx))
        }
        #[cfg(feature = "vfs_c2j3a_native_io_test")]
        0xf1d0 if !linux_compat && frame.rsi == 6 => {
            let mut sched = sched::SCHEDULER.lock();
            let caller = sched.current_process_mut();
            if caller.ppid != 1 || caller.name_str() != "cat" || !caller.vfs_file_routed {
                return ERR_EACCES;
            }
            caller.tty_tab = Some(0);
            caller.tty_generation = 0;
            1
        }
        #[cfg(feature = "vfs_c2j3a_native_io_test")]
        0xf1d0 if !linux_compat && frame.rsi == 7 => {
            let sched = sched::SCHEDULER.lock();
            let table = &sched.current_shared_process().fd_table;
            u64::from(table.get(0).is_some_and(|entry| entry.handle.is_pipe())
                && table.get(1).is_some_and(|entry| entry.handle.is_service())
                && table.get(2).is_some_and(|entry| entry.handle.is_tty_stdout()))
        }
        #[cfg(feature = "vfs_c2j3a_native_io_test")]
        0xf1d0 if !linux_compat && frame.rsi == 5 => {
            let (rows, refs) = crate::process::fd_table::FdTable::service_description_counts();
            crate::serial_println!("[VFS-C2K1] stdio reference census rows={} refs={}", rows, refs);
            u64::from((rows, refs) == (0, 0))
        }
        #[cfg(feature = "vfs_c2j3a_native_io_test")]
        0xf1d0 if !linux_compat && frame.rsi == 4 => {
            let sched = sched::SCHEDULER.lock();
            let caller = sched.current_process();
            if caller.ppid != 1 || caller.name_str() != "cat" || !caller.vfs_file_routed {
                return ERR_EACCES;
            }
            u64::from(ordinary::REJECT_STDIO_PUBLICATION.compare_exchange(
                0, caller.pid, core::sync::atomic::Ordering::Relaxed,
                core::sync::atomic::Ordering::Relaxed,
            ).is_ok())
        }
        #[cfg(feature = "vfs_c2j3a_native_io_test")]
        0xf1d0 if !linux_compat && frame.rsi == 2 => {
            let bootstrap = crate::sched::with_scheduler(|sched| {
                sched.supervision.is_bootstrap(crate::sched::Scheduler::supervision_identity(
                    sched.current_process(),
                ))
            });
            if !bootstrap {
                return ERR_EACCES;
            }
            let (descriptions, refs) = crate::process::fd_table::FdTable::service_description_counts();
            crate::serial_println!("[BOOT-IO] pre-poweroff service_descriptions={} refs={}", descriptions, refs);
            let storage_ready = crate::vfs_n1j_test::check_pre_poweroff();
            u64::from(descriptions == 0 && refs == 0 && storage_ready)
        }
        #[cfg(feature = "vfs_c2j3a_native_io_test")]
        0xf1d0 if !linux_compat => {
            let sched = crate::sched::SCHEDULER.lock();
            let process = sched.current_shared_process();
            let entry = process.fd_table.get(frame.rdi as i32);
            let service = entry.is_some_and(|entry| entry.handle.is_service());
            let legacy = false;
            crate::serial_println!(
                "[BOOT-IO] descriptor pid={} fd={} present={} service={} legacy={}",
                process.pid, frame.rdi, entry.is_some(), service, legacy,
            );
            u64::from(match frame.rsi { 0 => entry.is_none(), 1 => service && !legacy, _ => false })
        }
        #[cfg(feature = "native_c_guest")]
        0xf1dc if !linux_compat => crate::native_c_guest::control(frame.rdi, frame.rsi, frame.rdx),
        87 => sys_get_entropy(),
        88 => sys_clock_gettime(frame),
        89 => crate::entropy::is_ready() as u64,
        82 => sys_sysinfo(frame),
        83 => sys_setnice(frame),
        84 => sys_getnice(frame),
        85 => sys_swapctl(frame),
        90 => sys_net_tx(frame),
        91 => sys_net_rx(frame),
        92 => sys_shm_alloc(frame),
        93 => sys_shm_map(frame),
        94 => sys_shm_free(frame),
        95 => sys_map_telemetry(frame),
        96 => sys_net_info(frame),
        97 => sys_set_time_utc(frame),
        100 => sys_grant_capability_syscall(frame),
        101 => sys_set_fs_base(frame),
        102 => sys_mint_auth_session_grant(frame),
        103 => sys_pty_get_credentials(frame),
        108 => sys_kv_get_caller_credentials(frame),
        109 => sys_account_broker_caller_role(frame),
        104 => sys_tty_publish_winsize(frame),
        105 => sys_tty_attach_process(frame),
        106 => sys_tty_get_winsize(),
        110 => sys_kbd_register(frame),
        111 => sys_kbd_unregister(),
        112 => sys_kbd_pop_scancode(),
        113 => sys_kbd_get_stats(frame),
        114 => sys_mouse_register(frame),
        115 => sys_mouse_pop_byte(),
        116 => sys_mouse_init(),
        117 => sys_mouse_port_read(frame),
        118 => sys_map_framebuffer(frame),
        119 => sys_gpu_get_info(frame),
        120 => sys_gpu_attach_backing(frame),
        121 => sys_gpu_set_scanout(frame),
        122 => sys_gpu_flush(frame),
        123 => sys_gpu_update_cursor(frame),
        124 => sys_gpu_move_cursor(frame),
        125 => sys_mouse_get_stats(frame),
        126 => sys_hardware_inventory(frame),
        127 => sys_svga_get_info(frame),
        128 => sys_svga_update(frame),
        129 => sys_svga_set_mode(frame),
        130 => sys_xhci_info(frame),
        192 if !linux_compat => sys_usb_storage_client(frame),
        193 if !linux_compat => sys_block_peer(frame),
        131 => sys_map_mmio(frame),
        132 => sys_dma_alloc(frame),
        147 => sys_hda_info(frame),
        161 => sys_es1371_info(frame),
        162 => sys_io_port_read(frame),
        163 => sys_io_port_write(frame),
        164 => sys_vfs_grant(frame),
        165 => sys_account_session(frame),
        186 => sys_clipboard_get_caller_credentials(frame),
        187 => sys_clipboard_session_live(frame),
        180 => sys_vfs_retention(frame),
        #[cfg(all(debug_assertions, feature = "vfs_l1c_1_test"))]
        0xf1c1 if !linux_compat => {
            match crate::ipc::vfs_registration::spawn::fixture::run(frame.rdi, frame.rsi) {
                Some(code) => code,
                None => {
                    frame.rcx = frame.rcx.saturating_sub(2);
                    crate::sched::request_reschedule();
                    frame.rax
                }
            }
        }
        #[cfg(all(debug_assertions, feature = "vfs_l1c_r5_test"))]
        0xf1c2 if !linux_compat => {
            crate::ipc::vfs_registration::spawn::fixture::heap_checkpoint(
                frame.rdi as usize, frame.rsi as usize,
            )
        }
        #[cfg(all(debug_assertions, feature = "vfs_l1c_file_ipc_test"))]
        0xf1c3 if !linux_compat => {
            crate::ipc::vfs_registration::spawn::fixture::file_ipc_checkpoint(
                frame.rdi as usize, frame.rsi as usize,
            )
        }
        #[cfg(feature = "zram_lifecycle_test")]
        0xf1c4 if !linux_compat => {
            crate::memory::zram_lifecycle::checkpoint(frame.rdi, frame.rsi)
        }
        #[cfg(all(debug_assertions, feature = "vfs_d1b_test"))]
        0xf1c5 if !linux_compat => descriptor_probe_pread(frame),
        #[cfg(all(debug_assertions, feature = "vfs_c1a_test"))]
        0xf1c6 if !linux_compat => ordinary::checkpoint(frame.rdi),
        #[cfg(all(debug_assertions, feature = "vfs_c1e12_test"))]
        0xf1c7 if !linux_compat => crate::process::mmap::service::fat_checkpoint(frame.rdi),
        181 => sys_vfs_stat(frame),
        182 => sys_service_directory_transition(frame, true),
        // Hardware identity + thermal sensors (read-only; gated by process name).
        133 => sys_system_identity(frame),
        134 => sys_thermal_sensors(frame),
        135 => sys_lock_auth_consume(frame),
        136 => sys_validate_lock_service_pid(frame),
        137 => sys_validate_lock_caller(frame),
        138 => sys_session_auth_consume(frame),
        139 => sys_validate_session_caller(frame),
        140 => sys_session_get_credentials(frame),
        151 => sys_account_grant(frame, false),
        152 => sys_account_grant(frame, true),
        141 => sys_get_process_generation(),
        142 => sys_wiseowl_delegate_caller(frame),
        143 => sys_wiseowl_validate_delegated_caller(frame),
        144 => sys_wiseowl_set_active_session(frame),
        145 => sys_wiseowl_consume_session_proof(frame),
        146 => sys_wiseowl_validate_lifecycle_source(frame),
        1000 => sys_brk(frame),
        1001 => sys_arch_prctl(frame),
        1002 => sys_linux_set_tid_address(frame),
        1003 => sys_linux_set_robust_list(frame),
        1004 => sys_linux_rseq(frame),
        1005 => linux_errno(38),
        1006 => sys_linux_poll(frame, user_rsp),
        1007 => sys_linux_rt_sigaction(frame),
        1008 => sys_linux_rt_sigprocmask(frame),
        1009 => sys_linux_tkill(frame),
        1010 => sys_linux_mmap(frame),
        1011 => sys_linux_sigaltstack(frame),
        1012 => sys_linux_ioctl(frame),
        1013 => sys_linux_writev(frame),
        1014 => sys_linux_getrandom(frame),
        1015 => reject_linux_address_space_duplication("vfork"),
        1016 => sys_linux_clone(frame),
        1041 => sched::with_scheduler(|s| s.current_process().pid as u64),
        1042 => sys_linux_futex(frame),
        1043 => sys_linux_exit_group(frame.rdi as i32),
        1017 => sys_linux_clock_gettime(frame),
        1018 => sys_linux_renameat(frame),
        1019 => sys_linux_nanosleep(frame),
        1020 => sys_linux_epoll_create(frame),
        1021 => sys_linux_epoll_ctl(frame),
        1022 => sys_linux_epoll_wait(frame),
        1023 => sys_linux_pipe2(frame),
        1024 => sys_linux_socketpair(frame),
        1025 => sys_linux_unlinkat(frame),
        1026 => {
            let result = sys_linux_newfstatat(frame);
            if linux_compat {
                [
                    frame.rdi, frame.rsi, frame.rdx, frame.r10, frame.r8, frame.r9,
                ] = original_args;
            }
            result
        }
        1027 => reject_linux_wait4(),
        1028 => sys_linux_openat(frame),
        1029 => sys_linux_uname(frame),
        1030 => sys_linux_gettimeofday(frame),
        1031 => sys_linux_dup3(frame),
        1032 => sys_linux_pread64(frame),
        1033 => sys_linux_pwrite64(frame),
        1034 => sys_linux_getdents64(frame),
        1035 => {
            let result = sys_linux_faccessat(frame);
            [frame.rdi, frame.rsi, frame.rdx, frame.r10, frame.r8, frame.r9] = original_args;
            result
        }
        1036 => {
            let result = sys_linux_mkdirat(frame);
            [frame.rdi, frame.rsi, frame.rdx, frame.r10, frame.r8, frame.r9] = original_args;
            result
        }
        1037 => sys_linux_readlinkat(frame),
        1038 => sys_linux_eventfd2(frame),
        1039 => sys_linux_sched_getaffinity(frame),
        1040 => sys_linux_madvise(frame),
        1044 => sys_linux_recvfrom(frame),
        1045 => sys_linux_sendto(frame),
        1046 => sys_linux_fchmod(frame),
        1047 => sys_linux_ppoll(frame, user_rsp),
        1048 => sys_linux_clock_nanosleep(frame),
        1049 => sys_linux_readv(frame),
        1050..=1058 if !linux_compat => u64::MAX,
        1050 => sys_linux_socket(frame),
        1051 => sys_linux_connect(frame),
        1052 => sys_linux_bind(frame),
        1053 => sys_linux_listen(frame),
        1054 => sys_linux_accept(frame, 0),
        1055 => sys_linux_accept(frame, frame.r10 as u32),
        1056 => sys_linux_getsockname(frame, false),
        1057 => sys_linux_getsockname(frame, true),
        1058 => sys_linux_shutdown(frame),
        1059 => sys_linux_pselect6(frame, user_rsp),
        1060 if linux_compat => {
            match super::linux_signal::sigreturn(user_rsp) {
                Ok(never) => match never {},
                Err(()) => process_exit(139),
            }
        }
        1061 if linux_compat => sys_linux_statfs(frame),
        1062 if linux_compat => sys_linux_sendmsg(frame),
        1063 if linux_compat || current_is_wayland() => sys_linux_ftruncate_memfd(frame),
        1064 if linux_compat || current_is_wayland() => sys_linux_memfd_create(frame),
        1065 if linux_compat => sys_linux_recvmsg(frame),
        #[cfg(feature = "vfs_c1e2_test")]
        1066 if linux_compat => sys_rename(frame, false),
        #[cfg(feature = "vfs_c1e2_test")]
        1067 if linux_compat => sys_unlink(frame),
        1068 if linux_compat => sync_service_file(frame, true),
        ::sunlight_ipc::input_diag::SYSCALL if !linux_compat => sys_input_diagnostic(frame),
        99 => debug_log(frame.rdi, frame.rsi),
        #[cfg(all(debug_assertions, feature = "helios_wayland_test"))]
        0x574c if !linux_compat => {
            let mut status = x86_64::instructions::port::Port::<u8>::new(0x3fd);
            let mut data = x86_64::instructions::port::Port::<u8>::new(0x3f8);
            unsafe {
                if status.read() & 1 != 0 {
                    u64::from(data.read())
                } else {
                    0
                }
            }
        }
        _ => {
            crate::serial_println!("[SYSCALL] Unknown syscall {}", num);
            if linux_compat {
                linux_errno(sunlight_compat_linux::abi::ENOSYS as u64)
            } else {
                u64::MAX
            }
        }
    };

    if crate::process::fd_table::memfd_reclaim_pending() {
        crate::process::fd_table::drain_memfd_frames(&mut crate::PMM.lock());
    }

    #[cfg(all(debug_assertions, feature = "fastlane_mapping_test"))]
    crate::sched::SCHEDULER.lock().fastlane_mapping_sweep();

    let result = if linux_compat && !linux_special {
        sunlight_compat_linux::abi::from_native_result(result)
    } else {
        result
    };

    if linux_compat
        && option_env!("SUNLIGHT_INJECT_PHASE") == Some("yazi-phase1")
        && original_linux_num == 91
    {
        crate::serial_println!(
            "[HELIOS-ABI-TRACE] fchmod tid={} fd={} mode={:#x} result={:#x}",
            sched::with_scheduler(|s| s.current_pid()),
            original_args[0],
            original_args[1],
            result
        );
    }

    if linux_compat
        && option_env!("SUNLIGHT_INJECT_PHASE") == Some("yazi-phase1")
        && result == linux_errno(22)
    {
        use core::sync::atomic::{AtomicUsize, Ordering};
        static EINVAL_TRACE_COUNT: AtomicUsize = AtomicUsize::new(0);
        if EINVAL_TRACE_COUNT.fetch_add(1, Ordering::Relaxed) < 32 {
            crate::serial_println!(
                "[HELIOS-ABI-TRACE] EINVAL syscall={} args={:#x},{:#x},{:#x},{:#x},{:#x},{:#x}",
                original_linux_num,
                original_args[0],
                original_args[1],
                original_args[2],
                original_args[3],
                original_args[4],
                original_args[5]
            );
        }
    }

    if linux_compat
        && option_env!("SUNLIGHT_INJECT_PHASE") == Some("yazi-phase1")
        && matches!(
            original_linux_num,
            157 | 302
                | 97
                | 45
                | 44
                | 202
                | 200
                | 16
                | 13
                | 14
                | 7
                | 232
                | 281
                | 53
                | 293
                | 22
                | 32
                | 33
                | 292
                | 72
        )
    {
        use core::sync::atomic::{AtomicUsize, Ordering};
        static THREAD_TRACE_COUNT: AtomicUsize = AtomicUsize::new(0);
        static FUTEX_TRACE_COUNT: AtomicUsize = AtomicUsize::new(0);
        let permitted = if original_linux_num == 202 {
            FUTEX_TRACE_COUNT.fetch_add(1, Ordering::Relaxed) < 8
        } else {
            THREAD_TRACE_COUNT.fetch_add(1, Ordering::Relaxed) < 64
        };
        if permitted {
            let (tgid, tid) = sched::with_scheduler(|s| {
                let p = s.current_process();
                (p.linux_tgid.unwrap_or(p.pid), p.pid)
            });
            crate::serial_println!(
                "[HELIOS-THREAD-TRACE] tgid={} tid={} syscall={} args={:#x},{:#x},{:#x},{:#x},{:#x},{:#x} result={:#x}",
                tgid, tid, original_linux_num, original_args[0], original_args[1],
                original_args[2], original_args[3], original_args[4], original_args[5], result,
            );
            if matches!(original_linux_num, 45 | 16 | 72) {
                let fd = original_args[0] as i32;
                sched::with_scheduler(|s| {
                    if let Some(entry) = s.current_shared_process().fd_table.get(fd) {
                        crate::serial_println!(
                            "[HELIOS-FD-TRACE] tid={} fd={} handle={:#x} flags={:#x} pipe={} write={}",
                            tid, fd, entry.handle.0, entry.flags, entry.handle.is_pipe(), entry.handle.pipe_is_write()
                        );
                    }
                });
            }
        }
    }

    if option_env!("SUNLIGHT_HELIOS_QT11_TRACE") == Some("1") && linux_compat
        && (matches!(original_linux_num, 9 | 10 | 11) && result == linux_errno(22)
            || matches!(original_linux_num, 13 | 200 | 234) && original_args[0] == 6
            || matches!(original_linux_num, 14 | 200 | 234))
    {
        sched::with_scheduler(|sched| {
            use crate::process::signal::Signal::SIGABRT;
            let state = &sched.current_process().signal_state;
            let action = sched.current_shared_process().signal_state.get_handler(SIGABRT);
            crate::serial_println!(
                "[QT11] pid={} syscall={} args={:x?} result={:#x} abrt_pending={} abrt_blocked={} abrt_handler={:?}",
                sched.current_pid(), original_linux_num, original_args, result,
                state.is_pending(SIGABRT), state.is_blocked(SIGABRT), action.handler
            );
        });
    }

    if option_env!("SUNLIGHT_QT32_TRACE").is_some() && linux_compat
        && (matches!(original_linux_num, 7 | 271) || original_linux_num == 0 && original_args[1] == 1 && original_args[2] == 0)
    {
        let mut pollfd = [0; 8];
        let _ = crate::memory::user::copy_from_current(original_args[0], &mut pollfd);
        crate::serial_println!("[QT32] pid={} nr={} args={:x?} ip={:x}->{:x} result={} pollfd={:02x?}",
            _entry_pid, original_linux_num, original_args, entry_ip, frame.rcx, result as i64, pollfd);
    }
    // Release abandoned copied VFS resources outside lifecycle locks. Caller
    // retirement schedules this work; live continuations keep their results.
    crate::ipc::cleanup_vfs_abandoned();

    // Deliver pending signals before returning to user space
    let post_signal = crate::sched::with_scheduler(|sched| {
        // An external kill can arrive after dispatch begins. Preserve its
        // recorded status and pivot off this task's stack before SYSRET.
        if sched.current_process().is_exiting() {
            return Some(SignalPostAction::Exit(sched.current_process().exit_code));
        }
        let dispositions = sched.current_shared_process().signal_state.dispositions();
        deliver_pending_signals(sched.current_process_mut(), &dispositions)
    });
    if let Some(SignalPostAction::Exit(code)) = post_signal {
        process_exit(code);
    }

    crate::sched::flush_dispatch_notifications();
    #[cfg(feature = "ipc_performance_trace")]
    if let Some(ticks) = trace_dispatch.filter(|_| num == 1 && result == 0) {
        crate::ipc::performance::returned(_entry_pid, frame.r8, ticks);
    }
    result
}

// ---------------------------------------------------------------------------
// Individual syscall implementations
// ---------------------------------------------------------------------------

use crate::capability::CapabilityRights;
use crate::capability::CapabilityToken;
use crate::ipc::{IpcError, IpcMsg, INIT_NAMESERVER_ENDPOINT};
use crate::process::ProcessState;
use crate::sched;
use alloc::vec::Vec;
use heapless::String;

const USER_PATH_MAX: usize = 256;
const USER_ARG_MAX: usize = 256;
const USER_ARG_COUNT_MAX: usize = 16;
const USER_ARG_TOTAL_MAX: usize = 4096;

// Native libc error sentinels. Keep EAGAIN at MAX-1; these values are decoded
// by sunlight-libc::sys and are never printed as filesystem diagnostics.
const ERR_NOENT: u64 = u64::MAX - 2;
const ERR_EACCES: u64 = u64::MAX - 3;
const ERR_EBADF: u64 = u64::MAX - 4;
const ERR_EINVAL: u64 = u64::MAX - 5;
const ERR_EISDIR: u64 = u64::MAX - 6;
const ERR_ENOTDIR: u64 = u64::MAX - 7;
const ERR_EIO: u64 = u64::MAX - 8;
const ERR_ERANGE: u64 = u64::MAX - 9;
const ERR_EPIPE: u64 = u64::MAX - 10;
const ERR_ENOSPC: u64 = u64::MAX - 11;
const ERR_ENOMEM: u64 = u64::MAX - 12;
const ERR_ENOTCONN: u64 = u64::MAX - 13;
const ERR_EBUSY: u64 = u64::MAX - 14;
const ERR_EEXIST: u64 = u64::MAX - 15;
const ERR_EOPNOTSUPP: u64 = u64::MAX - 16;

/// Resolve a userspace pathname against the calling process's current
/// directory. The VFS accepts absolute paths only, while Linux file APIs also
/// accept paths relative to CWD.
fn resolve_current_path(path: &str) -> alloc::string::String {
    if path.starts_with('/') {
        return alloc::string::String::from(path);
    }

    let cwd = crate::sched::with_scheduler(|sched| sched.current_shared_process().cwd.clone());
    if cwd == "/" {
        alloc::format!("/{}", path)
    } else {
        alloc::format!("{}/{}", cwd, path)
    }
}

fn read_user_cstr(
    ptr: u64,
    max_len: usize,
) -> Result<Vec<u8>, crate::memory::user::UserMemoryError> {
    crate::memory::user::read_c_string(ptr, max_len)
}

fn read_user_ptr_array(
    ptr: u64,
    max_entries: usize,
) -> Result<Vec<u64>, crate::memory::user::UserMemoryError> {
    crate::memory::user::read_pointer_array(ptr, max_entries)
}

fn user_memory_failure(error: crate::memory::user::UserMemoryError) -> u64 {
    let is_linux =
        crate::sched::with_scheduler(|scheduler| scheduler.current_process().is_linux_compat());
    user_memory_failure_for(is_linux, error)
}

fn user_memory_failure_for(is_linux: bool, error: crate::memory::user::UserMemoryError) -> u64 {
    if !is_linux {
        return u64::MAX;
    }
    match error {
        crate::memory::user::UserMemoryError::StringTooLong => linux_errno(36),
        crate::memory::user::UserMemoryError::ArrayTooLarge => linux_errno(7),
        _ => linux_errno(14),
    }
}

fn copy_from_user(address: u64, destination: &mut [u8]) -> Result<(), u64> {
    crate::memory::user::copy_from_current(address, destination).map_err(user_memory_failure)
}

fn copy_to_user(address: u64, source: &[u8]) -> Result<(), u64> {
    crate::memory::user::copy_to_current(address, source).map_err(user_memory_failure)
}

/// Reject IpcMsg whose counts exceed the register transport limits. Registers are
/// attacker-controlled, so `IpcMsg::from_registers` clamps these defensively — but
/// a clamp silently truncates instead of telling the caller their message was
/// forged/malformed. This catches the out-of-range case explicitly.
pub fn validate_ipc_msg(msg: &IpcMsg) -> Result<(), IpcError> {
    if msg.word_count as usize > crate::ipc::message::IPC_REG_WORDS {
        return Err(IpcError::InvalidWordCount);
    }
    if msg.cap_count as usize > crate::ipc::message::IPC_MAX_CAPS {
        return Err(IpcError::InvalidCapCount);
    }
    Ok(())
}

fn ipc_call(frame: &mut SyscallFrame, entry_cpu: usize) -> u64 {
    let token = CapabilityToken(frame.rsi);
    let msg = IpcMsg::from_registers(frame);
    #[cfg(feature = "time_hr_smp_test")]
    let hr_entry = sched::hr_trace::hr06_label(msg.label).then(super::shadow_clock::monotonic_now_ns);
    #[cfg(feature = "native_session_race_test")]
    crate::capability::session_race::arm(&msg);

    if let Err(e) = validate_ipc_msg(&msg) {
        let mut sched = crate::sched::SCHEDULER.lock();
        let pid = sched.current_process().pid;
        crate::ipc::clear_next_ipc_deadline(pid, &mut sched);
        crate::serial_println!(
            "[IPC] WARN: invalid msg from pid={} word_count={} cap_count={}",
            pid,
            msg.word_count,
            msg.cap_count
        );
        return e as u64;
    }

    // Check for spawn capability (fast path handled by kernel)
    if token == crate::capability::SPAWN_TOKEN {
        let mut sched = crate::sched::SCHEDULER.lock();
        let pid = sched.current_process().pid;
        crate::ipc::clear_next_ipc_deadline(pid, &mut sched);
        drop(sched);
        return handle_spawn_call(frame, msg);
    }

    #[cfg(feature = "ipc_performance_trace")]
    let sample = (msg.label == 0x5100 && msg.words[0] % 512 == 0)
        .then(crate::ipc::performance::stamp);
    #[cfg(feature = "ipc_performance_trace")]
    let stamp = || sample.map_or(0, |_| crate::ipc::performance::stamp());
    let mut sched = crate::sched::SCHEDULER.lock();
    #[cfg(feature = "time_hr_smp_test")]
    let hr_acquired = hr_entry.map(|_| super::shadow_clock::monotonic_now_ns());
    #[cfg(feature = "ipc_performance_trace")]
    let scheduler_start = stamp();
    let Some(idx) = sched.current_process_index_on(entry_cpu) else {
        return IpcError::InvalidArgument as u64;
    };
    // The caller owns its terminal result even if the peer has been retired.
    if let Some(result) = crate::ipc::take_terminal_result(&mut sched, idx) {
        return match result {
            Ok(reply) => {
                reply.to_registers(frame);
                0
            }
            Err(error) => error as u64,
        };
    }
    #[cfg(feature = "time_hr_smp_test")]
    if let (Some(entry), Some(acquired)) = (hr_entry, hr_acquired) {
        if sched.processes[idx].pending_call.is_none() {
            sched.processes[idx].hr06a_send = [entry, acquired, 0, 0, 0, entry_cpu as u64, 0, 0];
        }
    }
    #[cfg(feature = "ipc_performance_trace")]
    let (broker_wait, broker_start, lookup_end, broker_end, sizes);
    let resolved = {
        #[cfg(feature = "ipc_performance_trace")]
        { broker_wait = stamp(); }
        let mut caps = crate::capability::CAP_BROKER.lock();
        #[cfg(feature = "ipc_performance_trace")]
        { broker_start = stamp(); }
        let destination = crate::ipc::resolve_ipc_call(idx, token, msg, &caps, &mut sched);
        #[cfg(feature = "ipc_performance_trace")]
        { lookup_end = stamp(); }
        let resolved = destination.map(|destination| {
            let result = crate::ipc::with_shard(destination.0, |bus| {
                #[cfg(feature = "time_hr_smp_test")]
                let shard = hr_entry.map(|_| super::shadow_clock::monotonic_now_ns());
                let result = crate::ipc::handle_resolved_ipc_call(
                    idx, token, destination, msg, &mut caps, &mut sched, bus,
                );
                #[cfg(feature = "time_hr_smp_test")]
                if let Some(shard) = shard {
                    let trace = &mut sched.processes[idx].hr06a_send;
                    if trace[2] != 0 && trace[3] == 0 {
                        trace[3] = shard;
                        trace[4] = super::shadow_clock::monotonic_now_ns();
                    }
                }
                result
            });
            (destination, result)
        });
        #[cfg(feature = "ipc_performance_trace")]
        {
            sizes = caps.ipc_table_sizes();
            broker_end = stamp();
        }
        resolved
    };
    let result = match resolved {
        Ok(((endpoint_id, target_owner), result)) => {
            match result {
                Ok(reply) => {
                    reply.to_registers(frame);
                    0
                }
                Err(IpcError::WouldBlock) => {
                    #[cfg(feature = "ipc_park_experiment")]
                    sched::request_park_after_sysret();
                    #[cfg(not(feature = "ipc_park_experiment"))]
                    sched::request_reschedule_on(entry_cpu);
                    if let Some(receiver) = sched.process_index_by_pid(target_owner) {
                        #[cfg(feature = "time_hr_smp_test")]
                        {
                            let receiver = &mut sched.processes[receiver];
                            if let Some(wait) = receiver.absolute_receive.filter(|wait| {
                                wait.endpoint == endpoint_id
                                    && wait.result.is_some_and(|result| result.is_ok())
                                    && receiver.absolute_receive_kill_ticket == Some(wait.generation)
                            }) {
                                let pid = receiver.pid;
                                receiver.absolute_receive_kill_ticket = None;
                                assert!(sched.terminate_process_by_pid(pid, 137, "hr06a-delivery-cut"));
                                crate::serial_println!("[HR06A-CUT] receiver={} endpoint={} generation={}", pid, wait.endpoint, wait.generation);
                            }
                        }
                        let process = &sched.processes[receiver];
                        if process.state == ProcessState::BlockedOnIpc
                            && process.ipc_endpoint == Some(endpoint_id)
                        {
                            sched.wake_ipc_index(receiver);
                        }
                    }
                    IpcError::WouldBlock as u64
                }
                Err(error) => error as u64,
            }
        }
        Err(error) => error as u64,
    };
    #[cfg(feature = "time_hr_smp_test")]
    if hr_entry.is_some() && sched.processes[idx].hr06a_send[4] != 0
        && sched.processes[idx].hr06a_send[6] == 0
    {
        sched.processes[idx].hr06a_send[6] = super::shadow_clock::monotonic_now_ns();
    }
    #[cfg(feature = "ipc_performance_trace")]
    let scheduler_end = stamp();
    #[cfg(all(feature = "vfs-n1j-test", not(feature = "vfs-n1m-test")))]
    {
        let caller = crate::ipc::vfs_registration::process_identity(&sched.processes[idx]);
        drop(sched);
        crate::vfs_n1j_test::run_registered(caller);
    }
    #[cfg(feature = "ipc_performance_trace")]
    if let Some(start) = sample {
        #[cfg(not(all(feature = "vfs-n1j-test", not(feature = "vfs-n1m-test"))))]
        drop(sched);
        let bracket_start = stamp();
        let bracket = stamp() - bracket_start;
        crate::serial_println!(
            "[IPC-LOCK] cpu={} seq={} status={} endpoints={} caps={} sw={} sh={} bw={} bh={} lookup={} bracket={}",
            entry_cpu, msg.words[0], result, sizes.0, sizes.1, scheduler_start - start,
            scheduler_end - scheduler_start, broker_start - broker_wait, broker_end - broker_start,
            lookup_end - broker_start, bracket,
        );
    }
    result
}

#[cfg(feature = "vfs_c1a_candidate")]
use crate::ipc::vfs_registration::spawn::ordinary;

#[cfg(feature = "vfs_c1a_candidate")]
fn park_ordinary_spawn(frame: &mut SyscallFrame) -> u64 {
    frame.rcx = frame.rcx.saturating_sub(2);
    sched::request_reschedule();
    frame.rax
}

/// Handle a spawn IPC call directly in the kernel.
/// Extracts path from the message words and spawns a new process.
fn handle_spawn_call(frame: &mut SyscallFrame, msg: IpcMsg) -> u64 {
    let path = decode_path_from_words(&msg.words);
    #[cfg(feature = "vfs_c1a_candidate")]
    {
        let mut sched = sched::SCHEDULER.lock();
        let progress = ordinary::resume(false, &mut sched, &mut crate::capability::CAP_BROKER.lock());
        match progress {
            Some(Ok(ordinary::Progress::Parked)) => {
                drop(sched);
                return park_ordinary_spawn(frame);
            }
            Some(Ok(ordinary::Progress::Published(slot, _))) => {
                complete_capability_spawn(frame, msg, &path, &mut sched, slot);
                sched.enqueue_ready(slot);
                return 0;
            }
            Some(Err(error)) => return spawn_ipc_error(frame, error),
            None => {}
        }
    }
    #[cfg(feature = "vfs_c2i1_candidate")]
    if !crate::persistent_boot_mount::ready() {
        IpcMsg::with_label(crate::ipc::SpawnMsg::ERROR).to_registers(frame);
        return 0;
    }
    let authenticated_session = msg.label == crate::ipc::SpawnMsg::SPAWN_AUTHENTICATED;
    let (mut uid, mut gid, mut service_caps) = if authenticated_session {
        // The grant is bound to the IPC caller and consumed here. In
        // particular, never accept caller-provided identity fields for a user
        // session. Phase 0.5 intentionally permits only the native shell.
        if !path.starts_with("/bin/sshl") {
            let reply = IpcMsg::with_label(crate::ipc::SpawnMsg::ERROR);
            reply.to_registers(frame);
            return 0;
        }
        let sched = crate::sched::SCHEDULER.lock();
        let caller = sched.current_process();
        if caller.is_exiting() {
            return IpcError::Cancelled as u64;
        }
        let Some((uid, gid)) = crate::capability::CAP_BROKER
            .lock()
            .consume_live_auth_grant(
                msg.caps[0],
                crate::capability::delivery::RecipientIdentity::of(caller),
                sched.global_tick,
            )
        else {
            let reply = IpcMsg::with_label(crate::ipc::SpawnMsg::ERROR);
            reply.to_registers(frame);
            return 0;
        };
        drop(sched);
        (
            uid,
            gid,
            Some(crate::ipc::ServiceCapability::UserSession.bit()),
        )
    } else if msg.cap_count >= 2 {
        (
            msg.caps[0].0 as u32,
            msg.caps[1].0 as u32,
            Some(msg.caps[1].0 >> 32),
        )
    } else {
        let (uid, gid) =
            crate::process::spawn::shell_credentials_from_path(&path).unwrap_or((0, 0));
        (uid, gid, None)
    };

    let mut sched = crate::sched::SCHEDULER.lock();
    let caller_identity = crate::sched::Scheduler::supervision_identity(sched.current_process());
    #[cfg(feature = "vfs_c2i1_candidate")]
    if !crate::persistent_boot_mount::ready() {
        IpcMsg::with_label(crate::ipc::SpawnMsg::ERROR).to_registers(frame);
        return 0;
    }
    let caller_is_init = sched.supervision.is_bootstrap(caller_identity)
        && !matches!(
            sched.current_process().state,
            ProcessState::Finished | ProcessState::Reaped
        );
    let caller_is_trusted_manager = sched.active_manager(sched.current_process());
    let reap_watcher = (
        sched.current_process().pid,
        sched.current_process().address_space.identity().generation,
    );
    let tracked = msg.label == ::sunlight_ipc::demand::SPAWN_TRACKED;
    let manager_launch = caller_is_init && path == "/sbin/sunlightd";
    if (sched.current_process().trusted_service_manager
        && (!caller_is_trusted_manager || !sched.supervision.can_spawn(caller_identity)))
        || (manager_launch && !sched.supervision.attempt(caller_identity))
    {
        IpcMsg::with_label(crate::ipc::SpawnMsg::ERROR).to_registers(frame);
        return 0;
    }

    if tracked
        && (!caller_is_trusted_manager
            || sched
                .processes
                .iter()
                .filter(|p| p.service_reap_watcher == Some(reap_watcher))
                .count()
                >= 32)
    {
        IpcMsg::with_label(crate::ipc::SpawnMsg::ERROR).to_registers(frame);
        return 0;
    }

    crate::serial_println!(
        "[SPAWN] Request from pid={} for path={} uid={} gid={} caps={:#x}",
        sched.current_process().pid,
        path,
        uid,
        gid,
        service_caps.unwrap_or(u64::MAX)
    );

    sched.reap_finished_processes();
    let mut pmm = crate::PMM.lock();
    #[allow(unused_mut)]
    let mut caps = crate::capability::CAP_BROKER.lock();
    let hhdm = crate::HHDM_REQ.response().expect("no hhdm").offset;

    let attachment = if matches!(
        msg.label,
        crate::ipc::SpawnMsg::SPAWN_SESSION_BOUND | crate::ipc::SpawnMsg::SPAWN_SESSION_INITIAL
    ) {
        let caller = sched.current_process();
        if !caller.trusted_session_service || caller.is_exiting() || msg.cap_count != 2 {
            IpcMsg::with_label(crate::ipc::SpawnMsg::ERROR).to_registers(frame);
            return 0;
        }
        let authorize = if msg.label == crate::ipc::SpawnMsg::SPAWN_SESSION_INITIAL {
            crate::capability::CapabilityBroker::authorize_initial_session_launch
        } else {
            crate::capability::CapabilityBroker::authorize_session_launch
        };
        match authorize(
            &caps,
            crate::capability::delivery::RecipientIdentity::of(caller),
            ::sunlight_ipc::account_session::SessionRef {
                id: msg.caps[0].0,
                epoch: msg.caps[1].0,
            },
            sched.global_tick,
        ) {
            Ok((attachment, session_uid, session_gid)) => {
                #[cfg(all(debug_assertions, feature = "session_launch_test"))]
                let attachment = if path == "/bin/session-launch-probe" {
                    attachment.with_test_failure((msg.words[3] >> 56) as u8)
                } else {
                    attachment
                };
                uid = session_uid;
                gid = session_gid;
                service_caps = Some(crate::ipc::ServiceCapability::UserSession.bit());
                Some(attachment)
            }
            Err(_) => {
                IpcMsg::with_label(crate::ipc::SpawnMsg::ERROR).to_registers(frame);
                return 0;
            }
        }
    } else if let Some(reference) = sched.current_process().account_membership {
        match caps.authorize_inherited_session_launch(reference, sched.global_tick) {
            Ok(attachment) => {
                uid = sched.current_process().uid;
                gid = sched.current_process().gid;
                service_caps = sched.current_process().service_lookup_restrictions;
                Some(attachment)
            }
            Err(_) => {
                IpcMsg::with_label(crate::ipc::SpawnMsg::ERROR).to_registers(frame);
                return 0;
            }
        }
    } else {
        if authenticated_session || !sched.current_process().system_allocation || uid != 0 {
            IpcMsg::with_label(crate::ipc::SpawnMsg::ERROR).to_registers(frame);
            return 0;
        }
        None
    };

    #[cfg(all(debug_assertions, feature = "quota_lifecycle_test"))]
    if msg.label == crate::ipc::SpawnMsg::SPAWN_SESSION_INITIAL {
        crate::memory::quota_lifecycle::accounting_checkpoint("before-authenticated-launch", &pmm);
    }
    let spawn_parent = sched.current_process().pid;
    #[cfg(feature = "vfs_c1a_candidate")]
    {
        let hhdm = VirtAddr::new(hhdm);
        let mut child = match crate::process::spawn::prepare_capability_child(
            &path, &mut pmm, &mut sched, hhdm, uid, gid, None, service_caps,
            attachment.as_ref(), Some(spawn_parent),
        ) {
            Ok(child) => child,
            Err(error) => return spawn_ipc_error(frame, error),
        };
        let parent = sched.current_process();
        child.cwd = parent.cwd.clone();
        child.vfs_file_routed = parent.vfs_file_routed;
        #[cfg(all(debug_assertions, feature = "vfs_c1a_test"))]
        select_c1a_file_probe(&path, parent, &mut child);
        let identity = crate::process::spawn::session_image_identity(parent.trusted_session_service, &path);
        let result = ordinary::stage(
            *child, ordinary::Launch::Capability { attachment, tracked, identity },
            &mut sched, &mut pmm, hhdm, &caps,
        );
        drop(caps);
        drop(pmm);
        drop(sched);
        return match result {
            Ok(ordinary::Progress::Parked) => park_ordinary_spawn(frame),
            Err(error) => spawn_ipc_error(frame, error),
            _ => unreachable!("new launch must await its receipt"),
        };
    }
    #[cfg(not(feature = "vfs_c1a_candidate"))]
    match crate::process::spawn::spawn_with_session_attachment(
        &path,
        &[],
        &mut *pmm,
        &mut *sched,
        &mut *caps,
        VirtAddr::new(hhdm),
        uid,
        gid,
        None,
        service_caps,
        attachment,
        Some(spawn_parent),
    ) {
        Ok(pid) => {
            #[cfg(all(debug_assertions, feature = "quota_lifecycle_test"))]
            if msg.label == crate::ipc::SpawnMsg::SPAWN_SESSION_INITIAL {
                crate::memory::quota_lifecycle::accounting_checkpoint(
                    "after-authenticated-launch",
                    &pmm,
                );
            }
            let slot = sched.process_index_by_pid(pid).expect("spawned process");
            complete_capability_spawn(frame, msg, &path, &mut sched, slot);
            0
        }
        Err(error) => spawn_ipc_error(frame, error),
    }
}

fn spawn_ipc_error(frame: &mut SyscallFrame, error: crate::process::spawn::SpawnError) -> u64 {
    crate::serial_println!("[SPAWN] Failed: {:?}", error);
    let mut reply = IpcMsg::with_label(crate::ipc::SpawnMsg::ERROR);
    reply.words[0] = error as u64;
    reply.to_registers(frame);
    0
}

fn complete_capability_spawn(
    frame: &mut SyscallFrame,
    msg: IpcMsg,
    path: &str,
    sched: &mut crate::sched::Scheduler,
    slot: usize,
) {
    let caller = sched.current_process();
    let caller_identity = crate::sched::Scheduler::supervision_identity(caller);
    let caller_is_init = sched.supervision.is_bootstrap(caller_identity);
    let caller_is_trusted_manager = sched.active_manager(caller);
    let reap_watcher = (caller.pid, caller.address_space.identity().generation);
    let tracked = msg.label == ::sunlight_ipc::demand::SPAWN_TRACKED;
    #[cfg(feature = "native_session_race_test")]
    let n4_on_ap =
        option_env!("SUNLIGHT_SESSION_N4_AP") == Some("1") && sched.online_cores > 1;
    let child = &mut sched.processes[slot];
    if tracked {
        child.service_reap_watcher = Some(reap_watcher);
    }
    if caller_is_init && path == "/sbin/sunlightd" {
        child.trusted_service_manager = true;
        #[cfg(feature = "native_session_h4_test")]
        { child.cpu_mask = 1; }
    }
    #[cfg(feature = "native_session_h4_test")]
    if caller_is_trusted_manager && path == "/sbin/sunlight-sessiond" {
        child.cpu_mask = 1;
    }
    if caller_is_trusted_manager && path == "/sbin/uac_service" {
        child.trusted_auth_broker = true;
        #[cfg(feature = "native_session_race_test")]
        {
            child.cpu_mask = if n4_on_ap { 2 } else { 1 };
            crate::capability::session_race::locked_event("account-activated", child, 0, 0, 0);
        }
    }
    let child_identity = crate::sched::Scheduler::supervision_identity(child);
    if caller_is_init && path == "/sbin/sunlightd" {
        sched.supervision.grant(child_identity);
    }
    if caller_is_trusted_manager {
        sched.supervision.spawned(
            caller_identity, child_identity,
            [msg.words[0], msg.words[1], msg.words[2], msg.words[3]], tracked,
        );
    }
    let mut reply = IpcMsg::with_label(crate::ipc::SpawnMsg::REPLY);
    reply.words[0] = child_identity.pid as u64;
    reply.words[1] = sched.processes[slot].address_space.identity().generation;
    reply.word_count = 2;
    reply.to_registers(frame);
}

/// UAC calls this only while servicing an authentication IPC request. Its
/// generation-tagged reply target must match the requester's pending call,
/// binding the grant to the caller that supplied the password rather than to a
/// claimed PID or a transient scheduler state.
fn sys_mint_auth_session_grant(frame: &mut SyscallFrame) -> u64 {
    let requester_pid = frame.rdi as usize;
    let uid = frame.rsi as u32;
    let gid = frame.rdx as u32;
    let sched = crate::sched::SCHEDULER.lock();
    sched
        .issue_auth_session_grant(requester_pid, uid, gid)
        .map_or(u64::MAX, |token| token.0)
}

fn sys_lock_auth_consume(frame: &mut SyscallFrame) -> u64 {
    let grant = CapabilityToken(frame.rdi);
    let presenter_pid = frame.rsi as usize;
    let sched = crate::sched::SCHEDULER.lock();
    if !sched.current_process().trusted_lock_service || sched.current_process().is_exiting() {
        return u64::MAX;
    }
    let now_tick = sched.global_tick;
    let Some(recipient) = sched
        .processes
        .iter()
        .find(|p| p.pid == presenter_pid && !p.is_exiting())
    else {
        return u64::MAX;
    };
    let recipient = crate::capability::delivery::RecipientIdentity::of(recipient);
    match crate::capability::CAP_BROKER
        .lock()
        .consume_live_auth_grant(grant, recipient, now_tick)
    {
        Some((uid, gid)) => {
            #[cfg(feature = "cap_issuance_test")]
            crate::capability::gate::note_auth_consumption(recipient.pid);
            frame.r8 = gid as u64;
            uid as u64
        }
        None => u64::MAX,
    }
}

fn sys_validate_lock_service_pid(frame: &mut SyscallFrame) -> u64 {
    let target_pid = frame.rdi as usize;
    let sched = crate::sched::SCHEDULER.lock();
    if !sched.current_process().trusted_display_service {
        return 0;
    }
    u64::from(
        sched
            .processes
            .iter()
            .any(|process| process.pid == target_pid && process.trusted_lock_service),
    )
}

fn sys_validate_lock_caller(frame: &mut SyscallFrame) -> u64 {
    let target_pid = frame.rdi as usize;
    let kind = frame.rsi;
    let sched = crate::sched::SCHEDULER.lock();
    if !sched.current_process().trusted_lock_service {
        return 0;
    }
    let Some(target) = sched
        .processes
        .iter()
        .find(|process| process.pid == target_pid)
    else {
        return 0;
    };
    match kind {
        ::sunlight_ipc::LOCK_CALLER_TTY_SERVICE => u64::from(target.trusted_tty_session_service),
        ::sunlight_ipc::LOCK_CALLER_AUTHENTICATED_TTY => u64::from(
            target.tty_tab.is_some()
                && target.service_lookup_restrictions.is_some_and(|mask| {
                    mask & crate::ipc::ServiceCapability::UserSession.bit() != 0
                }),
        ),
        _ => 0,
    }
}

fn sys_session_auth_consume(frame: &mut SyscallFrame) -> u64 {
    let grant = CapabilityToken(frame.rdi);
    let owner_pid = frame.rsi as usize;
    let sched = crate::sched::SCHEDULER.lock();
    if !sched.current_process().trusted_session_service || sched.current_process().is_exiting() {
        return u64::MAX;
    }
    let now_tick = sched.global_tick;
    let Some(recipient) = sched
        .processes
        .iter()
        .find(|p| p.pid == owner_pid && !p.is_exiting())
    else {
        return u64::MAX;
    };
    let recipient = crate::capability::delivery::RecipientIdentity::of(recipient);
    match crate::capability::CAP_BROKER
        .lock()
        .consume_live_auth_grant(grant, recipient, now_tick)
    {
        Some((uid, gid)) => {
            frame.r8 = gid as u64;
            uid as u64
        }
        None => u64::MAX,
    }
}

fn sys_validate_session_caller(frame: &mut SyscallFrame) -> u64 {
    let target_pid = frame.rdi as usize;
    let kind = frame.rsi;
    let mut sched = crate::sched::SCHEDULER.lock();
    if kind == ::sunlight_ipc::OBSERVE_RUNNING_DESKTOP
        && cfg!(debug_assertions)
        && option_env!("SUNLIGHT_APP_OBSERVE") == Some("1")
        && sched.current_process().trusted_session_service
    {
        // Serialized with lookup. Never reuse a publication across service
        // lifetimes, even when display missed the intervening withdrawal.
        use core::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let sample = if frame.rdi != 0 && frame.rdx != 0 {
            let reference = ::sunlight_ipc::account_session::SessionRef {
                id: frame.rdi,
                epoch: frame.rdx,
            };
            NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .ok()
                .map(|sequence| (reference, sequence, sched.global_tick))
        } else {
            None
        };
        sched.current_process_mut().observed_desktop = sample;
        return 1;
    }
    let caller = sched.current_process();
    let keyboard_checks_usb = caller.service_identity == ::sunlight_ipc::service_identity::KEYBOARD
        && kind == ::sunlight_ipc::SESSION_CALLER_USB_MOUSE;
    // sessiond validates tty callers; mezzo validates sessiond on
    // SESSION_ESTABLISH_TRUSTED (trusted_lock_service).
    if !caller.trusted_session_service
        && !caller.trusted_lock_service
        && !caller.trusted_tty_session_service
        && !caller.trusted_display_service
        && !keyboard_checks_usb
        && !(caller.trusted_vfs_service && kind == ::sunlight_ipc::SESSION_CALLER_SESSION_SERVICE)
    {
        return 0;
    }
    let Some(target) = sched
        .processes
        .iter()
        .find(|process| process.pid == target_pid)
    else {
        return 0;
    };
    match kind {
        ::sunlight_ipc::OBSERVE_WINDOW_CREATOR | ::sunlight_ipc::OBSERVE_LIVE_APPLICATION
        | ::sunlight_ipc::OBSERVE_DESKTOP_LIFECYCLE
            if cfg!(debug_assertions)
                && option_env!("SUNLIGHT_APP_OBSERVE") == Some("1")
                && caller.trusted_display_service =>
        {
            if kind == ::sunlight_ipc::OBSERVE_WINDOW_CREATOR
                && !caller.ipc_reply_target.is_some_and(|reply| {
                    reply.call.pid == target_pid && crate::ipc::reply_target_is_live(reply, &sched)
                })
            {
                return 0;
            }
            let Some(instance) = target.observed_application() else {
                return 0;
            };
            frame.r8 = instance.caller.incarnation;
            frame.r9 = instance.caller.address_space_generation;
            let context = sched.observe_running_membership(target, instance.caller);
            frame.r10 = context.map_or(0, |(reference, _)| reference.id);
            frame.r12 = context.map_or(0, |(reference, _)| reference.epoch);
            if kind == ::sunlight_ipc::OBSERVE_DESKTOP_LIFECYCLE {
                frame.rdi = context.map_or(0, |(_, sequence)| sequence);
            }
            match instance.app {
                ::sunlight_ipc::application::Application::Files => 1,
                ::sunlight_ipc::application::Application::Calculator => 2,
            }
        }
        ::sunlight_ipc::SESSION_CALLER_TTY_SERVICE => u64::from(target.trusted_tty_session_service),
        ::sunlight_ipc::SESSION_CALLER_SESSION_SERVICE => u64::from(target.trusted_session_service),
        ::sunlight_ipc::SESSION_CALLER_VORTEX_SHELL | ::sunlight_ipc::SESSION_CALLER_WAYLAND => u64::from(
            caller.trusted_display_service
                && target.service_identity == if kind == ::sunlight_ipc::SESSION_CALLER_WAYLAND {
                    ::sunlight_ipc::service_identity::WAYLAND
                } else { ::sunlight_ipc::service_identity::VORTEX_SHELL }
                && !target.is_exiting()
                && target.account_membership.is_some_and(|reference| {
                    crate::capability::CAP_BROKER
                        .lock()
                        .session_allocation_live(reference, crate::timekeeping::global_ticks())
                }),
        ),
        ::sunlight_ipc::SESSION_CALLER_USB_MOUSE => u64::from(
            (caller.trusted_tty_session_service || keyboard_checks_usb)
                && target.service_identity == ::sunlight_ipc::service_identity::USB_MOUSE
                && !target.is_exiting(),
        ),
        ::sunlight_ipc::SESSION_CALLER_KEYBOARD_SERVICE => u64::from(
            target.service_identity == ::sunlight_ipc::service_identity::KEYBOARD
                && !target.is_exiting(),
        ),
        _ => 0,
    }
}

/// Account capabilities are minted/consumed only by the authenticated broker,
/// for the live generation-tagged IPC caller. They are never spawn grants.
fn sys_account_grant(frame: &mut SyscallFrame, consume: bool) -> u64 {
    use ::sunlight_ipc::accounts::{GrantScope, Operation};
    #[cfg(feature = "native_session_race_test")]
    crate::capability::session_race::event(
        if consume {
            "consume-entry"
        } else {
            "mint-entry"
        },
        frame.r8,
        frame.r9,
        0,
    );
    #[cfg(feature = "native_session_race_test")]
    crate::capability::session_race::boundary(frame.r8, frame.r9, if consume { 4 } else { 1 });
    #[cfg(feature = "native_session_race_test")]
    if !consume {
        crate::capability::session_race::n4_boundary(frame.rdi as usize, frame.r8, frame.r9);
    }
    let Some(operation) = Operation::from_raw(frame.rsi) else {
        return u64::MAX;
    };
    let scope = GrantScope {
        revision: frame.r12,
        operation,
        target: frame.rdx as u32,
        member: (frame.rdx >> 32) as u32,
        session: frame.r8,
        session_generation: frame.r9,
    };
    #[cfg(feature = "native_session_race_test")]
    crate::capability::session_h3_trace::record(
        2,
        0,
        0,
        scope.session,
        scope.session_generation,
        u64::from(consume),
    );
    #[cfg(feature = "native_session_h4_test")]
    let sched = crate::sched::SCHEDULER.try_lock().unwrap_or_else(|| {
        crate::capability::session_h3_trace::record(
            69,
            0,
            0,
            scope.session,
            scope.session_generation,
            1,
        );
        crate::sched::SCHEDULER.lock()
    });
    #[cfg(not(feature = "native_session_h4_test"))]
    let sched = crate::sched::SCHEDULER.lock();
    #[cfg(feature = "native_session_race_test")]
    crate::capability::session_h3_trace::record(
        3,
        sched.current_process().pid as u64,
        sched.current_process().foreground.incarnation,
        scope.session,
        scope.session_generation,
        u64::from(consume),
    );
    let result = sched.account_grant(
        frame.rdi as usize,
        scope,
        consume.then_some(CapabilityToken(frame.r10)),
    );
    #[cfg(feature = "native_session_race_test")]
    crate::capability::session_h3_trace::record(
        if result.is_ok() { 4 } else { 5 },
        sched.current_process().pid as u64,
        sched.current_process().foreground.incarnation,
        scope.session,
        scope.session_generation,
        0,
    );
    #[cfg(feature = "native_session_h4_test")]
    crate::capability::session_h4::grant_done();
    let value = match result {
        Ok(token) => {
            if consume {
                0
            } else {
                token.0
            }
        }
        Err(error) => {
            #[cfg(feature = "cap_issuance_test")]
            crate::capability::gate::account_denied(&sched, error);
            #[cfg(feature = "native_session_race_test")]
            crate::capability::session_race::locked_event(
                if consume {
                    "consume-syscall-rejected"
                } else {
                    "mint-syscall-rejected"
                },
                sched.current_process(),
                scope.session,
                scope.session_generation,
                error as u64,
            );
            IpcMsg::with_label(::sunlight_ipc::accounts::ERROR)
                .word(0, error as u64)
                .to_registers(frame);
            u64::MAX
        }
    };
    #[cfg(feature = "native_session_h4_test")]
    crate::capability::session_h3_trace::record(
        6,
        sched.current_process().pid as u64,
        sched.current_process().foreground.incarnation,
        scope.session,
        scope.session_generation,
        0,
    );
    value
}

fn sys_account_session(frame: &mut SyscallFrame) -> u64 {
    use ::sunlight_ipc::account_session::{SessionRef, REGISTER};
    #[cfg(feature = "native_session_race_test")]
    crate::capability::session_race::event(
        "session-entry",
        if frame.rdi == REGISTER { 0 } else { frame.rsi },
        if frame.rdi == REGISTER { 0 } else { frame.rdx },
        frame.rdi,
    );
    #[cfg(feature = "native_session_race_test")]
    if frame.rdi == ::sunlight_ipc::account_session::REVOKE {
        crate::capability::session_race::boundary(frame.rsi, frame.rdx, 2);
    }
    let sched = crate::sched::SCHEDULER.lock();
    if frame.rdi == REGISTER {
        match sched.register_account_session(
            CapabilityToken(frame.rsi),
            frame.rdx as usize,
            frame.r8,
        ) {
            Ok((reference, uid, gid)) => {
                frame.r8 = reference.id;
                frame.r9 = reference.epoch;
                frame.r10 = gid as u64;
                uid as u64
            }
            Err(_) => u64::MAX,
        }
    } else {
        match sched.transition_account_session(
            SessionRef {
                id: frame.rsi,
                epoch: frame.rdx,
            },
            frame.rdi,
        ) {
            Ok(()) => 0,
            Err(_) => u64::MAX,
        }
    }
}

fn sys_session_get_credentials(frame: &mut SyscallFrame) -> u64 {
    let target_pid = frame.rdi as usize;
    let mut sched = crate::sched::SCHEDULER.lock();
    let caller = sched.current_process();
    if matches!(
        frame.rsi,
        ::sunlight_ipc::supervision::STATUS
            | ::sunlight_ipc::supervision::RECORD
            | ::sunlight_ipc::supervision::DETAIL
            | ::sunlight_ipc::supervision::ACCOUNT
            | ::sunlight_ipc::supervision::PATH
    ) {
        use ::sunlight_ipc::supervision as own;
        if !sched
            .supervision
            .readable(crate::sched::Scheduler::supervision_identity(caller))
        {
            return u64::MAX;
        }
        let words = match frame.rsi {
            own::STATUS => {
                let mut status = sched.supervision.status();
                if status[0] != own::REAPED
                    && !sched.supervision.manager().is_some_and(|owner| {
                        sched.processes.iter().any(|p| {
                            crate::sched::Scheduler::supervision_identity(p) == owner
                                && !matches!(p.state, ProcessState::Finished | ProcessState::Reaped)
                        })
                    })
                {
                    status[0] = own::EXITING;
                }
                status
            }
            own::ACCOUNT => {
                let mut live = 0;
                let mut reaped = 0;
                for i in 0..own::CAPACITY {
                    if let Some(r) = sched.supervision.record(i) {
                        if r.reap.is_some() {
                            reaped += 1;
                        } else {
                            live += 1;
                        }
                    }
                }
                [
                    crate::PMM.lock().free_page_count() as u64,
                    live,
                    reaped,
                    own::CAPACITY as u64,
                ]
            }
            own::RECORD => {
                let Some(r) = sched.supervision.record(target_pid) else {
                    return u64::MAX;
                };
                [r.id, r.process.pid, r.process.generation, r.owner_epoch]
            }
            own::PATH => {
                let Some(r) = sched.supervision.by_id(frame.rdi) else {
                    return u64::MAX;
                };
                r.path
            }
            own::DETAIL => {
                let Some(r) = sched.supervision.by_id(frame.rdi) else {
                    return u64::MAX;
                };
                match r.reap {
                    Some(v) => [1, v[0], v[1], v[2]],
                    None => [0, 0, 0, 0],
                }
            }
            _ => return u64::MAX,
        };
        frame.r8 = words[0];
        frame.r9 = words[1];
        frame.r10 = words[2];
        frame.r12 = words[3];
        return 0;
    }
    // Explicit manager-only D2 mode. Legacy credential callers still observe
    // only live processes. Finished is deliberately distinct from Reaped.
    if matches!(
        frame.rsi,
        ::sunlight_ipc::demand::REAP_QUERY
            | ::sunlight_ipc::demand::REAP_RELEASE
            | ::sunlight_ipc::demand::ACCOUNT_QUERY
    ) {
        let watcher = (caller.pid, caller.address_space.identity().generation);
        if !sched.active_manager(caller) || frame.rdx == 0 {
            return u64::MAX;
        }
        let Some(target) = sched.processes.iter_mut().find(|p| p.pid == target_pid) else {
            // A missing receipt is not proof that this incarnation was reaped.
            return u64::MAX;
        };
        let generation = if target.state == ProcessState::Reaped {
            target.service_reap_receipt[0]
        } else {
            target.address_space.identity().generation
        };
        if generation != frame.rdx || target.service_reap_watcher != Some(watcher) {
            return u64::MAX;
        }
        if frame.rsi == ::sunlight_ipc::demand::ACCOUNT_QUERY {
            if matches!(target.state, ProcessState::Finished | ProcessState::Reaped) {
                return u64::MAX;
            }
            let Some(hhdm) = crate::HHDM_REQ.response() else {
                return u64::MAX;
            };
            frame.r8 = target.cpu_runtime_ns;
            frame.r9 = unsafe {
                target
                    .address_space
                    .count_user_pages(VirtAddr::new(hhdm.offset))
            } as u64;
            frame.r10 = target
                .mapped_shared
                .iter()
                .map(|(_, _, size)| size.div_ceil(4096) as u64)
                .sum();
            frame.r12 = crate::PMM.lock().free_page_count() as u64;
            return 0;
        }
        if frame.rsi == ::sunlight_ipc::demand::REAP_RELEASE {
            if target.state != ProcessState::Reaped || target.exit_cleanup_pending {
                return u64::MAX;
            }
            let process = ::sunlight_ipc::supervision::Identity {
                pid: target_pid as u64,
                generation: frame.rdx,
            };
            let manager = ::sunlight_ipc::supervision::Identity {
                pid: watcher.0 as u64,
                generation: watcher.1,
            };
            if !sched.supervision.release(manager, process) {
                return u64::MAX;
            }
            sched
                .processes
                .iter_mut()
                .find(|p| p.pid == target_pid)
                .expect("validated receipt")
                .service_reap_watcher = None;
            return 0;
        }
        frame.r8 = target.service_reap_receipt[1];
        frame.r9 = target.service_reap_receipt[2];
        frame.r10 = target.service_reap_receipt[3];
        frame.r12 = target.exit_code as u64;
        return match target.state {
            ProcessState::Reaped if !target.exit_cleanup_pending => 2,
            ProcessState::Finished | ProcessState::Reaped => 1,
            _ => 0,
        };
    }
    if !caller.trusted_session_service && !sched.active_manager(caller) {
        // UAC may inspect only the authenticated synchronous request it is
        // servicing. An arbitrary GUI cannot query or supply caller credentials.
        if !caller.trusted_auth_broker {
            return u64::MAX;
        }
        let Some(target) = sched.processes.iter().find(|p| p.pid == target_pid) else {
            return u64::MAX;
        };
        if !crate::ipc::reply_target_matches_pending_request(
            target_pid,
            target.foreground.incarnation,
            target.pending_call,
            caller.ipc_reply_target,
        ) {
            return u64::MAX;
        }
    }
    let Some(target) = sched.processes.iter().find(|process| {
        process.pid == target_pid
            && !matches!(process.state, ProcessState::Finished | ProcessState::Reaped)
    }) else {
        return u64::MAX;
    };
    frame.r8 = target.pid as u64;
    frame.r9 = target.address_space.identity().generation;
    target.uid as u64 | ((target.gid as u64) << 32)
}

/// Decode a path from the first 4 IPC words (32 bytes max).
fn decode_path_from_words(words: &[u64; 8]) -> alloc::string::String {
    let mut bytes = [0u8; 32];
    for i in 0..4 {
        bytes[i * 8..i * 8 + 8].copy_from_slice(&words[i].to_le_bytes());
    }
    let len = bytes.iter().position(|&b| b == 0).unwrap_or(32);
    // SAFETY: path bytes are ASCII from the caller.
    unsafe { alloc::string::String::from_utf8_unchecked(bytes[..len].to_vec()) }
}

fn ipc_reply(frame: &mut SyscallFrame) -> u64 {
    let reply = IpcMsg::from_registers(frame);
    let mut sched = crate::sched::SCHEDULER.lock();
    let server_pid = sched.current_process().pid;
    let endpoint_id = sched
        .current_process()
        .ipc_reply_target
        .map(|target| target.endpoint_id)
        .unwrap_or(0);
    let mut caps = crate::capability::CAP_BROKER.lock();
    crate::ipc::with_shard(endpoint_id, |bus| {
        match crate::ipc::handle_ipc_reply(server_pid, reply, &mut sched, &mut caps, bus) {
            Ok(()) => 0,
            Err(e) => e as u64,
        }
    })
}

fn ipc_defer_reply() -> u64 {
    let mut sched = crate::sched::SCHEDULER.lock();
    let server_pid = sched.current_process().pid;
    match crate::ipc::defer_current_reply(server_pid, &mut sched) {
        Ok(token) => token,
        Err(error) => error as u64,
    }
}

fn ipc_complete_deferred_reply(frame: &mut SyscallFrame) -> u64 {
    let token = frame.rsi;
    let reply = IpcMsg::from_registers(frame);
    #[cfg(all(debug_assertions, feature = "fastlane_hybrid_lifecycle_test"))]
    let (mut sched, hybrid_selected) = crate::capability::hybrid_race::acquire(token);
    #[cfg(feature = "authenticated_completion_exit_test")]
    let (mut sched, exit_selected) = crate::capability::completion_exit::acquire(
        crate::capability::completion_exit::COMPLETE,
        token,
    );
    #[cfg(all(
        feature = "authenticated_completion_race_test",
        not(feature = "authenticated_completion_exit_test")
    ))]
    let (mut sched, race_selected) = crate::capability::completion_race::acquire(
        crate::capability::completion_race::COMPLETE,
        token,
    );
    #[cfg(not(any(
        feature = "authenticated_completion_race_test",
        feature = "authenticated_completion_exit_test",
        feature = "fastlane_hybrid_lifecycle_test"
    )))]
    let mut sched = crate::sched::SCHEDULER.lock();
    let server_pid = sched.current_process().pid;
    let result = (|| {
        let endpoint_id = match crate::ipc::deferred_reply_endpoint(server_pid, token, &sched) {
            Ok(endpoint_id) => endpoint_id,
            Err(error) => return error as u64,
        };
        let mut caps = crate::capability::CAP_BROKER.lock();
        crate::ipc::with_shard(
            endpoint_id,
            |bus| match crate::ipc::complete_deferred_reply(
                server_pid, token, reply, &mut sched, &mut caps, bus,
            ) {
                Ok(()) => 0,
                Err(error) => error as u64,
            },
        )
    })();
    #[cfg(all(debug_assertions, feature = "fastlane_hybrid_lifecycle_test"))]
    crate::capability::hybrid_race::finished(hybrid_selected, result, token, &mut sched);
    #[cfg(all(
        feature = "authenticated_completion_race_test",
        not(feature = "authenticated_completion_exit_test")
    ))]
    crate::capability::completion_race::finished(
        crate::capability::completion_race::COMPLETE,
        race_selected,
        &sched,
        result,
    );
    #[cfg(feature = "authenticated_completion_exit_test")]
    crate::capability::completion_exit::finished(
        crate::capability::completion_exit::COMPLETE,
        exit_selected,
        &sched,
        result,
    );
    result
}

fn ipc_deferred_reply_is_live(token: u64) -> u64 {
    let sched = crate::sched::SCHEDULER.lock();
    let server_pid = sched.current_process().pid;
    u64::from(crate::ipc::deferred_reply_is_live(
        server_pid, token, &sched,
    ))
}

fn ipc_reply_wait(frame: &mut SyscallFrame) -> u64 {
    let endpoint_token = CapabilityToken(frame.rsi);
    let reply = IpcMsg::from_registers(frame);
    let mut sched = crate::sched::SCHEDULER.lock();
    let mut caps = crate::capability::CAP_BROKER.lock();
    let server_pid = sched.current_process().pid;
    let endpoint_id = match caps.token_owner(endpoint_token, CapabilityRights::RECV_ONLY) {
        Ok((id, owner_pid)) if owner_pid == server_pid => id,
        _ => {
            if caps
                .check(endpoint_token, CapabilityRights::SEND_ONLY)
                .is_ok()
            {
                crate::ipc::note_send_only_management_reject();
            }
            return IpcError::InvalidCapability as u64;
        }
    };
    crate::ipc::with_shard(endpoint_id, |bus| {
        match crate::ipc::handle_ipc_reply_wait(
            server_pid,
            endpoint_id,
            reply,
            &mut sched,
            &mut caps,
            bus,
        ) {
            Ok(next) => {
                next.to_registers(frame);
                0
            }
            Err(IpcError::WouldBlock) => {
                sched::request_reschedule();
                IpcError::WouldBlock as u64
            }
            Err(e) => e as u64,
        }
    })
}

fn ipc_recv(frame: &mut SyscallFrame) -> u64 {
    let endpoint_token = CapabilityToken(frame.rsi);
    let mut sched = crate::sched::SCHEDULER.lock();
    let caps = crate::capability::CAP_BROKER.lock();
    let receiver_pid = sched.current_process().pid;
    let endpoint_id = match caps.token_owner(endpoint_token, CapabilityRights::RECV_ONLY) {
        Ok((id, owner_pid)) if owner_pid == receiver_pid => id,
        _ => {
            if caps
                .check(endpoint_token, CapabilityRights::SEND_ONLY)
                .is_ok()
            {
                crate::ipc::note_send_only_management_reject();
            }
            crate::ipc::clear_next_ipc_deadline(receiver_pid, &mut sched);
            return IpcError::InvalidCapability as u64;
        }
    };
    crate::ipc::with_shard(endpoint_id, |bus| {
        match crate::ipc::handle_ipc_recv(receiver_pid, endpoint_id, &mut sched, bus) {
            Ok(msg) => {
                msg.to_registers(frame);
                0
            }
            Err(IpcError::WouldBlock) => {
                #[cfg(feature = "ipc_park_experiment")]
                sched::request_park_after_sysret();
                #[cfg(not(feature = "ipc_park_experiment"))]
                sched::request_reschedule();
                IpcError::WouldBlock as u64
            }
            Err(e) => e as u64,
        }
    })
}

fn ipc_recv_until(frame: &mut SyscallFrame) -> u64 {
    use ::sunlight_ipc::IpcReceiveError;
    use crate::{capability::CapError, sched::deadline::Deadline};

    #[cfg(feature = "time_hr_smp_test")]
    let begin = sched::hr_trace::stamp();
    let mut sched = sched::SCHEDULER.lock();
    let Some(slot) = sched.current_process_index() else {
        return IpcReceiveError::Unavailable as u64;
    };
    #[cfg(feature = "time_hr_smp_test")]
    {
        let task = &mut sched.processes[slot];
        if task.absolute_receive.is_none() {
            let dispatches = task.absolute_receive_trace[23];
            task.absolute_receive_trace = [0; 24];
            task.absolute_receive_trace[23] = dispatches;
        }
        task.absolute_receive_trace[0] += 1;
    }
    let task = &sched.processes[slot];
    if task.is_exiting() {
        return IpcReceiveError::Cancelled as u64;
    }
    let token = CapabilityToken(frame.rsi);
    let Some(deadline) = Deadline::absolute(frame.rdi) else {
        return IpcReceiveError::InvalidArgument as u64;
    };
    let result = if let Some(wait) = task.absolute_receive {
        if wait.token != token.0 || wait.deadline != deadline {
            return IpcReceiveError::InvalidArgument as u64;
        }
        if wait.result.is_some() {
            #[cfg(feature = "time_hr_smp_test")]
            {
                sched.hr06a_waits[6] += 1;
                sched.processes[slot].absolute_receive_trace[6] = super::shadow_clock::monotonic_now_ns();
            }
            sched.processes[slot].absolute_receive = None;
        }
        wait.result
    } else {
        let caps = crate::capability::CAP_BROKER.lock();
        let endpoint = match caps.token_owner(token, CapabilityRights::RECV_ONLY) {
            Ok((id, owner)) if owner == task.pid => id,
            Err(CapError::EndpointNotFound) => return IpcReceiveError::EndpointNotFound as u64,
            _ => return IpcReceiveError::InvalidCapability as u64,
        };
        if task.ipc_reply_target.is_some()
            || task.pending_call.is_some()
            || task.ipc_call_outcome.is_some()
            || task.pending_reply_wait.is_some()
            || task.ipc_recv_deadline.is_some()
            || task.ipc_recv_timeout.is_some()
            || task.ipc_next_deadline_tick.is_some()
        {
            return IpcReceiveError::InvalidArgument as u64;
        }
        crate::ipc::with_shard(endpoint, |bus| {
            if let Some(msg) = crate::ipc::take_absolute_receive_message(&mut sched, slot, endpoint, bus) {
                Some(Ok(msg))
            } else if deadline.due(super::shadow_clock::monotonic_now_ns()) {
                Some(Err(IpcReceiveError::Timeout))
            } else {
                sched.register_absolute_receive(slot, token.0, endpoint, deadline).err().map(Err)
            }
        })
    };
    #[cfg(feature = "time_hr_smp_test")]
    {
        sched.processes[slot].absolute_receive_trace[20] = sched::hr_trace::stamp() - begin;
    }
    match result {
        Some(Ok(message)) => {
            message.to_registers(frame);
            0
        }
        Some(Err(error)) => error as u64,
        None => {
            frame.rcx = frame.rcx.saturating_sub(2);
            sched::request_park_after_sysret();
            #[cfg(feature = "time_hr_oneshot")]
            {
                drop(sched);
                super::clock_event::notify();
            }
            ::sunlight_ipc::SunlightSyscall::IpcRecvUntil as u64
        }
    }
}

fn ipc_try_recv(frame: &mut SyscallFrame) -> u64 {
    let endpoint_token = CapabilityToken(frame.rsi);
    let mut sched = crate::sched::SCHEDULER.lock();
    let caps = crate::capability::CAP_BROKER.lock();
    let receiver_pid = sched.current_process().pid;
    let endpoint_id = match caps.token_owner(endpoint_token, CapabilityRights::RECV_ONLY) {
        Ok((id, owner_pid)) if owner_pid == receiver_pid => id,
        _ => return IpcError::InvalidCapability as u64,
    };
    crate::ipc::with_shard(endpoint_id, |bus| {
        match crate::ipc::handle_ipc_try_recv(receiver_pid, endpoint_id, &mut sched, bus) {
            Ok(message) => {
                message.to_registers(frame);
                0
            }
            Err(error) => error as u64,
        }
    })
}

fn ipc_notify_send(_token: u64) -> u64 {
    0
}

fn ipc_notify_wait(_endpoint_token: u64) -> u64 {
    sched::with_scheduler(|s| {
        // Phase 1 + 4: charge + penalize quick block/yield patterns
        s.account_and_apply_churn_penalty();
        if let Some(idx) = s.current_process_index() {
            s.set_state(idx, ProcessState::BlockedOnIpc);
        }
        s.current_process_mut().block_start_tick = s.global_tick;
    });
    sched::request_reschedule();
    IpcError::WouldBlock as u64
}

fn ipc_cancel() -> u64 {
    #[cfg(feature = "authenticated_completion_race_test")]
    let (mut sched, race_selected) =
        crate::capability::completion_race::acquire(crate::capability::completion_race::CANCEL, 0);
    #[cfg(not(feature = "authenticated_completion_race_test"))]
    let mut sched = crate::sched::SCHEDULER.lock();
    let caller_pid = sched.current_process().pid;

    let endpoint_id = sched.current_process().ipc_endpoint.unwrap_or(0);

    let mut caps = crate::capability::CAP_BROKER.lock();
    let result = crate::ipc::with_shard(endpoint_id, |bus| {
        match crate::ipc::handle_ipc_cancel(caller_pid, &mut sched, &mut caps, bus) {
            Ok(()) => 0,
            Err(e) => e as u64,
        }
    });
    #[cfg(feature = "authenticated_completion_race_test")]
    crate::capability::completion_race::finished(
        crate::capability::completion_race::CANCEL,
        race_selected,
        &sched,
        result,
    );
    result
}

fn ipc_set_deadline(absolute_deadline_ms: u64) -> u64 {
    let deadline_tick = absolute_deadline_ms
        .saturating_mul(crate::timekeeping::TICK_HZ)
        .saturating_add(999)
        / 1000;
    let mut sched = crate::sched::SCHEDULER.lock();
    let caller_pid = sched.current_process().pid;
    match crate::ipc::arm_ipc_deadline(caller_pid, deadline_tick, &mut sched) {
        Ok(()) => 0,
        Err(error) => error as u64,
    }
}

fn endpoint_create() -> u64 {
    let sched = crate::sched::SCHEDULER.lock();
    let process = sched.current_process();
    if process.is_exiting() {
        return 0;
    }
    let mut caps = crate::capability::CAP_BROKER.lock();
    caps.create_endpoint(process.pid)
        .map_or(0, |(_id, token)| {
            #[cfg(feature = "gpu-comp-settlement")]
            if process.service_identity == ::sunlight_ipc::service_identity::GPU_COMP {
                caps.trace_gpu_endpoint(_id, process.address_space.identity().generation, token);
            }
            token.0
        })
}

/// Derive a public SEND_ONLY capability from an endpoint owner token.
///
/// `endpoint_create` returns the owner (SEND_RECV) capability. Callers that
/// need a shareable send handle (nameserver clients, lock-session authority)
/// use this to mint a SEND_ONLY derivation — same pattern as nameserver GRANT.
///
/// The special `INIT_NAMESERVER_ENDPOINT` constant resolves PID 1's nameserver
/// endpoint when the process does not yet hold a concrete owner token.
fn endpoint_bind(token: u64) -> u64 {
    let mut caps = crate::capability::CAP_BROKER.lock();
    let source = if token == INIT_NAMESERVER_ENDPOINT as u64 {
        let Some(owner) = caps.token_for_owner_endpoint(1, CapabilityRights::SEND_RECV) else {
            return 0;
        };
        owner
    } else {
        CapabilityToken(token)
    };
    match caps.derive(source, CapabilityRights::SEND_ONLY) {
        Ok(cap) => cap.0,
        Err(_) => {
            // Reject re-binding an already-public SEND_ONLY handle (no escalation).
            if caps.check(source, CapabilityRights::SEND_ONLY).is_ok() {
                crate::ipc::note_send_only_management_reject();
            }
            0
        }
    }
}

/// PID 1-only liveness query used for lazy nameserver registry cleanup.
fn nameserver_endpoint_validate(token: u64, endpoint_id: u64, generation: u64) -> u64 {
    let sched = crate::sched::SCHEDULER.lock();
    let caller = sched.current_process();
    // Manager mode: endpoint_id is the expected PID; generation is supplied
    // from the kernel spawn reply. Never trust the service's claimed identity.
    if sched.active_manager(caller) && generation != 0 {
        let Some(process) = sched.processes.iter().find(|p| {
            p.pid as u64 == endpoint_id
                && p.address_space.identity().generation == generation
                && !matches!(p.state, ProcessState::Finished | ProcessState::Reaped)
        }) else {
            return 0;
        };
        let caps = crate::capability::CAP_BROKER.lock();
        return match caps.token_owner(CapabilityToken(token), CapabilityRights::SEND) {
            Ok((id, owner)) if owner == process.pid => id as u64 + 1,
            _ => 0,
        };
    }
    let caller_pid = caller.pid;
    if caller_pid != 1 || endpoint_id > u32::MAX as u64 {
        return 0;
    }
    let caps = crate::capability::CAP_BROKER.lock();
    u64::from(caps.endpoint_is_live(CapabilityToken(token), endpoint_id as u32))
}

fn nameserver_diagnostic_event(event: u64) -> u64 {
    let caller_pid = sched::with_scheduler(|sched| sched.current_process().pid);
    if caller_pid != 1 {
        return IpcError::InvalidCapability as u64;
    }
    crate::ipc::note_nameserver_diagnostic(event);
    0
}

fn endpoint_destroy(token: u64) -> u64 {
    let mut sched = crate::sched::SCHEDULER.lock();
    let Some(slot) = sched.current_process_index() else {
        return IpcError::InvalidCapability as u64;
    };
    destroy_owned_endpoint(&mut sched, slot, token)
}

fn destroy_owned_endpoint(sched: &mut sched::Scheduler, slot: usize, token: u64) -> u64 {
    #[cfg(feature = "time_hr_smp_test")]
    let start = sched::hr_trace::stamp();
    let caller_pid = sched.processes[slot].pid;
    let owner = crate::ipc::vfs_process_identity(&sched.processes[slot]);
    let endpoint_id = {
        let mut caps = crate::capability::CAP_BROKER.lock();
        match caps.destroy_endpoint(caller_pid, CapabilityToken(token)) {
            Ok(endpoint_id) => endpoint_id,
            Err(_) => {
                if caps
                    .check(CapabilityToken(token), CapabilityRights::SEND_ONLY)
                    .is_ok()
                {
                    crate::ipc::note_send_only_management_reject();
                }
                return IpcError::InvalidCapability as u64;
            }
        }
    };
    #[cfg(feature = "time_hr_smp_test")]
    let capabilities = sched::hr_trace::stamp();
    crate::ipc::retire_vfs_endpoint(endpoint_id, owner);
    crate::arch::x86_64::keyboard::unregister_kbd_endpoint(endpoint_id);
    crate::arch::x86_64::mouse::unregister_mouse_endpoint(endpoint_id);
    #[cfg(feature = "time_hr_smp_test")]
    let mut fifo = [0, 0];
    let calls = crate::ipc::with_shard(endpoint_id, |bus| {
        #[cfg(feature = "time_hr_smp_test")]
        let (count, start) = (bus.pending_count(endpoint_id), sched::hr_trace::stamp());
        let calls = bus.remove_endpoint(endpoint_id);
        #[cfg(feature = "time_hr_smp_test")]
        {
            fifo = [count as u64, sched::hr_trace::stamp() - start];
        }
        calls
    });
    #[cfg(feature = "time_hr_smp_test")]
    let peers = sched::hr_trace::stamp();
    crate::ipc::finish_peer_closed_calls(endpoint_id, calls, sched);
    #[cfg(feature = "time_hr_smp_test")]
    {
        let end = sched::hr_trace::stamp();
        sched.processes[slot].hr06a_close = [fifo[0], fifo[1], capabilities - start, end - peers, end - start];
    }
    0
}

/// Syscall: ProcessExit
/// rdi = exit code
fn process_exit(code: i32) -> ! {
    process_exit_scoped(code, false)
}

fn native_thread_exit(code: i32) -> ! {
    process_exit_scoped(code, true)
}

fn process_exit_scoped(code: i32, thread_only: bool) -> ! {
    #[cfg(feature = "authenticated_completion_exit_test")]
    crate::capability::completion_exit::exit_syscall(code);
    #[cfg(all(debug_assertions, feature = "pin_release_test"))]
    sched::pin_release_test::exited(code);
    #[cfg(all(debug_assertions, feature = "remote_wake_test"))]
    let fixture_pid = sched::SCHEDULER.lock().current_pid();
    let kstack_top = if thread_only {
        sched::finish_current_thread(code, "exit")
    } else {
        sched::finish_current_process(code, "exit")
    };
    #[cfg(all(debug_assertions, feature = "pin_release_test"))]
    sched::pin_release_test::finished();
    #[cfg(all(debug_assertions, feature = "remote_wake_test"))]
    sched::remote_wake_test::exited(fixture_pid, code);
    sched::request_park_after_sysret();
    sched::flush_dispatch_notifications();

    // Retire the private kernel continuation on the stable per-CPU idle
    // stack before releasing the physical outgoing-stack pin. Never resume.
    let handoff = sched::stack_handoff_slot();
    unsafe {
        core::arch::asm!(
            "mov rsp, {stack}",
            "xchg qword ptr [{handoff}], rax",
            "cmp qword ptr [{handoff} + 8], 0",
            "je 2f",
            "and rsp, -16",
            "call {release_wake}",
            "2:",
            "jmp {idle}",
            stack = in(reg) kstack_top,
            handoff = in(reg) handoff,
            in("rax") usize::MAX,
            idle = sym crate::sched::core_idle_entry,
            release_wake = sym crate::sched::pin_release_wake,
            options(noreturn)
        );
    }
}

/// Syscall: ProcessYield
fn process_yield() -> u64 {
    sched::with_scheduler(|s| {
        #[cfg(all(debug_assertions, feature = "syscall_stack_auth_test"))]
        crate::capability::gate::t1_progress(s);
        // Phase 1 + Phase 4: account + penalize extremely short voluntary yields
        s.account_and_apply_churn_penalty();
        if s.current_process().state == ProcessState::Running {
            s.current_process_mut().state = ProcessState::Ready;
        }
        // The timer path requeues the yielded task on its current core before
        // picking another task, preserving queue ownership for both RR and BORE.
        if crate::sched::SCHEDULER_MODE == crate::sched::SchedulerMode::Bore {
            // current is still the index; enqueue_once is idempotent and state-checked.
            // We don't have idx here easily, but enqueue via scheduler logic will happen on pick.
            // To be safe we can request reschedule; timer path handles queue hygiene.
        }
    });
    // Native IPC wait loops call ProcessYield after WouldBlock. Merely setting
    // the scheduler flag leaves them spinning until the next 10 ms timer tick,
    // which is a substantial part of a 1024-frame audio period (21.3 ms).
    // Deliver the existing reschedule IPI after SYSRET, when the saved frame
    // is in ring 3 and all scheduler locks have been released.
    sched::request_reschedule_after_sysret();
    0
}

/// Syscall: TtyStdinPush (23). tty_server forwards keyboard bytes to the
/// foreground app's stdin ring. rdi=tab, rsi=buf, rdx=len. Returns bytes pushed.
fn sys_tty_stdin_push(frame: &mut SyscallFrame) -> u64 {
    let tab = frame.rdi as usize;
    let len = (frame.rdx as usize).min(256);
    if len == 0 {
        return 0;
    }
    let mut kbuf = [0u8; 256];
    if let Err(error) = copy_from_user(frame.rsi, &mut kbuf[..len]) {
        return error;
    }
    let pushed = crate::process::tty_io::push_stdin(tab, &kbuf[..len]);
    if pushed != 0 {
        crate::sched::with_scheduler(|sched| sched.wake_linux_poll_tty(tab));
    }
    pushed as u64
}

/// Syscall: TtyStdoutPull (24). tty_server drains the foreground app's stdout
/// ring to render it. rdi=tab, rsi=buf, rdx=len. Returns bytes pulled.
fn sys_tty_stdout_pull(frame: &mut SyscallFrame) -> u64 {
    let tab = frame.rdi as usize;
    let len = (frame.rdx as usize).min(4096);
    if len == 0 {
        return 0;
    }
    let mut kbuf = [0u8; 4096];
    let n = crate::process::tty_io::pull_stdout(tab, &mut kbuf[..len]);
    if n > 0 {
        // Notify even if the subsequent user copy fails: space is already free.
        crate::sched::with_scheduler(|sched| sched.wake_tty_writers(tab));
        if let Err(error) = copy_to_user(frame.rsi, &kbuf[..n]) {
            return error;
        }
    }
    n as u64
}

/// Syscall: ProcessIsAlive (25). Non-reaping liveness probe. rdi=pid.
/// Returns 1 while the process/group lifetime remains live, else 0.
/// The trusted PTY broker may also pass rsi=publication incarnation to make
/// the check safe across PID reuse.
fn sys_process_is_alive(frame: &mut SyscallFrame) -> u64 {
    let pid = frame.rdi as usize;
    let sched = crate::sched::SCHEDULER.lock();
    let server = sched.current_process();
    let compositor = server.service_identity == ::sunlight_ipc::service_identity::GPU_COMP;
    let display_only = frame.rdx == ::sunlight_ipc::gpu_comp::CALLER + 1;
    if compositor && (display_only || frame.rdx == ::sunlight_ipc::gpu_comp::CALLER) {
        return sched.processes.iter().find(|peer| {
            peer.pid == pid && peer.process_lifetime_live() && (!display_only || peer.trusted_display_service)
                && crate::ipc::reply_target_matches_pending_request(
                    pid, peer.foreground.incarnation, peer.pending_call, server.ipc_reply_target,
                )
        }).map_or(0, |peer| peer.foreground.incarnation);
    }
    if frame.rsi != 0 && !server.trusted_pty_service && !compositor {
        return 0;
    }
    let alive = sched.processes.iter().any(|p| {
        p.pid == pid
            && p.process_lifetime_live()
            && (frame.rsi == 0 || p.foreground.incarnation == frame.rsi)
    });
    alive as u64
}

/// Syscall: ThreadSpawn (22)
/// rdi = trampoline entry point (userland thread_trampoline fn ptr)
/// rsi = aligned top of the thread's user stack
/// rdx = TLS base pointer (written to the new thread's FS_BASE MSR)
///
/// The two u64 values at [rsi+0] and [rsi+8] must be the actual function
/// pointer and argument; the kernel reads them and loads them into
/// RDI/RSI of the new thread's initial context so `thread_trampoline`
/// receives them as normal C arguments.
fn thread_spawn(frame: &mut SyscallFrame, shared_descriptors: bool) -> u64 {
    if crate::sched::with_scheduler(|s| s.current_process().trusted_service_manager) {
        return u64::MAX;
    }

    #[cfg(feature = "vfs_c2e_candidate")]
    {
        let mut sched = crate::sched::SCHEDULER.lock();
        if let Some(result) = crate::ipc::vfs_registration::worker::resume(frame, &mut sched) {
            return retry_worker_publication(frame, result, u64::MAX - 1);
        }
    }

    let current_cpu = crate::sched::current_cpu_id();
    let trampoline = frame.rdi;
    let user_stack_top = frame.rsi;
    let tls_ptr = frame.rdx;

    if crate::memory::user::UserAddress::new(trampoline).is_err()
        || crate::memory::user::UserAddress::new(user_stack_top).is_err()
        || crate::memory::user::UserAddress::new(tls_ptr).is_err()
    {
        return u64::MAX;
    }
    let mut startup = [0u8; 16];
    if let Err(error) = copy_from_user(user_stack_top, &mut startup) {
        return error;
    }
    let func = u64::from_ne_bytes(startup[..8].try_into().unwrap());
    let arg = u64::from_ne_bytes(startup[8..].try_into().unwrap());

    if crate::memory::user::UserAddress::new(func).is_err() {
        crate::serial_println!("[SYSCALL] thread_spawn: func not in user space");
        return u64::MAX;
    }

    #[cfg(all(debug_assertions, feature = "thread_lifecycle_race_test"))]
    crate::sched::t2r_fixture::enter();
    let mut sched = crate::sched::SCHEDULER.lock();


    #[cfg(all(debug_assertions, feature = "fastlane_channel_test"))]
    if sched.fastlane_vm_member() {
        return u64::MAX;
    }

    #[cfg(all(debug_assertions, feature = "thread_admission_test"))]
    let _fault = crate::sched::t2_fixture::begin(sched.current_process());
    let slot = match sched.reserve_thread_slot() {
        Ok(slot) => slot,
        Err(error) => {
            #[cfg(all(debug_assertions, feature = "thread_lifecycle_race_test"))]
            crate::sched::t2r_fixture::rejected(&sched, &error);
            let _ = error;
            return u64::MAX - 1; // native EAGAIN
        }
    };
    // Collect everything we need from the parent in one borrow scope so
    // we can release it before calling clone_boxed (which also borrows sched).
    let (
        parent_pid,
        shared_address_space,
        uid,
        gid,
        nice,
        env,
        caps,
        tty_tab,
        tty_generation,
        parent_name,
        parent_cwd,
        parent_service_restrictions,
    ) = {
        let p = sched.current_process();
        (
            p.pid,
            p.address_space.shared_handle(),
            p.uid,
            p.gid,
            p.nice,
            match crate::process::env::EnvMap::try_inherit(&p.env) {
                Ok(env) => env,
                Err(_) => return u64::MAX - 1,
            },
            match crate::process::thread_admission::try_copy(&p.capabilities) {
                Ok(caps) => caps,
                Err(_) => return u64::MAX - 1,
            },
            p.tty_tab,
            p.tty_generation,
            p.name,
            match crate::process::thread_admission::try_string(&p.cwd) {
                Ok(cwd) => cwd,
                Err(_) => return u64::MAX - 1,
            },
            p.service_lookup_restrictions,
        )
    };
    let shared_owner = sched.current_shared_process().pid;
    let thread_fd =
        match crate::process::fd_table::FdTable::try_thread_snapshot(if shared_descriptors {
            None
        } else {
            Some(&sched.current_shared_process().fd_table)
        }) {
            Ok(fd) => fd,
            Err(_) => return u64::MAX - 1,
        };
    let kernel_stack = match crate::process::try_kernel_stack() {
        Ok(stack) => stack,
        Err(_) => return u64::MAX - 1,
    };

    let Some(new_tid) = sched.next_process_pid() else {
        return u64::MAX - 1;
    };
    if u32::try_from(new_tid).is_err() {
        return u64::MAX - 1;
    }

    let name_len = parent_name.iter().position(|&b| b == 0).unwrap_or(32);
    let name_str = core::str::from_utf8(&parent_name[..name_len]).unwrap_or("thread");

    let mut thread = crate::process::Process::thread_with_resources(
        new_tid,
        parent_pid,
        name_str,
        shared_address_space,
        crate::process::ThreadResources {
            fd_table: thread_fd,
            env,
            uid,
            gid,
            nice,
            capabilities: caps,
            tty_tab,
            tty_generation,
            kernel_stack,
            cwd: parent_cwd,
        },
    );

    thread.system_allocation = sched.current_process().system_allocation;
    thread.account_membership = sched.current_process().account_membership;
    thread.native_thread = true;
    thread.capability_mode = sched.current_process().capability_mode;
    thread.native_shared_owner = shared_descriptors.then_some(shared_owner);
    thread.vfs_downloads_cwd = sched.current_shared_process().vfs_downloads_cwd;
    let parent = sched.current_process();
    thread.shared_quota_owner = Some(parent.shared_quota_owner.unwrap_or(
        crate::memory::shared_quota::ProcessIdentity {
            pid: parent.pid,
            incarnation: parent.foreground.incarnation,
        },
    ));
    // Borrower threads retain the parent's endpoint authorization boundary.
    thread.service_lookup_restrictions = parent_service_restrictions;
    // Set up the iretq frame: RIP = trampoline, RSP = user_stack_top,
    // then override RDI/RSI so the trampoline receives func and arg.
    thread.init_context(trampoline, user_stack_top);
    thread.set_initial_args(func, arg, 0, 0);
    unsafe { thread.fx_state.save() };
    thread.fs_base = tls_ptr;

    if crate::process::thread_admission::checkpoint("publication").is_err() {
        return u64::MAX - 1;
    }
    #[cfg(all(debug_assertions, feature = "thread_lifecycle_race_test"))]
    let current_cpu = crate::sched::t2r_fixture::placement(&sched, &mut thread, arg, current_cpu);
    #[cfg(all(debug_assertions, feature = "thread_migration_test"))]
    crate::sched::t3r_fixture::placement(&sched, &mut thread, arg);
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::placement(&sched, &mut thread, arg);
    if thread.account_membership.is_some_and(|reference| {
        !crate::capability::CAP_BROKER
            .lock()
            .session_allocation_live(reference, crate::timekeeping::global_ticks())
    }) {
        return u64::MAX - 1;
    }
    #[cfg(feature = "vfs_c2e_candidate")]
    {
        use crate::ipc::vfs_registration::worker::{self, Launch};
        match worker::required(&sched) {
            Err(_) => return u64::MAX - 1,
            Ok(false) if shared_descriptors => thread.vfs_shared_cwd_join_allowed = true,
            Ok(false) if (0..3).any(|fd| {
                thread.fd_table.get(fd).is_some_and(|entry| entry.handle.is_service())
            }) => return u64::MAX - 1,
            Ok(false) => {}
            Ok(true) => {
                let Some(hhdm) = crate::HHDM_REQ.response().map(|response| VirtAddr::new(response.offset))
                else {
                    return u64::MAX - 1;
                };
                let launch = Launch::new(frame, current_cpu, None, hhdm);
                return retry_worker_publication(frame, worker::stage(thread, slot, launch, &mut sched)
                    .map(|()| None), u64::MAX - 1);
            }
        }
    }
    let published = sched.publish_thread(slot, thread, current_cpu);
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::created(&sched, published, arg);
    #[cfg(all(debug_assertions, feature = "thread_migration_test"))]
    crate::sched::t3r_fixture::created(&sched, published, arg);
    #[cfg(all(debug_assertions, feature = "thread_lifecycle_race_test"))]
    crate::sched::t2r_fixture::committed(&sched, published);
    let _ = published;
    crate::sched::note_native_borrower_created();

    crate::serial_println!(
        "[SYSCALL] thread_spawn: parent={} tid={} trampoline={:#x}",
        parent_pid,
        new_tid,
        trampoline
    );
    new_tid as u64
}

fn sys_input_diagnostic(frame: &SyscallFrame) -> u64 {
    use ::sunlight_ipc::{input_diag as abi, service_identity as identity};
    if option_env!("SUNLIGHT_INPUT_DIAGNOSTICS") != Some("1") {
        return u64::MAX;
    }
    let operation = frame.rdi;
    let (source, tty) = {
        let scheduler = crate::sched::SCHEDULER.lock();
        let process = scheduler.current_process();
        let source = match frame.r10 {
            0 if process.service_identity == identity::USB_MOUSE => Some(abi::Source::Usb),
            1 if process.service_identity == identity::AUX_MOUSE => Some(abi::Source::Aux),
            2 if process.trusted_tty_session_service => Some(abi::Source::Route),
            3 if process.trusted_display_service => Some(abi::Source::Display),
            4 if process.service_identity == identity::VORTEX_SHELL => Some(abi::Source::Shell),
            _ => None,
        };
        (source, process.trusted_tty_session_service)
    };
    if operation == abi::EMIT {
        let Some(source) = source else { return u64::MAX };
        if !crate::input_diag::enabled(source) {
            return 0;
        }
        let mut bytes = [0; 256];
        let length = (frame.rdx as usize).min(bytes.len());
        if copy_from_user(frame.rsi, &mut bytes[..length]).is_err() {
            return u64::MAX;
        }
        let Ok(line) = core::str::from_utf8(&bytes[..length]) else { return u64::MAX };
        crate::input_diag::record(source, format_args!("{line}"));
        return 0;
    }
    if !tty {
        return u64::MAX;
    }
    if operation == abi::READ {
        let mut line = abi::Line::new();
        if !crate::input_diag::read(frame.r10, &mut line)
            || line.as_str().len() as u64 > frame.rdx
            || copy_to_user(frame.rsi, line.as_str().as_bytes()).is_err()
        {
            return u64::MAX;
        }
        return line.as_str().len() as u64;
    }
    if operation > abi::FREEZE || frame.rdx != core::mem::size_of::<abi::Status>() as u64 {
        return u64::MAX;
    }
    let status = crate::input_diag::manage(operation);
    let mut bytes = [0; 32];
    for (word, value) in bytes.chunks_exact_mut(8).zip([
        status.session, status.records, status.dropped, status.flags,
    ]) {
        word.copy_from_slice(&value.to_le_bytes());
    }
    if copy_to_user(frame.rsi, &bytes).is_err() { u64::MAX } else { 0 }
}

/// Syscall: DebugLog
/// rdi = pointer to string in user space
/// rsi = length
fn debug_log(ptr: u64, len: u64) -> u64 {
    if ptr == 0 || len == 0 {
        return 0;
    }
    let mut bytes = [0u8; 256];
    let copy_len = (len as usize).min(bytes.len());
    if copy_from_user(ptr, &mut bytes[..copy_len]).is_err() {
        return IpcError::InvalidArgument as u64;
    }

    // Print valid UTF-8 prefix
    if let Ok(s) = core::str::from_utf8(&bytes[..copy_len]) {
        #[cfg(feature = "boot_resources")]
        match s.trim_end_matches('\n') {
            "[SunlightOS] Phase 3.0 OK" => crate::boot_resources::checkpoint("phase-3"),
            "[init] VFS namespace ready before service spawn" => {
                crate::boot_resources::checkpoint("namespace");
            }
            "[SESSION-CONFIG] ELIGIBLE_BUNDLES PASS" => {
                crate::boot_resources::checkpoint("session-bundles");
            }
            "[SESSION-CONFIG] SERVICE_READY PASS" => {
                crate::boot_resources::checkpoint("session-ready");
            }
            "[DOC-HEAP] ready" => crate::boot_resources::checkpoint("doc-ready"),
            "[DOC-HEAP] idle" => crate::boot_resources::checkpoint("doc-idle"),
            "[DOC-HEAP] rpc" => crate::boot_resources::checkpoint("doc-rpc"),
            "[DOC-HEAP] recovered" => crate::boot_resources::checkpoint("doc-recovered"),
            #[cfg(feature = "main_stack_census")]
            line if line.starts_with("[TLS-HEAP] stage=reply") && line.contains(" sessions=2 ") => {
                crate::boot_resources::checkpoint("tls-overlap");
            }
            _ => {}
        }
        if cfg!(debug_assertions)
            && option_env!("SUNLIGHT_PROC02_REGISTRY_TRACE").is_some()
            && matches!(s, "[PROC-REG] before" | "[PROC-REG] after")
        {
            let sched = crate::sched::SCHEDULER.lock();
            crate::serial_println!(
                "{} observer={} slots={}",
                s, sched.current_process().pid, sched.processes.len()
            );
            for process in &sched.processes {
                crate::serial_println!(
                    "[PROC-REG] pid={} ppid={} name={:?} compat={} tgid={:?} native_owner={} user={} live={} exiting={} uid={} scope={} owned={} session_owner={} tab={:?} tty_gen={} incarnation={} parent_gen={} vm={}",
                    process.pid, process.ppid, process.name_str(), process.is_linux_compat(),
                    process.linux_tgid, process.native_group_owner(), process.user_stack_top != 0,
                    process.process_lifetime_live(), process.is_exiting(), process.uid,
                    process.foreground.execution(), process.foreground.owned,
                    process.foreground.session_owner, process.tty_tab, process.tty_generation,
                    process.foreground.incarnation, process.foreground.parent_generation,
                    process.address_space.identity().generation
                );
            }
            crate::serial_println!("[PROC-REG] end");
        }
        #[cfg(all(debug_assertions, feature = "quota_lifecycle_test"))]
        if let Some(value) = crate::memory::quota_lifecycle::query(s) {
            return value;
        }
        #[cfg(all(debug_assertions, feature = "session_launch_test"))]
        if s == "[SL41] observe" {
            let sched = crate::sched::SCHEDULER.lock();
            let p = sched.current_process();
            let Some(reference) = p.account_membership else {
                return 0;
            };
            let live = crate::capability::CAP_BROKER
                .lock()
                .session_allocation_live(reference, crate::timekeeping::global_ticks());
            let owner =
                p.shared_quota_owner
                    .unwrap_or(crate::memory::shared_quota::ProcessIdentity {
                        pid: p.pid,
                        incarnation: p.foreground.incarnation,
                    });
            crate::serial_println!("[SL41] event=userspace pid={} incarnation={} vm={} session={} epoch={} owner={} owner_incarnation={} live={}",
                p.pid, p.foreground.incarnation, p.address_space.identity().generation,
                reference.id, reference.epoch, owner.pid, owner.incarnation, u8::from(live));
            return u64::from(live);
        }

        #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
        if let Some(result) = crate::sched::t4a_fixture::query(s) {
            return result;
        }
        #[cfg(all(debug_assertions, feature = "thread_migration_test"))]
        if let Some(result) = crate::sched::t3r_fixture::query(s) {
            return result;
        }
        #[cfg(all(debug_assertions, feature = "thread_lifecycle_race_test"))]
        if let Some(result) = crate::sched::t2r_fixture::query(s) {
            return result;
        }
        #[cfg(all(debug_assertions, feature = "thread_admission_test"))]
        if let Some(result) = crate::sched::t2_fixture::query(s) {
            return result;
        }
        #[cfg(feature = "authenticated_completion_exit_test")]
        if let Some(result) = crate::capability::completion_exit::query(s) {
            return result;
        }
        #[cfg(feature = "authenticated_completion_race_test")]
        if let Some(result) = crate::capability::completion_race::query(s) {
            return result;
        }
        #[cfg(feature = "authenticated_cancel_test")]
        if let Some(observation) = crate::capability::exec_retirement_trace::cancel_query(s) {
            return observation;
        }
        #[cfg(feature = "authenticated_exec_test")]
        crate::capability::exec_retirement_trace::observe(s);
        #[cfg(feature = "authenticated_cancel_test")]
        crate::capability::exec_retirement_trace::cancel_observe(s);
        #[cfg(all(debug_assertions, feature = "authenticated_reply_test"))]
        crate::ipc::authenticated_reply_test::observation(s);
        #[cfg(feature = "native_session_h4_test")]
        crate::capability::session_h4::observation(s);
        #[cfg(feature = "native_session_race_test")]
        if let Some(observation) = crate::capability::session_race::n4_query(s) {
            return observation;
        }
        #[cfg(feature = "native_session_race_test")]
        if s.starts_with("[SESSION-E3-CLIENT] ")
            && (s.contains("checkpoint=fixture-complete") || s.contains("checkpoint=FAIL"))
        {
            crate::capability::session_h3_trace::dump();
        }
        crate::serial_println!("{}", s);
        if cfg!(debug_assertions)
            && option_env!("SUNLIGHT_APP_OBSERVE") == Some("1")
            && (s.starts_with("[DESKTOP-OBS] ") || s.starts_with("[SESSION-OBS] "))
        {
            let sched = crate::sched::SCHEDULER.lock();
            let source = sched.current_process();
            if source.trusted_display_service && s.starts_with("[DESKTOP-OBS] ") {
                sched.trace_application_accounts("display");
            } else if source.trusted_session_service && s.starts_with("[SESSION-OBS] ") {
                sched.trace_application_accounts("sessiond");
            }
        }
    } else {
        crate::serial_println!("[SYSCALL] DebugLog: invalid UTF-8");
    }
    0
}

/// A self-IPI may arrive after another userspace instruction or SYSCALL.
/// Replay only the registered WAIT, preserving its args and original deadline,
/// until the serialized terminal event has detached it. No lock is held here.
fn replay_futex_wait(frame: &mut SyscallFrame, syscall: u64) -> u64 {
    frame.rcx = frame.rcx.saturating_sub(2);
    sched::request_reschedule_after_sysret();
    syscall
}

/// Native private-address-space futex. Compare and registration are serialized
/// with wake and VM mutation. Spurious wakeups are permitted; userspace loops.
/// WAIT: rdi=u32 pointer, rsi=0, rdx=expected, r10=absolute monotonic ns
/// (u64::MAX means indefinite). WAKE: rsi=1, rdx=maximum wake count.
/// RESULT: rsi=2, consume this thread's completed WAIT result (0=wake, 2=timeout).
fn sys_native_futex(frame: &mut SyscallFrame) -> u64 {
    let address = frame.rdi;
    if address & 3 != 0 || frame.rsi > 2 {
        return u64::MAX - 5;
    }
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::point(address, frame.rsi, 0);
    let mut sched = crate::sched::SCHEDULER.lock();
    if sched.current_process().is_exiting() {
        return ERR_EINVAL;
    }
    if frame.rsi == 2 {
        // Consume only this thread's completed wait. Do not revalidate memory:
        // a committed unmap may itself have completed the registration.
        let process = sched.current_process_mut();
        return match process.native_futex_result {
            Some((word, result)) if word == address => {
                process.native_futex_result = None;
                result
            }
            _ => {
                #[cfg(all(debug_assertions, feature = "futex_lifecycle_diag"))]
                crate::serial_println!("[T4B-DIAG] missing-result cpu={} tid={} inc={} state={:?} address={:#x} wait={:?} deadline={:?} receipt={:?}",crate::sched::current_cpu_id(),process.pid,process.foreground.incarnation,process.state,address,process.native_futex_wait,process.native_futex_deadline,process.native_futex_result);
                ERR_EINVAL
            }
        };
    }
    if frame.rsi == 0 {
        let process = sched.current_process_mut();
        if process.futex_return_pending == Some((address, false)) {
            if process.native_futex_wait.is_none() {
                process.futex_return_pending = None;
                return 0;
            }
            drop(sched);
            return replay_futex_wait(frame, 155);
        }
        process.native_futex_result = None;
    }
    let Some(hhdm) = crate::HHDM_REQ.response().map(|r| VirtAddr::new(r.offset)) else {
        return u64::MAX;
    };
    let process = sched.current_process();
    let value = match crate::memory::user::read_process_futex_u32(process, hhdm, address) {
        Ok(value) => value,
        Err(error) => {
            #[cfg(all(debug_assertions, feature = "futex_lifecycle_diag"))]
            crate::serial_println!(
                "[T4B-DIAG] invalid-word cpu={} tid={} inc={} op={} address={:#x} error={:?}",
                crate::sched::current_cpu_id(),
                process.pid,
                process.foreground.incarnation,
                frame.rsi,
                address,
                error
            );
            let _ = error;
            return u64::MAX - 5;
        }
    };
    let identity = process.address_space.identity();
    if frame.rsi == 1 {
        let woken = sched.wake_native_futex(identity, address, frame.rdx as usize) as u64;
        #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
        crate::sched::t4a_fixture::wake_done(address, woken);
        return woken;
    }
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::point(address, frame.rsi, 1);
    if value != frame.rdx as u32 {
        return 1;
    }
    let deadline = frame.r10;
    if deadline != u64::MAX && deadline <= crate::timekeeping::monotonic_ns() {
        return 2;
    }
    let idx = sched.current_process_index().unwrap_or(0);
    sched.processes[idx].futex_return_pending = Some((address, false));
    sched.processes[idx].native_futex_wait = Some(address);
    sched.processes[idx].native_futex_deadline = (deadline != u64::MAX).then_some(deadline);
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::registered(&sched.processes[idx]);
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::point(address, frame.rsi, 2);
    sched.set_state(idx, ProcessState::BlockedOnIo);
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::point(address, frame.rsi, 3);
    drop(sched);
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::point(address, frame.rsi, 4);
    replay_futex_wait(frame, 155)
}

/// Only report completion once the thread no longer executes on any core.
/// If its slot has already been reused, the old monotonically increasing TID
/// is also quiescent. VM identity prevents probing another process's threads.
fn sys_native_thread_reaped(frame: &SyscallFrame) -> u64 {
    let sched = crate::sched::SCHEDULER.lock();
    let identity = sched.current_process().address_space.identity();
    #[cfg(feature = "native_c_guest")]
    sched.trace_native_owner_handoff(frame.rdi as usize);
    match sched.processes.iter().find(|p| p.pid == frame.rdi as usize) {
        Some(p) if !p.native_thread || p.address_space.identity() != identity => u64::MAX,
        Some(p) => u64::from(p.state == ProcessState::Reaped),
        None => 1,
    }
}

fn sys_native_exit_group(code: i32) -> ! {
    process_exit(code)
}

// ---------------------------------------------------------------------------
// Phase 4: Process management syscalls
// ---------------------------------------------------------------------------

/// Syscall: Fork (30)
/// Returns: child_pid (parent), 0 (child)
fn sys_fork(_frame: &mut SyscallFrame) -> u64 {
    crate::memory::security::note_unsafe_fork_rejected();
    if crate::sched::with_scheduler(|sched| sched.current_process().is_linux_compat()) {
        linux_errno(38)
    } else {
        u64::MAX
    }
}

fn reject_linux_address_space_duplication(operation: &str) -> u64 {
    crate::memory::security::note_unsafe_fork_rejected();
    crate::serial_println!("[MM-0] rejected unsafe Linux {}", operation);
    linux_errno(38)
}

#[cfg(feature = "vfs_c2e_candidate")]
fn retry_worker_publication(
    frame: &mut SyscallFrame,
    result: Result<Option<usize>, crate::ipc::vfs_registration::spawn::Error>,
    failure: u64,
) -> u64 {
    match result {
        Ok(Some(tid)) => tid as u64,
        Ok(None) => replay_futex_wait(frame, frame.rax),
        Err(crate::ipc::vfs_registration::spawn::Error::UserMemory) => linux_errno(14),
        Err(_) => failure,
    }
}

fn sys_linux_clone(frame: &mut SyscallFrame) -> u64 {
    use sunlight_compat_linux::clone::{
        validate_thread_flags, CloneFlagError, CLONE_PARENT_SETTID,
    };
    let flags = frame.rdi;
    match validate_thread_flags(flags) {
        Ok(()) => {}
        Err(CloneFlagError::InvalidCombination) => return linux_errno(22),
        Err(CloneFlagError::Unsupported) => {
            return reject_linux_address_space_duplication("clone(process or unsupported flags)")
        }
    }
    let stack = frame.rsi;
    let parent_tid = frame.rdx;
    let child_tid = frame.r10;
    let tls = frame.r8;
    if stack < 8
        || crate::memory::user::UserAddress::new(stack).is_err()
        || flags & sunlight_compat_linux::clone::CLONE_SETTLS != 0
            && crate::memory::user::UserAddress::new(tls).is_err()
        || flags & sunlight_compat_linux::clone::CLONE_CHILD_CLEARTID != 0
            && child_tid != 0
            && crate::memory::user::UserAddress::new(child_tid).is_err()
    {
        return linux_errno(14);
    }
    let mut sched = crate::sched::SCHEDULER.lock();
    #[cfg(feature = "vfs_c2e_candidate")]
    if let Some(result) = crate::ipc::vfs_registration::worker::resume(frame, &mut sched) {
        return retry_worker_publication(frame, result, linux_errno(11));
    }


    let Some(hhdm) = crate::HHDM_REQ
        .response()
        .map(|resp| VirtAddr::new(resp.offset))
    else {
        return linux_errno(12);
    };
    #[cfg(all(debug_assertions, feature = "fastlane_channel_test"))]
    if sched.fastlane_vm_member() {
        return linux_errno(11);
    }
    let current = sched.current_process();
    if !current.is_linux_compat() {
        return linux_errno(38);
    }
    if crate::memory::user::validate_process_write(current, hhdm, stack - 8, 8).is_err()
        || flags & CLONE_PARENT_SETTID != 0
            && (parent_tid & 3 != 0
                || crate::memory::user::validate_process_write(current, hhdm, parent_tid, 4)
                    .is_err())
    {
        return linux_errno(14);
    }
    #[cfg(all(debug_assertions, feature = "thread_admission_test"))]
    let _fault = crate::sched::t2_fixture::begin(sched.current_process());
    let slot = match sched.reserve_thread_slot() {
        Ok(slot) => slot,
        Err(crate::process::thread_admission::Error::NoMemory) => return linux_errno(12),
        Err(_) => return linux_errno(11),
    };
    // The scheduler lock serializes clone against mmap/munmap and FD mutation.
    // Only the group leader owns the VM and shared resources; it remains live
    // until every borrower is reaped, even if the leader exits first.
    let Some(tid) = sched.next_process_pid() else {
        return linux_errno(11);
    };
    if tid > i32::MAX as usize {
        return linux_errno(11);
    }
    let parent = sched.current_process();
    let env = match crate::process::env::EnvMap::try_inherit(&parent.env) {
        Ok(env) => env,
        Err(_) => return linux_errno(12),
    };
    let caps = match crate::process::thread_admission::try_copy(&parent.capabilities) {
        Ok(caps) => caps,
        Err(_) => return linux_errno(12),
    };
    let cwd = match crate::process::thread_admission::try_string(&parent.cwd) {
        Ok(cwd) => cwd,
        Err(_) => return linux_errno(12),
    };
    let fd = match crate::process::fd_table::FdTable::try_thread_snapshot(None) {
        Ok(fd) => fd,
        Err(_) => return linux_errno(12),
    };
    let kernel_stack = match crate::process::try_kernel_stack() {
        Ok(stack) => stack,
        Err(_) => return linux_errno(12),
    };
    let mut child = crate::process::Process::thread_with_resources(
        tid,
        parent.ppid,
        parent.name_str(),
        parent.address_space.shared_handle(),
        crate::process::ThreadResources {
            fd_table: fd,
            env,
            uid: parent.uid,
            gid: parent.gid,
            nice: parent.nice,
            capabilities: caps,
            tty_tab: parent.tty_tab,
            tty_generation: parent.tty_generation,
            kernel_stack,
            cwd,
        },
    );
    child.system_allocation = parent.system_allocation;
    child.account_membership = parent.account_membership;
    child.shared_quota_owner = Some(parent.shared_quota_owner.unwrap_or(
        crate::memory::shared_quota::ProcessIdentity {
            pid: parent.pid,
            incarnation: parent.foreground.incarnation,
        },
    ));
    child.linux_tgid = parent.linux_tgid;
    child.vfs_downloads_cwd = sched.current_shared_process().vfs_downloads_cwd;
    child.capability_mode = parent.capability_mode;
    child.service_lookup_restrictions = parent.service_lookup_restrictions;
    child.personality = parent.personality;
    if let Some(state) = child.linux_state_mut() {
        state.tid_address = if flags & sunlight_compat_linux::clone::CLONE_CHILD_CLEARTID != 0 {
            child_tid
        } else {
            0
        };
        state.poll_wake_tick = None;
        state.eventfd_wait = None;
        state.futex_wait = None;
        state.robust_list_head = 0;
        state.robust_list_len = 0;
        state.altstack = [0, 2, 0];
    }
    child
        .signal_state
        .set_blocked_mask(parent.signal_state.get_blocked_mask());
    child.cpu_mask = parent.cpu_mask;
    child.init_context(frame.rcx, stack);
    // On raw x86-64 clone, RCX is the return RIP and R11 the return RFLAGS.
    // IRET restores the same user register state as SYSRET, with child RAX=0.
    unsafe {
        let regs = child.context_rsp as *mut u64;
        for (index, value) in [
            frame.r15, frame.r14, frame.r13, frame.r12, frame.rbp, frame.rbx, frame.r11, frame.r10,
            frame.r9, frame.r8, frame.rdi, frame.rsi, frame.rdx, frame.rcx, 0,
        ]
        .into_iter()
        .enumerate()
        {
            regs.add(index).write(value);
        }
        regs.add(17).write(frame.r11 | 0x200);
    }
    unsafe { child.fx_state.save() };
    child.fs_base = if flags & sunlight_compat_linux::clone::CLONE_SETTLS != 0 {
        tls
    } else {
        parent.fs_base
    };
    if crate::process::thread_admission::checkpoint("publication").is_err() {
        return linux_errno(12);
    }
    if child.account_membership.is_some_and(|reference| {
        !crate::capability::CAP_BROKER
            .lock()
            .session_allocation_live(reference, crate::timekeeping::global_ticks())
    }) {
        return linux_errno(1);
    }
    #[cfg(feature = "vfs_c2e_candidate")]
    {
        use crate::ipc::vfs_registration::worker::{self, Launch};
        match worker::required(&sched) {
            Err(_) => return linux_errno(11),
            Ok(false) => child.vfs_shared_cwd_join_allowed = true,
            Ok(true) => {
                let launch = Launch::new(
                    frame, crate::sched::current_cpu_id(),
                    (flags & CLONE_PARENT_SETTID != 0).then_some(parent_tid), hhdm,
                );
                return retry_worker_publication(frame, worker::stage(child, slot, launch, &mut sched)
                    .map(|()| None), linux_errno(11));
            }
        }
    }
    // The prevalidated parent store is done before the child can be runnable.
    if flags & CLONE_PARENT_SETTID != 0
        && crate::memory::user::write_process_atomic_u32(parent, hhdm, parent_tid, tid as u32)
            .is_err()
    {
        return linux_errno(14);
    }
    let idx = sched.publish_thread(slot, child, crate::sched::current_cpu_id());
    #[cfg(all(debug_assertions, feature = "session_launch_test"))]
    if let (Some(reference), Some(owner)) = (
        sched.processes[idx].account_membership,
        sched.processes[idx].shared_quota_owner,
    ) {
        let p = &sched.processes[idx];
        crate::serial_println!("[SL41] event=linux-thread pid={} incarnation={} vm={} session={} epoch={} owner={} owner_incarnation={}",
            p.pid, p.foreground.incarnation, p.address_space.identity().generation,
            reference.id, reference.epoch, owner.pid, owner.incarnation);
    }

    crate::serial_println!(
        "[HELIOS-THREAD] clone tgid={} tid={} tls={:#x} stack={:#x}",
        sched.processes[idx].linux_tgid.unwrap_or(tid),
        tid,
        tls,
        stack
    );
    tid as u64
}

/// Same-VM WAIT/WAKE subset, keyed by VM generation and aligned VA. Shared
/// backing across VMs or different VAs is unsupported. SCHEDULER serializes
/// validation, the atomic comparison, registration and BlockedOnIo with wake
/// and mapping retirement. The deferred scheduling request cannot re-block a
/// waiter already made Ready by another CPU.
fn sys_linux_futex(frame: &mut SyscallFrame) -> u64 {
    let address = frame.rdi;
    let op = frame.rsi;
    let command = op & 0x7f;
    // Without PRIVATE we support only threads using this same VM and VA.
    if op & !(0x7f | 0x80) != 0 || !matches!(command, 0 | 1) {
        return linux_errno(38);
    }
    if address & 3 != 0 {
        return linux_errno(22);
    }
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::point(address, command, 0);
    let mut sched = crate::sched::SCHEDULER.lock();
    let Some(hhdm) = crate::HHDM_REQ
        .response()
        .map(|resp| VirtAddr::new(resp.offset))
    else {
        return linux_errno(12);
    };
    let current = sched.current_process();
    if !current.is_linux_compat() || current.is_exiting() {
        return linux_errno(38);
    }
    if command == 0 && current.futex_return_pending == Some((address, true)) {
        if current
            .linux_state()
            .and_then(|state| state.futex_wait)
            .is_none()
        {
            sched.current_process_mut().futex_return_pending = None;
            return 0;
        }
        drop(sched);
        return replay_futex_wait(frame, 202);
    }
    let value = match crate::memory::user::read_process_futex_u32(current, hhdm, address) {
        Ok(value) => value,
        Err(_) => return linux_errno(14),
    };
    let identity = current.address_space.identity();
    if command == 1 {
        // Linux val is a signed 32-bit int, even on the x86-64 register ABI.
        let limit = frame.rdx as u32 as i32;
        if limit < 0 {
            return linux_errno(22);
        }
        let woken = sched.wake_linux_futex(identity, address, limit as usize) as u64;
        #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
        crate::sched::t4a_fixture::wake_done(address, woken);
        return woken;
    }
    if frame.r10 != 0 {
        // A timed wait needs Linux relative timespec handling, not a fake
        // indefinite sleep. No timed wait was in the observed clone path.
        return linux_errno(38);
    }
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::point(address, command, 1);
    if value != frame.rdx as u32 {
        return linux_errno(11); // EAGAIN
    }
    sched.current_process_mut().futex_return_pending = Some((address, true));
    if let Some(state) = sched.current_process_mut().linux_state_mut() {
        state.futex_wait = Some(address);
    }
    let idx = sched.current_process_index().unwrap_or(0);
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::registered(&sched.processes[idx]);
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::point(address, command, 2);
    sched.set_state(idx, ProcessState::BlockedOnIo);
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::point(address, command, 3);
    drop(sched);
    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::point(address, command, 4);
    replay_futex_wait(frame, 202)
}

fn sys_linux_exit_group(code: i32) -> ! {
    let mut sched = crate::sched::SCHEDULER.lock();
    let tgid = sched.current_process().linux_tgid;
    let current_tid = sched.current_process().pid;
    if let Some(tgid) = tgid {
        let siblings: alloc::vec::Vec<usize> = sched
            .processes
            .iter()
            .filter(|p| {
                p.linux_tgid == Some(tgid)
                    && p.pid != current_tid
                    && !matches!(p.state, ProcessState::Finished | ProcessState::Reaped)
            })
            .map(|p| p.pid)
            .collect();
        for tid in siblings {
            sched.terminate_process_by_pid(tid, code, "linux-exit-group");
        }
    }
    drop(sched);
    process_exit(code)
}

#[cfg(feature = "vfs_c2e_candidate")]
#[path = "syscall_executable.rs"]
mod executable_source;

#[cfg(feature = "vfs_c2e_candidate")]
pub(crate) use executable_source::retire as retire_executable_source;

/// Syscall: Exec (31)
/// rdi = path pointer (C string)
/// rsi = argv pointer (array of *const u8, NULL-terminated)
/// rdx = envp pointer (array of *const u8, NULL-terminated)
// Ordinary entry reserves the top 256 bytes for init_context. Exec runs
// below that reservation on the same supervisor stack; repivoting to its top
// here would overwrite the live dispatcher. Success never returns to old VM.
const _: () = assert!(core::mem::size_of::<SyscallFrame>() == 120);

unsafe extern "C" fn exec_on_kernel_stack(frame: &mut SyscallFrame) -> u64 {
    let result = sys_exec(frame);
    if result == 0 {
        enter_exec_image();
    }
    result
}

extern "C" fn enter_exec_image() -> ! {
    let (context, fs_base) = {
        let mut scheduler = sched::SCHEDULER.lock();
        let process = scheduler.current_process_mut();
        if process.is_exiting() {
            let code = process.exit_code;
            drop(scheduler);
            process_exit(code);
        }
        let dispositions = process.signal_state.dispositions();
        if let Some(SignalPostAction::Exit(code)) = deliver_pending_signals(process, &dispositions)
        {
            drop(scheduler);
            process_exit(code);
        }
        process.native_signal.reset_for_exec();
        process.linux_signal = Default::default();
        process.signal_state.linux_restorers = [0; 2];
        process.fx_state = crate::arch::x86_64::cpu::FxState::initial();
        unsafe { process.fx_state.restore() };
        (process.context_rsp, process.fs_base)
    };
    sched::flush_dispatch_notifications();
    unsafe {
        x86_64::registers::model_specific::Msr::new(0xC0000100).write(fs_base);
        sched::context::iretq_to_context(context);
    }
}

extern "C" fn sys_exec(frame: &mut SyscallFrame) -> u64 {
    #[cfg(feature = "vfs_c2e_candidate")]
    let mut source = executable_source::Acquisition::new(false);
    if crate::sched::with_scheduler(|s| s.current_process().trusted_service_manager) {
        return u64::MAX;
    }

    let path_ptr = frame.rdi;
    let argv_ptr = frame.rsi;
    let envp_ptr = frame.rdx;

    // Read path from user space
    let path_bytes = match read_user_cstr(path_ptr, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => {
            crate::serial_println!("[SYSCALL] exec: bad path pointer");
            return user_memory_failure(error);
        }
    };

    let path_str = match core::str::from_utf8(&path_bytes) {
        Ok(s) => s,
        Err(_) => {
            crate::serial_println!("[SYSCALL] exec: invalid UTF-8 path");
            return u64::MAX;
        }
    };

    // Read argv from user space
    let argv_ptrs = match read_user_ptr_array(argv_ptr, USER_ARG_COUNT_MAX) {
        Ok(pointers) => pointers,
        Err(error) => {
            crate::serial_println!("[SYSCALL] exec: bad argv pointer");
            return user_memory_failure(error);
        }
    };

    let mut argv_bytes = alloc::vec::Vec::new();
    let mut total_arg_bytes = 0usize;
    for &arg_ptr in &argv_ptrs {
        match read_user_cstr(arg_ptr, USER_ARG_MAX) {
            Ok(bytes) => {
                total_arg_bytes = match total_arg_bytes.checked_add(bytes.len() + 1) {
                    Some(total) if total <= USER_ARG_TOTAL_MAX => total,
                    _ => {
                        return user_memory_failure(
                            crate::memory::user::UserMemoryError::ArrayTooLarge,
                        )
                    }
                };
                argv_bytes.push(bytes);
            }
            Err(error) => {
                crate::serial_println!("[SYSCALL] exec: bad argv[{}] pointer", argv_bytes.len());
                return user_memory_failure(error);
            }
        }
    }

    // Read envp from user space; NULL means "inherit my environment".
    let mut envp_bytes = alloc::vec::Vec::new();
    if envp_ptr != 0 {
        let envp_ptrs = match read_user_ptr_array(envp_ptr, USER_ARG_COUNT_MAX) {
            Ok(pointers) => pointers,
            Err(error) => {
                crate::serial_println!("[SYSCALL] exec: bad envp pointer");
                return user_memory_failure(error);
            }
        };
        for &env_ptr in &envp_ptrs {
            match read_user_cstr(env_ptr, USER_ARG_MAX) {
                Ok(bytes) => {
                    total_arg_bytes = match total_arg_bytes.checked_add(bytes.len() + 1) {
                        Some(total) if total <= USER_ARG_TOTAL_MAX => total,
                        _ => {
                            return user_memory_failure(
                                crate::memory::user::UserMemoryError::ArrayTooLarge,
                            )
                        }
                    };
                    envp_bytes.push(bytes);
                }
                Err(error) => {
                    crate::serial_println!(
                        "[SYSCALL] exec: bad envp[{}] pointer",
                        envp_bytes.len()
                    );
                    return user_memory_failure(error);
                }
            }
        }
    }

    crate::serial_println!(
        "[SYSCALL] exec path={}, argc={}, envc={}",
        path_str,
        argv_bytes.len(),
        envp_bytes.len()
    );

    let source_bytes = match executable_bytes(
        path_str,
        #[cfg(feature = "vfs_c2e_candidate")]
        (frame, &mut source),
    ) {
        Ok(bytes) => bytes,
        Err(ExecutableSourceError::LegacyNotFound) => {
            crate::serial_println!("[SYSCALL] exec: path not found: {}", path_str);
            return u64::MAX;
        }
        #[cfg(feature = "vfs_c2e_candidate")]
        Err(ExecutableSourceError::Service(result)) => return result,
    };
    let bytes = source_bytes.as_ref();

    // Validate before exec_into_process tears down the current image, so a
    // non-ELF file (e.g. `exec /etc/passwd`) fails cleanly.
    if sunlight_elf::parse_elf_header(bytes).is_err() {
        crate::serial_println!("[SYSCALL] exec: not a valid ELF: {}", path_str);
        return u64::MAX;
    }

    let mut sched = crate::sched::SCHEDULER.lock();
    #[cfg(feature = "vfs_c2e_candidate")]
    if !source.live(&sched) {
        return u64::MAX;
    }
    if sched.current_process().is_exiting() {
        return u64::MAX;
    }
    if !sched.current_process().owns_address_space || sched.current_address_space_has_borrowers() {
        crate::serial_println!("[MM-0] exec rejected while address-space borrowers are live");
        return if sched.current_process().is_linux_compat() {
            linux_errno(38)
        } else {
            u64::MAX
        };
    }
    let mut pmm = crate::PMM.lock();
    let hhdm = crate::HHDM_REQ.response().expect("no hhdm").offset;

    let vfs_idx = sched.current_process_index().unwrap();
    let vfs_source =
        crate::ipc::capture_vfs_inheritance(vfs_idx, &sched, &crate::capability::CAP_BROKER.lock());
    let process = sched.current_process_mut();
    let argv_refs: alloc::vec::Vec<&[u8]> = argv_bytes.iter().map(|v| v.as_slice()).collect();

    // No explicit environment: the new image inherits this process's EnvMap.
    let inherited_env;
    let envp_refs: alloc::vec::Vec<&[u8]> = if envp_bytes.is_empty() {
        inherited_env = process.env.to_envp();
        inherited_env.iter().map(|s| s.as_bytes()).collect()
    } else {
        envp_bytes.iter().map(|v| v.as_slice()).collect()
    };

    let retired_server = process.pid;
    #[cfg(all(debug_assertions, feature = "fastlane_hybrid_lifecycle_test"))]
    crate::serial_println!(
        "[FL-P1-K] event=exec-enter caller={} ci={} old_vm={} owns_vm={} pending={} path={}",
        process.pid,
        process.foreground.incarnation,
        process.address_space.identity().generation,
        process.owns_address_space,
        u8::from(process.pending_call.is_some()),
        path_str
    );
    let retired_ordinary = process.ipc_reply_target;
    let retired_call = process
        .pending_call
        .map(|pending| crate::process::IpcReplyTarget {
            endpoint_id: pending.endpoint_id,
            call: crate::process::IpcCallId {
                pid: process.pid,
                incarnation: process.foreground.incarnation,
                generation: pending.generation,
            },
        });
    // The old caller identity is gone as soon as exec installs the new VM. Keep
    // it for the file-owner barrier and the surviving-descriptor transfer.
    let old_caller = crate::ipc::vfs_process_identity(process);
    let loaded = crate::process::spawn::exec_into_process(
        bytes,
        process,
        &mut *pmm,
        VirtAddr::new(hhdm),
        &argv_refs,
        &envp_refs,
        true,
    );
    drop(source_bytes);
    #[cfg(feature = "vfs_c2e_candidate")]
    source.release_loaded_input();
    match loaded {
        Ok(entry) => {
            // Cache the installed command for this PID, not its old launcher.
            // Do this only after success: a failed exec retains its identity.
            process.name = ::sunlight_ipc::telemetry::executable_name(path_str.as_bytes());
            let cloexec_handles = process.fd_table.take_cloexec_handles();
            for handle in cloexec_handles.into_iter().flatten() {
                close_file_handle(handle);
            }
            process.trusted_display_service =
                crate::process::spawn::is_trusted_display_path(path_str)
                    && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            process.trusted_swap_admin_service =
                crate::process::spawn::is_trusted_swap_admin_path(path_str)
                    && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            process.trusted_zram_diagnostic =
                crate::process::spawn::is_trusted_zram_diagnostic_path(path_str)
                    && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            process.trusted_wiseowl_braind =
                crate::process::spawn::is_trusted_wiseowl_braind_path(path_str)
                    && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            process.trusted_wiseowl_console =
                crate::process::spawn::is_trusted_wiseowl_console_path(path_str)
                    && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            process.trusted_lock_service =
                crate::process::spawn::is_trusted_lock_service_path(path_str)
                    && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            process.trusted_control_panel =
                crate::process::spawn::is_trusted_control_panel_path(path_str)
                    && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            // The account broker owns `account-broker:*` and may resolve the
            // control-panel caller role; only a root-owned embedded image.
            process.trusted_account_broker = process.uid == 0
                && crate::process::spawn::is_trusted_account_broker_path(path_str)
                && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            // Service provenance survives re-exec only for a root-owned
            // embedded daemon image; a user process never receives a key.
            let exec_uid = process.uid;
            let embedded_daemon =
                exec_uid == 0 && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            process.trusted_kv_service =
                embedded_daemon && crate::process::spawn::is_trusted_kv_service_path(path_str);
            process.trusted_clipboard_service = embedded_daemon
                && crate::process::spawn::is_trusted_clipboard_service_path(path_str);
            process.service_identity = if embedded_daemon {
                crate::process::spawn::trusted_service_identity_for_path(path_str)
            } else {
                0
            };
            crate::serial_println!("[SYSCALL] exec: success, entry={:#x}", entry);
            #[cfg(all(debug_assertions, feature = "fastlane_hybrid_lifecycle_test"))]
            crate::serial_println!(
                "[FL-P1-K] event=exec-installed caller={} ci={} new_vm={} entry={:#x}",
                process.pid,
                process.foreground.incarnation,
                process.address_space.identity().generation,
                entry
            );
            process.ipc_reply = None;
            process.ipc_call_outcome = None;
            process.ipc_next_deadline_tick = None;
            sched.set_ipc_call_deadline(vfs_idx, None);
            drop(pmm);
            // Non-CLOEXEC service descriptors survive exec. Rekey them to the
            // replacement VM before the old-owner barrier may close them.
            let new_caller = crate::ipc::vfs_process_identity(sched.current_process());
            let mut service_tokens = [(0u64, 0u64); 256];
            let token_count = sched
                .current_process()
                .fd_table
                .service_tokens(&mut service_tokens);
            let transferred = {
                let caps = crate::capability::CAP_BROKER.lock();
                crate::ipc::transfer_vfs_file_owner(
                    old_caller,
                    new_caller,
                    &service_tokens[..token_count],
                    &mut sched,
                    &caps,
                )
            };
            crate::ipc::finish_vfs_file_transfer(old_caller);
            if token_count != 0 {
                crate::serial_println!(
                    "[SYSCALL] exec: service descriptors surviving={} transferred={}",
                    token_count,
                    transferred
                );
            }
            #[cfg(all(debug_assertions, feature = "fastlane_mapping_test"))]
            sched.fastlane_mapping_sweep();
            crate::ipc::retire_exec_replies(retired_server, retired_ordinary, &mut sched);
            if let Some(target) = retired_call {
                crate::ipc::retire_exec_call(target, &mut sched);
            }
            crate::ipc::provision_vfs_inheritance(vfs_idx, &mut sched, vfs_source);
            // The kernel-stack trampoline enters the installed iret context
            // after this function releases its guards and owned temporaries.
            0
        }
        Err(e) => {
            crate::serial_println!("[SYSCALL] exec: failed with error {:?}", e);
            u64::MAX
        }
    }
}

/// Syscall: Waitpid (32)
/// rdi = child pid. Returns the exit code (0..=255) once the child is Finished,
/// EAGAIN while it is still running, and -1 when no such child exists.
/// rsi = WAITPID_NOHANG_EXTENSION explicitly opts into a nonblocking probe.
/// Unrecognized rsi values retain the legacy blocking behavior.
///
/// While the child is still running, the caller is parked in `BlockedOnIpc`
/// (recording the awaited child in `wait_child`) so it does NOT busy-spin in
/// the scheduler's ready queue. `process_exit` wakes the parent when the child
/// finishes. Userland still loops over the EAGAIN return with yield, but each
/// iteration de-schedules the blocked parent instead of re-queuing it Ready —
/// this is what prevents multi-tab waitpid livelock/starvation.
fn sys_waitpid(frame: &mut SyscallFrame) -> u64 {
    const EAGAIN: u64 = u64::MAX - 1;
    let pid = frame.rdi as usize;

    let mut sched = crate::sched::SCHEDULER.lock();
    let me = sched.current_process().pid;
    let generation = sched.current_process().foreground.incarnation;

    use crate::process::ChildWait;
    let child = sched.processes.iter().position(|child| {
        child.pid == pid
            && child.ppid == me
            && match child.child_wait {
                ChildWait::Untracked => true,
                ChildWait::Pending => child.foreground.parent_generation == generation,
                ChildWait::Consumed => false,
            }
    });

    #[cfg(all(debug_assertions, feature = "helios_dynamic_elf_relocation_fixture"))]
    crate::serial_println!(
        "[WAIT-LIFE] lookup parent={}:{} child={} match={:?} cpu={}",
        me, generation, pid, child, crate::sched::current_cpu_id()
    );

    let Some(child) = child else {
        #[cfg(all(debug_assertions, feature = "fd_shared_mmap_test"))]
        if (me, pid) == (711, 712) {
            crate::serial_println!("[FD-WAIT] pid=711 child=712 result=no-child");
        }
        // No such child — clear any stale wait and report failure.
        sched.current_process_mut().wait_child = None;
        return u64::MAX;
    };

    if let Some(code) = sched.processes[child].wait_exit_code() {
        let code = (code as u8) as u64;
        if sched.processes[child].child_wait == ChildWait::Pending {
            sched.processes[child].child_wait = ChildWait::Consumed;
        }
        #[cfg(all(debug_assertions, feature = "helios_dynamic_elf_relocation_fixture"))]
        sched.trace_wait_lifecycle(child, "wait-reap", None);
        #[cfg(all(debug_assertions, feature = "fd_shared_mmap_test"))]
        if (me, pid) == (711, 712) {
            crate::serial_println!("[FD-WAIT] pid=711 child=712 result={}", code);
        }
        sched.current_process_mut().wait_child = None;
        return code;
    }

    if frame.rsi == ::sunlight_ipc::WAITPID_NOHANG_EXTENSION {
        // A foreground relay must remain runnable to drain child stdout.
        // Do not install a child wait or alter scheduler/IPC state here.
        return EAGAIN;
    }
    #[cfg(all(debug_assertions, feature = "helios_dynamic_elf_relocation_fixture"))]
    sched.trace_wait_lifecycle(child, "park", None);

    // Child still running: park the caller until the child exits.
    #[cfg(all(debug_assertions, feature = "fd_shared_mmap_test"))]
    if (me, pid) == (711, 712) {
        crate::serial_println!("[FD-WAIT] pid=711 child=712 park");
    }
    let global_tick = sched.global_tick;
    let cur = sched.current_process_index().unwrap_or(0);
    // Phase 1 + 4: account + possible churn penalty for short work before wait
    sched.account_and_apply_churn_penalty();
    {
        let caller = &mut sched.processes[cur];
        caller.wait_child = Some(pid);
        caller.block_start_tick = global_tick;
    }
    sched.set_state(cur, ProcessState::BlockedOnIpc);
    sched.remove_from_ready_queues(cur);
    drop(sched);
    crate::sched::request_reschedule();
    EAGAIN
}

enum ExecutableSourceError {
    LegacyNotFound,
    #[cfg(feature = "vfs_c2e_candidate")]
    Service(u64),
}

fn executable_bytes(
    path: &str,
    #[cfg(feature = "vfs_c2e_candidate")] (frame, source): (
        &mut SyscallFrame,
        &mut executable_source::Acquisition,
    ),
) -> Result<alloc::borrow::Cow<'static, [u8]>, ExecutableSourceError> {
    use alloc::borrow::Cow;
    #[cfg(feature = "vfs_c2j3a_candidate")]
    if let Ok(bytes) = crate::process::spawn::embedded_bytes_for_path(path) {
        return Ok(Cow::Borrowed(bytes));
    }
    #[cfg(feature = "vfs_c2e_candidate")]
    if let Some(result) = source.step(path) {
        return match result {
            Ok(Some(bytes)) => Ok(Cow::Owned(bytes)),
            Ok(None) => Err(ExecutableSourceError::Service(source.park(frame))),
            Err(()) => {
                crate::serial_println!("[EXEC] authenticated source acquisition failed: {}", path);
                Err(ExecutableSourceError::Service(u64::MAX))
            }
        };
    }
    #[cfg(not(feature = "vfs_c2j3a_candidate"))]
    if let Ok(bytes) = crate::process::spawn::embedded_bytes_for_path(path) {
        return Ok(Cow::Borrowed(bytes));
    }
    Err(ExecutableSourceError::LegacyNotFound)
}

/// Syscall: Spawn (39) — posix_spawn-style process creation.
/// rdi = path pointer (C string)
/// rsi = argv pointer, or SpawnEnvironment pointer when r9 = ENV_EXTENSION
/// rdx = stdout fd, r10 = stdin fd, r8 = stderr fd (u64::MAX keeps TTY default)
/// Returns the child pid, or -1 on error.
fn sys_spawn(frame: &mut SyscallFrame) -> u64 {
    #[cfg(feature = "vfs_c2e_candidate")]
    let mut source = executable_source::Acquisition::new(true);
    #[cfg(feature = "vfs_c1a_candidate")]
    {
        let mut sched = sched::SCHEDULER.lock();
        let progress = ordinary::resume(true, &mut sched, &mut crate::capability::CAP_BROKER.lock());
        match progress {
            Some(Ok(ordinary::Progress::Parked)) => {
                drop(sched);
                return park_ordinary_spawn(frame);
            }
            Some(Ok(ordinary::Progress::Published(slot, launch))) => {
                let ordinary::Launch::Native { cpu, membership, streams, mut trace, path, .. } = *launch
                    else { unreachable!("native launch continuation") };
                let child = &mut sched.processes[slot];
                child.account_membership = membership;
                wire_spawn_streams(child, streams.map(|stream| {
                    stream.map(|(_, entry)| entry).filter(|entry| !entry.handle.is_service())
                }));
                let pid = child.pid;
                #[cfg(all(debug_assertions, feature = "helios_dynamic_elf_relocation_fixture"))]
                sched.trace_wait_lifecycle(slot, "published", None);
                sched.enqueue_ready_on_cpu(slot, cpu);
                trace.enqueue_finished_ns = now_ns();
                trace.emit(crate::process::spawn::name_from_path(&path), &path, Some(pid), "ok");
                return pid as u64;
            }
            Some(Err(_)) => return u64::MAX,
            None => {}
        }
    }
    if crate::sched::with_scheduler(|s| {
        s.current_process().trusted_service_manager
            || (!s.current_process().system_allocation
                && s.current_process().account_membership.is_none())
    }) {
        return u64::MAX;
    }

    // [LAUNCH-TRACE] Point 1: request received
    let current_cpu = crate::sched::current_cpu_id();
    let launch_id = crate::launch_trace::next_launch_id();
    let mut trace = crate::launch_trace::LaunchTrace::new(launch_id, now_ns());

    let path_ptr = frame.rdi;
    let mut argv_ptr = frame.rsi;
    let stdout_fd = frame.rdx;
    // The marker keeps the original three-argument spawn ABI safe for callers
    // that leave the remaining registers unspecified.
    let has_env_extension = frame.r9 == ::sunlight_ipc::spawn_env::ENV_EXTENSION;
    let has_stdio_extension =
        has_env_extension || frame.r9 == ::sunlight_ipc::spawn_env::STDIO_EXTENSION;
    let stdin_fd = if has_stdio_extension {
        frame.r10
    } else {
        u64::MAX
    };
    let stderr_fd = if has_stdio_extension {
        frame.r8
    } else {
        u64::MAX
    };

    // Copy and validate untrusted transport before taking scheduler/PMM locks.
    // Environment data is never consulted for uid/gid, capabilities, service
    // lookup profiles, or trusted-binary identity.
    let replacement_env = if has_env_extension {
        let mut header = [0u8; ::sunlight_ipc::spawn_env::HEADER_BYTES];
        if let Err(error) = copy_from_user(frame.rsi, &mut header) {
            return error;
        }
        argv_ptr = u64::from_le_bytes(header[0..8].try_into().unwrap());
        let address = u64::from_le_bytes(header[8..16].try_into().unwrap());
        let length = u64::from_le_bytes(header[16..24].try_into().unwrap());
        if length > ::sunlight_ipc::spawn_env::MAX_BYTES as u64 {
            return ERR_ERANGE;
        }
        let mut blob = Vec::new();
        if blob.try_reserve_exact(length as usize).is_err() {
            return u64::MAX;
        }
        blob.resize(length as usize, 0);
        if !blob.is_empty() {
            if let Err(error) = copy_from_user(address, &mut blob) {
                return error;
            }
        }
        if let Err(error) = ::sunlight_ipc::spawn_env::validate(&blob) {
            return match error {
                ::sunlight_ipc::spawn_env::EnvironmentError::TooLarge => ERR_ERANGE,
                _ => ERR_EINVAL,
            };
        }
        let mut env = crate::process::env::EnvMap::new();
        for (key, value) in ::sunlight_ipc::spawn_env::entries(&blob) {
            env.set(key, value);
        }
        Some(env)
    } else {
        None
    };

    let path_bytes = match read_user_cstr(path_ptr, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return user_memory_failure(error),
    };
    let path_str = match core::str::from_utf8(&path_bytes) {
        Ok(s) => s,
        Err(_) => return u64::MAX,
    };

    // [LAUNCH-TRACE] Point 2: app resolution started
    trace.resolve_started_ns = now_ns();

    let mut argv_bytes = alloc::vec::Vec::new();
    if argv_ptr != 0 {
        let argv_ptrs = match read_user_ptr_array(argv_ptr, USER_ARG_COUNT_MAX) {
            Ok(pointers) => pointers,
            Err(error) => return user_memory_failure(error),
        };
        let mut total_arg_bytes = 0usize;
        for &arg_ptr in &argv_ptrs {
            match read_user_cstr(arg_ptr, USER_ARG_MAX) {
                Ok(bytes) => {
                    total_arg_bytes = match total_arg_bytes.checked_add(bytes.len() + 1) {
                        Some(total) if total <= USER_ARG_TOTAL_MAX => total,
                        _ => {
                            return user_memory_failure(
                                crate::memory::user::UserMemoryError::ArrayTooLarge,
                            )
                        }
                    };
                    argv_bytes.push(bytes);
                }
                Err(error) => return user_memory_failure(error),
            }
        }
    }

    #[cfg(feature = "vfs_c2i1_candidate")]
    let fstab_invocation = path_str == "/bin/storagectl"
        && argv_bytes.iter().map(Vec::as_slice).eq([&b"storagectl"[..], &b"fstab"[..]]);
    let source_bytes = match executable_bytes(
        path_str,
        #[cfg(feature = "vfs_c2e_candidate")]
        (frame, &mut source),
    ) {
        Ok(bytes) => bytes,
        Err(ExecutableSourceError::LegacyNotFound) => {
            crate::serial_println!("[SYSCALL] spawn: path not found: {}", path_str);
            trace.emit(path_str, path_str, None, "failed:not_found");
            return u64::MAX;
        }
        #[cfg(feature = "vfs_c2e_candidate")]
        Err(ExecutableSourceError::Service(result)) => return result,
    };
    let bytes = source_bytes.as_ref();

    // [LAUNCH-TRACE] Point 3: app resolution finished
    trace.resolve_finished_ns = now_ns();

    let pty_lock_start = if option_env!("SUNLIGHT_PTY_TRACE") == Some("1") {
        now_ns()
    } else {
        0
    };
    let mut sched = crate::sched::SCHEDULER.lock();
    #[cfg(feature = "vfs_c2e_candidate")]
    if !source.live(&sched) {
        return u64::MAX;
    }
    let _pty_lock_acquired = if pty_lock_start != 0 { now_ns() } else { 0 };
    #[cfg(feature = "vfs_c2i1_candidate")]
    if !crate::persistent_boot_mount::ready()
        && !(fstab_invocation
            && sched.supervision.is_bootstrap(crate::sched::Scheduler::supervision_identity(
                sched.current_process(),
            )))
    {
        return u64::MAX;
    }
    sched.reap_finished_processes();
    if sched.reserve_task_storage().is_err() {
        return u64::MAX - 1;
    }
    let mut pmm = crate::PMM.lock();
    let hhdm = VirtAddr::new(crate::HHDM_REQ.response().expect("no hhdm").offset);

    if sched.current_process().foreground.cancel != 0 {
        return u64::MAX;
    }
    let parent = sched.current_process();
    let ppid = parent.pid;
    let inherited_membership = parent.account_membership;
    let inherited_system_allocation = parent.system_allocation;
    if inherited_membership.is_some_and(|reference| {
        !crate::capability::CAP_BROKER
            .lock()
            .session_allocation_live(reference, crate::timekeeping::global_ticks())
    }) {
        return u64::MAX;
    }
    let uid = parent.uid;
    let gid = parent.gid;
    let env = replacement_env.unwrap_or_else(|| crate::process::env::EnvMap::inherit(&parent.env));
    let capabilities = parent.capabilities.clone();
    let mut service_lookup_restrictions = parent.service_lookup_restrictions;
    // Embedded control tools need access to their matching control-plane
    // service, but the surrounding shell and unrelated descendants must keep
    // the narrower user-session profile. Administrative tools receive their
    // per-binary upgrade only as root. The read-only Devices GUI is available
    // to authenticated desktop users as well.
    let control_capability = spawn_service_capability(path_str, uid);
    if control_capability == crate::ipc::ServiceCapability::StorageAdmin.bit() {
        // Init's unrestricted legacy lookup profile is not an explicit admin
        // grant. Stamp the same root-only embedded storagectl authority used
        // by interactive callers, including when its parent profile is None.
        service_lookup_restrictions =
            Some(service_lookup_restrictions.unwrap_or(0) | control_capability);
    } else if control_capability != 0 {
        service_lookup_restrictions =
            service_lookup_restrictions.map(|mask| mask | control_capability);
    }
    if matches!(path_str, "/bin/lsblk" | "/usr/bin/lsblk") {
        service_lookup_restrictions = Some(
            service_lookup_restrictions.unwrap_or(0)
                & !crate::ipc::ServiceCapability::StorageAdmin.bit(),
        );
    }
    let parent_tty_tab = parent.tty_tab;
    let parent_tty_generation = parent.tty_generation;
    let parent_cwd = parent.cwd.clone();
    let stdio_fds = [stdin_fd, stdout_fd, stderr_fd];
    let stdio_entries = stdio_fds.map(|fd| {
        if fd == u64::MAX {
            None
        } else {
            i32::try_from(fd).ok().and_then(|fd| parent.fd_table.get(fd)).copied()
        }
    });
    if stdio_fds
        .iter()
        .zip(stdio_entries.iter())
        .any(|(fd, entry)| *fd != u64::MAX && entry.is_none())
    {
        return u64::MAX;
    }

    let Some(pid) = sched.next_process_pid() else {
        return u64::MAX;
    };
    let proc_name = crate::process::spawn::name_from_path(path_str);
    #[cfg(all(debug_assertions, feature = "session_launch_test"))]
    let child_free_before = pmm.free_page_count();
    let mut child =
        match unsafe { crate::process::Process::try_new(pid, ppid, proc_name, &mut pmm, hhdm) } {
            Ok(child) => child,
            Err(_) => return u64::MAX,
        };
    #[cfg(feature = "native_c_guest")]
    crate::native_c_guest::configure_child(
        &mut child, argv_bytes.get(1).is_some_and(|arg| arg.as_slice() == b"tty"),
    );
    child.uid = uid;
    child.gid = gid;
    child.system_allocation = inherited_system_allocation;
    child.env = env;
    child.cwd = parent_cwd;
    child.capabilities = capabilities;
    child.service_lookup_restrictions = service_lookup_restrictions;
    #[cfg(all(debug_assertions, feature = "helios_wayland_sunapp_test"))]
    if path_str == "/Applications/SunlightCanvas.sunapp/Program/sunlight-ui-wayland" {
        crate::serial_println!(
            "[CANVAS-SUNAPP] child context pid={} uid={} gid={} cwd={} env_count={} capabilities={} service_lookup_mask={:?}",
            pid, uid, gid, child.cwd, child.env.len(), child.capabilities.len(), service_lookup_restrictions,
        );
    }
    #[cfg(feature = "native_session_race_test")]
    if path_str == "/bin/session-racer" && sched.online_cores > 1 {
        child.cpu_mask = if option_env!("SUNLIGHT_SESSION_N4_AP") == Some("1") {
            1
        } else {
            2
        };
    }
    // Inherit the TTY tab so a shell-spawned app's stdio routes to that tab's
    // kernel rings (foreground input routing).
    // An explicitly numbered shell path creates a sibling TTY tab. Prefer it
    // over the parent's attachment; ordinary children still inherit the
    // current tab exactly as before.
    child.tty_tab = if path_str
        .strip_prefix("/bin/sshl")
        .is_some_and(|suffix| !suffix.is_empty())
    {
        crate::process::spawn::shell_id_from_path(path_str)
            .map(|id| id as u8)
            .or(parent_tty_tab)
    } else {
        // Unnumbered shell aliases are ordinary descendants. In particular,
        // sh -c must retain the invoking PTY's stdio association.
        parent_tty_tab
    };
    child.tty_generation = if child.tty_tab == parent_tty_tab {
        parent_tty_generation
    } else {
        0
    };

    let argv_refs: alloc::vec::Vec<&[u8]> = argv_bytes.iter().map(|v| v.as_slice()).collect();
    let envp_strings = child.env.to_envp();
    let envp_refs: alloc::vec::Vec<&[u8]> = envp_strings.iter().map(|s| s.as_bytes()).collect();

    // [LAUNCH-TRACE] Point 4: spawn started (about to exec_into_process)
    trace.spawn_started_ns = now_ns();

    #[cfg(feature = "vfs_c2e_candidate")]
    let interpreter = source.interpreter.as_ref();
    #[cfg(not(feature = "vfs_c2e_candidate"))]
    let interpreter: Option<()> = None;
    let loaded = match interpreter {
        #[cfg(feature = "vfs_c2e_candidate")]
        Some(interpreter) => crate::process::spawn::spawn_authenticated_image(
            bytes, interpreter, &mut child, &mut pmm, hhdm, &argv_refs, &envp_refs,
        ),
        _ => crate::process::spawn::exec_into_process(
            bytes, &mut child, &mut pmm, hhdm, &argv_refs, &envp_refs, false,
        ),
    };
    #[cfg(feature = "vfs_c2e_candidate")]
    if loaded.is_ok() {
        child.proc_executable = source.interpreter.take().map(|ld| ld.executable_path);
    }
    drop(source_bytes);
    #[cfg(feature = "vfs_c2e_candidate")]
    source.release_loaded_input();
    match loaded {
        Ok(_) => {
            #[cfg(feature = "vfs_stat_failure_test")]
            {
                // Boot init alone can select the special initial-cwd fixture.
                // Other regression callers use production retained inheritance.
                child.vfs_root_metadata = ppid == 1
                    && sched.current_process().vfs_root_metadata
                    && path_str == "/bin/vfs-stat-caller"
                    && argv_bytes
                        .get(1)
                        .is_some_and(|mode| mode.as_slice() == b"initial-cwd");
                child.vfs_boot_root = child.vfs_root_metadata;
                child.vfs_stat_routed = child.vfs_root_metadata;
                // Dedicated native fixture: opt this caller into copied regular-
                // file routing so the descriptor channel and exec transfer are
                // exercised end to end. No production caller selects this path.
                child.vfs_file_routed = ppid == 1
                    && path_str == "/bin/vfs-stat-caller"
                    && argv_bytes
                        .get(1)
                        .is_some_and(|mode| mode.as_slice() == b"file");
                if child.vfs_root_metadata
                    && argv_bytes
                        .get(1)
                        .is_some_and(|mode| mode.as_slice() == b"initial-cwd")
                {
                    child.cwd = alloc::string::String::from("/etc");
                }
            }
            child.nice = crate::process::spawn::initial_embedded_nice(path_str, uid);
            #[cfg(all(debug_assertions, feature = "fastlane_contract_test"))]
            if uid == 0 && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok() {
                child.contract_service =
                    crate::capability::channel_contract::Service::embedded_path(path_str);
            }
            #[cfg(feature = "native_session_h4_test")]
            if path_str == "/bin/sunlightctl" || path_str == "/bin/session-racer" {
                child.cpu_mask = 1;
            }
            child.trusted_display_service =
                crate::process::spawn::is_trusted_display_path(path_str)
                    && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            child.trusted_swap_admin_service =
                crate::process::spawn::is_trusted_swap_admin_path(path_str)
                    && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            child.trusted_zram_diagnostic =
                crate::process::spawn::is_trusted_zram_diagnostic_path(path_str)
                    && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            child.trusted_wiseowl_braind =
                crate::process::spawn::is_trusted_wiseowl_braind_path(path_str)
                    && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            child.trusted_wiseowl_console =
                crate::process::spawn::is_trusted_wiseowl_console_path(path_str)
                    && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            child.trusted_control_panel =
                crate::process::spawn::is_trusted_control_panel_path(path_str)
                    && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            child.trusted_account_broker = uid == 0
                && crate::process::spawn::is_trusted_account_broker_path(path_str)
                && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            // The KV credential syscall can observe every caller's UID, so the
            // trusted marker is granted only to a root-launched embedded
            // sunlight-kv image, never to a same-named user program.
            child.trusted_kv_service = uid == 0
                && crate::process::spawn::is_trusted_kv_service_path(path_str)
                && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            // Same provenance rule for the clipboard credential syscall: only a
            // root-launched, kernel-embedded clipd image may resolve callers.
            child.trusted_clipboard_service = uid == 0
                && crate::process::spawn::is_trusted_clipboard_service_path(path_str)
                && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok();
            // Provenance key for every root-launched embedded daemon so services
            // such as sunlight-tls are classified as Caller::Service, not Root.
            child.service_identity =
                if uid == 0 && crate::process::spawn::embedded_bytes_for_path(path_str).is_ok() {
                    crate::process::spawn::trusted_service_identity_for_path(path_str)
                } else {
                    0
                };
            // [LAUNCH-TRACE] Point 5: spawn returned successfully
            trace.spawn_returned_ns = now_ns();
        }
        Err(e) => {
            // Unknown personality and failure to allocate the replacement VM
            // happen before exec_into_process takes ownership of this root.
            // Reclamation is idempotent for errors that already retired it.
            unsafe {
                crate::process::spawn::rollback_initial_image(&mut child, &mut pmm, hhdm);
            }
            #[cfg(all(debug_assertions, feature = "session_launch_test"))]
            crate::serial_println!(
                "[SL41] event=child-image-rollback free_before={} free_after={}",
                child_free_before,
                pmm.free_page_count()
            );
            crate::serial_println!("[SYSCALL] spawn: load failed: {:?}", e);
            trace.emit(path_str, path_str, None, "failed:elf_load");
            return u64::MAX;
        }
    }

    // SCHEDULER fences registry retirement; recheck deadline after ELF setup.
    if let Some(reference) = inherited_membership {
        if !crate::capability::CAP_BROKER
            .lock()
            .session_allocation_live(reference, crate::timekeeping::global_ticks())
        {
            unsafe {
                crate::process::spawn::rollback_initial_image(&mut child, &mut pmm, hhdm);
            }
            return u64::MAX;
        }
        #[cfg(not(feature = "vfs_c1a_candidate"))]
        { child.account_membership = Some(reference); }
        child.restrict_account_member_roles();
        // Preserve the restricted session profile and the root-only grant
        // already derived for this embedded control tool.
        child.service_lookup_restrictions = service_lookup_restrictions;
    }

    #[cfg(feature = "vfs_c1a_candidate")]
    {
        let parent = sched.current_process();
        child.cwd = parent.cwd.clone();
        child.vfs_file_routed = parent.vfs_file_routed;
        #[cfg(all(debug_assertions, feature = "vfs_c1a_test"))]
        select_c1a_file_probe(path_str, parent, &mut child);
        #[cfg(all(feature = "vfs_c2d_candidate", not(feature = "vfs_c2j3a_candidate")))]
        if argv_bytes.first().is_some_and(|argv0| {
            crate::ipc::vfs_registration::spawn::tmpfs_utility(path_str, argv0)
        }) {
            child.vfs_stat_routed = true;
            child.vfs_file_routed = true;
        }
        let streams = core::array::from_fn(|fd| stdio_entries[fd].map(|entry| (stdio_fds[fd] as i32, entry)));
        trace.child_created_ns = now_ns();
        let path = match alloc::string::String::from_utf8(path_bytes) {
            Ok(path) => path,
            Err(_) => unreachable!("validated path"),
        };
        let result = ordinary::stage(
            child, ordinary::Launch::Native {
                cpu: current_cpu, membership: inherited_membership, streams, trace, path,
                service_tokens: [0; 3],
                service_streams_derived: false,
                #[cfg(feature = "vfs_c2i1_candidate")]
                bootstrap_fstab: fstab_invocation,
            },
            &mut sched, &mut pmm, hhdm, &crate::capability::CAP_BROKER.lock(),
        );
        drop(pmm);
        drop(sched);
        return match result {
            Ok(ordinary::Progress::Parked) => park_ordinary_spawn(frame),
            Err(_) => u64::MAX,
            _ => unreachable!("new launch must await its receipt"),
        };
    }
    #[cfg(not(feature = "vfs_c1a_candidate"))]
    {
        wire_spawn_streams(&mut child, stdio_entries);
        let parent_idx = sched.shared_process_index(sched.current_process_index().unwrap());
        let vfs_source = crate::ipc::capture_vfs_inheritance(
            parent_idx,
            &sched,
            &crate::capability::CAP_BROKER.lock(),
        );
        child.vfs_stat_routed |= sched.processes[parent_idx].vfs_stat_routed;
        child.vfs_root_rebased = sched.processes[parent_idx].vfs_root_rebased;
        // Sticky regular-file routing is inherited exactly like StatPath routing:
        // a selected caller never recovers kernel file traversal for its children.
        child.vfs_file_routed |= sched.processes[parent_idx].vfs_file_routed;
        if sched.processes[parent_idx].vfs_stat_routed && !child.vfs_root_metadata {
            child.cwd = sched.processes[parent_idx].cwd.clone();
        }
        let child_pid = child.pid;
        // [LAUNCH-TRACE] Point 6: child_process_created (pid assigned)
        trace.child_created_ns = now_ns();

        child.child_wait = crate::process::ChildWait::Pending;
        let idx = sched.add_process_after_reaping(child);
        #[cfg(all(debug_assertions, feature = "helios_dynamic_elf_relocation_fixture"))]
        sched.trace_wait_lifecycle(idx, "published", None);
        // The initial-cwd fixture deliberately exercises boot-root provisioning.
        if !sched.processes[idx].vfs_root_metadata {
            crate::ipc::provision_vfs_inheritance(idx, &mut sched, vfs_source);
        }
        #[cfg(feature = "production_grant_test")]
        if ppid == 0xF4F0 {
            let process = &sched.processes[idx];
            crate::serial_println!("[GRANT-F] pid-published parent={} pid={} incarnation={} vm={} roles={} cpu={} allocator=max-retained-plus-one", ppid, process.pid, process.foreground.incarnation, process.address_space.identity().generation, u8::from(process.trusted_auth_broker || process.trusted_vfs_service), current_cpu);
        }
        // add_process leaves queueing to the caller; without this the child sits
        // Ready but is never picked by the BORE queues.
        sched.enqueue_ready_on_cpu(idx, current_cpu);

        // [LAUNCH-TRACE] Point 7: enqueue_finished (child is runnable)
        trace.enqueue_finished_ns = now_ns();
        if pty_lock_start != 0 {
            crate::ipc::trace_pty_operation(
                &sched,
                "spawn",
                _pty_lock_acquired.saturating_sub(pty_lock_start),
                now_ns().saturating_sub(_pty_lock_acquired),
                [0; 5],
            );
        }
        trace.emit(
            crate::process::spawn::name_from_path(path_str),
            path_str,
            Some(child_pid),
            "ok",
        );

        crate::serial_println!(
            "[SYSCALL] spawn: {} pid={} ppid={}",
            path_str,
            child_pid,
            ppid
        );
        child_pid as u64
    }
}

fn wire_spawn_streams(
    child: &mut crate::process::Process,
    stdio_entries: [Option<crate::process::fd_table::FileDescriptor>; 3],
) {
    // Wire the child's stdio. If attached to a TTY tab, fd0/fd1 route to that
    // tab's kernel rings so keyboard input reaches the app and its output is
    // rendered by tty_server. An explicit stdout_fd (e.g. a pipe write end for
    // `a | b`) still overrides fd1 below.
    if let Some(tab) = child.tty_tab {
        use crate::process::fd_table::{CapRights, FileHandle};
        for fd in 0..3 {
            if child.fd_table.get(fd).is_some_and(|entry| entry.handle.is_service()) {
                continue;
            }
            let (handle, access) = if fd == 0 {
                (FileHandle::tty_stdin(tab), CapRights::READ)
            } else {
                (FileHandle::tty_stdout(tab), CapRights::WRITE)
            };
            let _ = child.fd_table.install_at(
                fd, handle, CapRights::new(access | CapRights::FSTAT), fd as u32,
            );
        }
    }

    for (fd, entry) in stdio_entries.into_iter().enumerate() {
        if let Some(entry) = entry {
            // The child receives a retained reference to the supplied open
            // description. Parent closure then correctly drives pipe EOF.
            let _ = child.fd_table.install_from(fd as i32, entry);
        }
    }
}

#[cfg(all(debug_assertions, feature = "vfs_c1a_test"))]
fn select_c1a_file_probe(
    path: &str,
    parent: &crate::process::Process,
    child: &mut crate::process::Process,
) {
    if parent.pid == 1 && path == "/bin/vfs-c1a-probe" {
        child.vfs_file_routed = true;
    }
}

fn spawn_service_capability(path: &str, uid: u32) -> u64 {
    if matches!(path, "/bin/voice-recorder" | "/usr/bin/voice-recorder") {
        return crate::ipc::ServiceCapability::Microphone.bit();
    }
    if matches!(path, "/bin/sunlight-devices" | "/usr/bin/sunlight-devices") {
        return crate::ipc::ServiceCapability::DeviceControl.bit();
    }
    if uid != 0 && matches!(path, "/bin/control-panel" | "/usr/bin/control-panel") {
        return crate::ipc::ServiceCapability::Microphone.bit();
    }
    if uid != 0 {
        return 0;
    }
    match path {
        "/bin/storagectl" | "/usr/bin/storagectl" => {
            crate::ipc::ServiceCapability::StorageAdmin.bit()
        }
        "/bin/sunlightctl" | "/usr/bin/sunlightctl" => {
            crate::ipc::ServiceCapability::ServiceLifecycle.bit()
        }
        "/bin/networkctl" | "/usr/bin/networkctl" => {
            crate::ipc::ServiceCapability::NetworkControl.bit()
        }
        "/bin/devicectl"
        | "/usr/bin/devicectl"
        | "/bin/sunlight-hwinfo"
        | "/usr/bin/sunlight-hwinfo" => crate::ipc::ServiceCapability::DeviceControl.bit(),
        "/bin/powerctl" | "/usr/bin/powerctl" => crate::ipc::ServiceCapability::PowerControl.bit(),
        "/bin/thermalctl" | "/usr/bin/thermalctl" => {
            crate::ipc::ServiceCapability::ThermalControl.bit()
        }
        "/bin/control-panel" | "/usr/bin/control-panel" => {
            crate::ipc::ServiceCapability::PowerControl.bit()
                | crate::ipc::ServiceCapability::ThermalControl.bit()
                | crate::ipc::ServiceCapability::Microphone.bit()
        }
        "/bin/audioctl" | "/usr/bin/audioctl" => crate::ipc::ServiceCapability::Microphone.bit(),
        "/bin/nicectl" | "/usr/bin/nicectl" => {
            crate::ipc::ServiceCapability::SchedulerControl.bit()
        }
        _ => 0,
    }
}

#[cfg(test)]
mod spawn_service_capability_tests {
    use super::spawn_service_capability;
    use crate::ipc::ServiceCapability;

    #[test]
    fn devices_gui_receives_deviced_lookup_capability_at_any_uid() {
        for path in ["/bin/sunlight-devices", "/usr/bin/sunlight-devices"] {
            for uid in [0, 1_000] {
                assert_eq!(
                    spawn_service_capability(path, uid),
                    ServiceCapability::DeviceControl.bit()
                );
            }
        }
    }

    #[test]
    fn administrative_upgrade_remains_root_only() {
        assert_eq!(
            spawn_service_capability("/bin/devicectl", 0),
            ServiceCapability::DeviceControl.bit()
        );
        assert_eq!(spawn_service_capability("/bin/devicectl", 1_000), 0);
        assert_eq!(spawn_service_capability("/bin/rappid-rabbit", 0), 0);
        assert_eq!(spawn_service_capability("/bin/lsblk", 0), 0);
        assert_eq!(spawn_service_capability("/usr/bin/lsblk", 1000), 0);
    }

    #[test]
    fn sound_panel_gets_microphone_without_administrative_rights() {
        for uid in [0, 1_000] {
            assert_eq!(
                spawn_service_capability("/bin/voice-recorder", uid),
                ServiceCapability::Microphone.bit()
            );
        }
        assert_eq!(
            spawn_service_capability("/bin/control-panel", 1_000),
            ServiceCapability::Microphone.bit()
        );
        assert_eq!(spawn_service_capability("/bin/audioctl", 1_000), 0);
        assert_eq!(
            spawn_service_capability("/bin/audioctl", 0),
            ServiceCapability::Microphone.bit()
        );
    }
}

fn sys_get_process_generation() -> u64 {
    sched::with_scheduler(|s| s.current_process().address_space.identity().generation)
}

/// Native identity observation (178), without accepting a target or authority.
/// Keep syscall 33's historical task identity unchanged for existing runtimes.
/// Membership uses the full VM identity, including its generation. The owner
/// remains retained after pthread_exit until all borrowers have been reaped.
fn native_process_identity(sched: &sched::Scheduler, member: Option<usize>, selector: u64) -> u64 {
    if selector > 2 {
        return ERR_EINVAL;
    }
    let Some(member) = member else {
        return ERR_EIO;
    };
    if sched.processes[member].is_linux_compat() {
        return ERR_EINVAL;
    }
    let Some(owner) = sched.native_group_owner_index(member) else {
        return ERR_EIO;
    };
    match selector {
        0 => sched.processes[owner].pid as u64,
        1 => sched.processes[owner].ppid as u64,
        2 => sched.processes[member].pid as u64,
        _ => unreachable!(),
    }
}

/// Capture the authenticated caller of the current Console -> braind IPC
/// request. Destination and operation are fixed; the only input is lifetime.
fn sys_wiseowl_delegate_caller(frame: &mut SyscallFrame) -> u64 {
    let lifetime = frame
        .rdi
        .max(1)
        .min(crate::delegated_caller::MAX_DELEGATION_LIFETIME_MS);
    let now_ms = now_ns() / 1_000_000;
    let sched = crate::sched::SCHEDULER.lock();
    let mediator = sched.current_process();
    if !mediator.trusted_wiseowl_braind || mediator.is_exiting() {
        crate::serial_println!("[WISEOWL-DELEGATION] DIAG kernel-mediator-untrusted");
        return u64::MAX;
    }
    let Some(reply_target) = mediator.ipc_reply_target else {
        crate::serial_println!("[WISEOWL-DELEGATION] DIAG kernel-no-reply-target");
        return u64::MAX;
    };
    let Some(caller) = sched
        .processes
        .iter()
        .find(|process| process.pid == reply_target.call.pid && !process.is_exiting())
    else {
        crate::serial_println!("[WISEOWL-DELEGATION] DIAG kernel-caller-not-live");
        return u64::MAX;
    };
    if !caller.trusted_wiseowl_console
        || !crate::ipc::reply_target_matches_pending_request(
            caller.pid,
            caller.foreground.incarnation,
            caller.pending_call,
            Some(reply_target),
        )
    {
        crate::serial_println!("[WISEOWL-DELEGATION] DIAG kernel-caller-untrusted");
        return u64::MAX;
    }
    let active = crate::delegated_caller::DELEGATED_CALLERS
        .lock()
        .active_session();
    if !active.active || active.uid != caller.uid {
        crate::serial_println!(
            "[WISEOWL-DELEGATION] DIAG kernel-session-binding active={} binding_uid={} caller_uid={}",
            active.active,
            active.uid,
            caller.uid
        );
        return u64::MAX;
    }
    let caller_pid = caller.pid;
    let caller_generation = caller.address_space.identity().generation;
    let caller_uid = caller.uid;
    let mediator_pid = mediator.pid;
    let mediator_generation = mediator.address_space.identity().generation;

    let Some(opaque_id) = crate::entropy::next_u64() else {
        return u64::MAX;
    };
    let Some(integrity_tag) = crate::entropy::next_u64() else {
        return u64::MAX;
    };
    if opaque_id == 0 || integrity_tag == 0 {
        return u64::MAX;
    }
    let record = crate::delegated_caller::DelegationRecord {
        opaque_id,
        integrity_tag,
        caller_pid,
        caller_process_generation: caller_generation,
        caller_uid,
        mediator_pid,
        mediator_process_generation: mediator_generation,
        session_id: active.session_id,
        session_generation: active.generation,
        issued_at_ms: now_ms,
        expires_at_ms: now_ms.saturating_add(lifetime),
    };
    if !crate::delegated_caller::DELEGATED_CALLERS
        .lock()
        .issue(record)
    {
        return u64::MAX;
    }
    frame.r8 = integrity_tag;
    opaque_id
}

/// Consume the fixed-purpose delegation. Only sessiond can call this.
fn sys_wiseowl_validate_delegated_caller(frame: &mut SyscallFrame) -> u64 {
    let now_ms = now_ns() / 1_000_000;
    let sched = crate::sched::SCHEDULER.lock();
    if !sched.current_process().trusted_session_service || sched.current_process().is_exiting() {
        return u64::MAX;
    }
    let Some(record) = crate::delegated_caller::DELEGATED_CALLERS
        .lock()
        .take(frame.rdi, frame.rsi)
    else {
        return u64::MAX;
    };
    if now_ms > record.expires_at_ms || record.issued_at_ms > now_ms {
        return u64::MAX;
    }
    let active = crate::delegated_caller::DELEGATED_CALLERS
        .lock()
        .active_session();
    if !active.active
        || active.session_id != record.session_id
        || active.generation != record.session_generation
        || active.uid != record.caller_uid
    {
        return u64::MAX;
    }
    let caller_ok = sched.processes.iter().any(|process| {
        process.pid == record.caller_pid
            && process.address_space.identity().generation == record.caller_process_generation
            && process.uid == record.caller_uid
            && process.trusted_wiseowl_console
            && !process.is_exiting()
    });
    let mediator_ok = sched.processes.iter().any(|process| {
        process.pid == record.mediator_pid
            && process.address_space.identity().generation == record.mediator_process_generation
            && process.trusted_wiseowl_braind
            && !process.is_exiting()
    });
    if !caller_ok || !mediator_ok {
        return u64::MAX;
    }
    let Some(proof_id) = crate::entropy::next_u64() else {
        return u64::MAX;
    };
    let Some(proof_tag) = crate::entropy::next_u64() else {
        return u64::MAX;
    };
    let proof = crate::delegated_caller::SessionAuthorityProofRecord {
        opaque_id: proof_id,
        integrity_tag: proof_tag,
        caller_pid: record.caller_pid,
        caller_process_generation: record.caller_process_generation,
        caller_uid: record.caller_uid,
        mediator_pid: record.mediator_pid,
        mediator_process_generation: record.mediator_process_generation,
        client_instance_id: record.caller_process_generation,
        session_id: record.session_id,
        session_generation: record.session_generation,
        issued_at_ms: now_ms,
        expires_at_ms: now_ms.saturating_add(2_000),
    };
    if !crate::delegated_caller::DELEGATED_CALLERS
        .lock()
        .issue_proof(proof)
    {
        return u64::MAX;
    }
    frame.r8 = proof_tag;
    frame.r9 = record.caller_pid as u64;
    frame.r10 = record.caller_process_generation;
    frame.r12 = record.caller_uid as u64;
    proof_id
}

/// Changing the session authority binding revokes all outstanding handles.
fn sys_wiseowl_set_active_session(frame: &mut SyscallFrame) -> u64 {
    let sched = crate::sched::SCHEDULER.lock();
    if !sched.current_process().trusted_session_service || sched.current_process().is_exiting() {
        return u64::MAX;
    }
    let active = frame.r8 == 1;
    if active && (frame.rdi == 0 || frame.rsi == 0) {
        return u64::MAX;
    }
    crate::delegated_caller::DELEGATED_CALLERS
        .lock()
        .set_active_session(crate::delegated_caller::ActiveSessionBinding {
            session_id: frame.rdi,
            generation: frame.rsi,
            uid: frame.rdx as u32,
            active,
        });
    0
}

/// Braind-only one-shot materialization input. The proof never exposes a
/// constructor for VerifiedGraphicalSession and cannot be consumed elsewhere.
fn sys_wiseowl_consume_session_proof(frame: &mut SyscallFrame) -> u64 {
    let now_ms = now_ns() / 1_000_000;
    let sched = crate::sched::SCHEDULER.lock();
    let mediator = sched.current_process();
    if !mediator.trusted_wiseowl_braind {
        return u64::MAX;
    }
    let mediator_pid = mediator.pid;
    let mediator_generation = mediator.address_space.identity().generation;
    drop(sched);
    let Some(proof) = crate::delegated_caller::DELEGATED_CALLERS
        .lock()
        .take_proof(frame.rdi, frame.rsi)
    else {
        return u64::MAX;
    };
    if now_ms > proof.expires_at_ms
        || proof.issued_at_ms > now_ms
        || proof.mediator_pid != mediator_pid
        || proof.mediator_process_generation != mediator_generation
        || frame.rdx != proof.client_instance_id
    {
        return u64::MAX;
    }
    let active = crate::delegated_caller::DELEGATED_CALLERS
        .lock()
        .active_session();
    if !active.active
        || active.session_id != proof.session_id
        || active.generation != proof.session_generation
        || active.uid != proof.caller_uid
    {
        return u64::MAX;
    }
    let sched = crate::sched::SCHEDULER.lock();
    if !sched.processes.iter().any(|process| {
        process.pid == proof.caller_pid
            && process.address_space.identity().generation == proof.caller_process_generation
            && process.trusted_wiseowl_console
            && !matches!(process.state, ProcessState::Finished | ProcessState::Reaped)
    }) {
        return u64::MAX;
    }
    frame.r8 = proof.caller_pid as u64;
    frame.r9 = proof.caller_process_generation;
    frame.r10 = proof.session_id;
    frame.r12 = proof.session_generation;
    proof.caller_uid as u64
}

fn sys_wiseowl_validate_lifecycle_source(frame: &mut SyscallFrame) -> u64 {
    let sched = crate::sched::SCHEDULER.lock();
    if !sched.current_process().trusted_wiseowl_braind {
        return u64::MAX;
    }
    let Some(source) = sched.processes.iter().find(|process| {
        process.pid == frame.rdi as usize
            && !matches!(process.state, ProcessState::Finished | ProcessState::Reaped)
    }) else {
        return u64::MAX;
    };
    let allowed = match frame.rsi {
        ::sunlight_ipc::WiseOwlLifecycleMsg::SOURCE_DISPLAY => source.trusted_display_service,
        ::sunlight_ipc::WiseOwlLifecycleMsg::SOURCE_CONTROL_PANEL => source.trusted_control_panel,
        _ => false,
    };
    if allowed {
        source.address_space.identity().generation
    } else {
        u64::MAX
    }
}

/// Syscall: Getppid (34)
fn sys_getppid(_frame: &mut SyscallFrame) -> u64 {
    sched::with_scheduler(|s| s.current_process().ppid as u64)
}

/// Syscall: Getuid (35)
fn sys_getuid() -> u64 {
    sched::with_scheduler(|s| s.current_process().uid as u64)
}

/// Syscall: Getgid (36)
fn sys_getgid() -> u64 {
    sched::with_scheduler(|s| s.current_process().gid as u64)
}

/// Return kernel-authenticated credentials for an IPC caller. This is
/// intentionally available only to the embedded PTY broker: user space must
/// never be able to turn an arbitrary PID into another process's UID/GID.
///
/// rdi = caller pid from the kernel-populated IPC badge
/// rax = uid | (gid << 32), r8 = pid on success; u64::MAX on failure.
fn sys_pty_get_credentials(frame: &mut SyscallFrame) -> u64 {
    let target_pid = frame.rdi as usize;
    let sched = crate::sched::SCHEDULER.lock();
    if !sched.current_process().trusted_pty_service {
        return u64::MAX;
    }
    let Some(target) = sched.processes.iter().find(|process| {
        process.pid == target_pid
            && !matches!(process.state, ProcessState::Finished | ProcessState::Reaped)
    }) else {
        return u64::MAX;
    };
    frame.r8 = target.pid as u64;
    // Threads may share a VM generation. Authenticate this publication,
    // which remains unique even when a PID or address space is reused.
    frame.r9 = target.foreground.incarnation;
    target.uid as u64 | ((target.gid as u64) << 32)
}

/// Return kernel-authenticated credentials for an IPC caller of sunlight-kv.
///
/// This mirrors the narrow PTY credential syscall: it is available only to the
/// embedded sunlight-kv daemon, so user space can never turn an arbitrary PID
/// into another process's UID/GID or service identity. The returned UID/GID and
/// generation are authoritative; the service key is stamped by the kernel for
/// trusted embedded daemons and is zero for ordinary user processes.
///
/// rdi = caller pid from the kernel-populated IPC badge
/// rax = uid | (gid << 32); r8 = pid; r9 = generation; r10 = service key.
/// Returns u64::MAX on failure.
fn sys_kv_get_caller_credentials(frame: &mut SyscallFrame) -> u64 {
    let target_pid = frame.rdi as usize;
    let sched = crate::sched::SCHEDULER.lock();
    if !sched.current_process().trusted_kv_service {
        return u64::MAX;
    }
    let Some(target) = sched.processes.iter().find(|process| {
        process.pid == target_pid
            && !matches!(process.state, ProcessState::Finished | ProcessState::Reaped)
    }) else {
        return u64::MAX;
    };
    frame.r8 = target.pid as u64;
    // Generation is unique even when a PID or address space is reused.
    frame.r9 = target.address_space.identity().generation;
    frame.r10 = target.service_identity;
    target.uid as u64 | ((target.gid as u64) << 32)
}

/// Return the kernel-stamped caller roles for an IPC caller of the account broker.
///
/// This is deliberately separate from the KV credential syscall: the broker is
/// not the KV daemon, and widening `KvGetCallerCredentials` would let it observe
/// arbitrary processes' service keys. Only the embedded account broker may call
/// this, and the role bits come from the process table, never from user input.
///
/// rdi = caller pid from the kernel-populated IPC badge
/// rax = uid | (gid << 32); r8 = pid; r9 = generation; r10 = role bitmask.
/// Returns u64::MAX on failure.
fn sys_account_broker_caller_role(frame: &mut SyscallFrame) -> u64 {
    let target_pid = frame.rdi as usize;
    let sched = crate::sched::SCHEDULER.lock();
    if !sched.current_process().trusted_account_broker {
        return u64::MAX;
    }
    let Some(target) = sched.processes.iter().find(|process| {
        process.pid == target_pid
            && !matches!(process.state, ProcessState::Finished | ProcessState::Reaped)
    }) else {
        return u64::MAX;
    };
    frame.r8 = target.pid as u64;
    // Generation is unique even when a PID or address space is reused.
    frame.r9 = target.address_space.identity().generation;
    // Only an exact embedded control-panel image carries the role.
    frame.r10 = if target.trusted_control_panel {
        ::sunlight_ipc::account_broker_role::CONTROL_PANEL
    } else {
        ::sunlight_ipc::account_broker_role::NONE
    };
    target.uid as u64 | ((target.gid as u64) << 32)
}

/// Return kernel-authenticated credentials and the live account-session binding
/// for an IPC caller of the embedded clipboard service.
///
/// This mirrors the narrow KV/account-broker credential syscalls: only the
/// exact embedded sunlight-clipd image may call it, so no user process can turn
/// an arbitrary PID into another process's session identity. The session comes
/// from the kernel process table (`account_membership`) and is reported only
/// while the broker still considers that session live. A process with no live
/// session reports zero id/epoch, which the service treats as unauthorized.
///
/// rdi = caller pid from the kernel-populated IPC badge
/// rax = uid | (gid << 32); r8 = pid; r9 = generation;
/// r10 = live session id (0 if none); r12 = session epoch (0 if none).
/// Returns u64::MAX on failure.
fn sys_clipboard_get_caller_credentials(frame: &mut SyscallFrame) -> u64 {
    let target_pid = frame.rdi as usize;
    let sched = crate::sched::SCHEDULER.lock();
    if !sched.current_process().trusted_clipboard_service {
        return u64::MAX;
    }
    let Some(target) = sched.processes.iter().find(|process| {
        process.pid == target_pid
            && !matches!(process.state, ProcessState::Finished | ProcessState::Reaped)
    }) else {
        return u64::MAX;
    };
    let session = target.account_membership.filter(|reference| {
        crate::capability::CAP_BROKER
            .lock()
            .session_allocation_live(*reference, crate::timekeeping::global_ticks())
    });
    frame.r8 = target.pid as u64;
    // Generation is unique even when a PID or address space is reused.
    frame.r9 = target.address_space.identity().generation;
    frame.r10 = session.map_or(0, |reference| reference.id);
    frame.r12 = session.map_or(0, |reference| reference.epoch);
    target.uid as u64 | ((target.gid as u64) << 32)
}

/// Report whether a stored account-session reference is still live. Restricted
/// to the embedded clipboard service so it can reclaim per-session state when
/// the owning session is revoked. rdi = session id, rsi = epoch; returns 1/0.
fn sys_clipboard_session_live(frame: &mut SyscallFrame) -> u64 {
    let sched = crate::sched::SCHEDULER.lock();
    if !sched.current_process().trusted_clipboard_service {
        return 0;
    }
    let reference = ::sunlight_ipc::account_session::SessionRef {
        id: frame.rdi,
        epoch: frame.rsi,
    };
    u64::from(crate::capability::CAP_BROKER
        .lock()
        .session_allocation_live(reference, crate::timekeeping::global_ticks()))
}

/// Trusted terminal-frontend publication of authoritative per-instance
/// geometry. For the PTY broker rdi=session id; for the legacy TTY service it
/// is the low-range tab id. rsi=generation, rdx=packed size (zero clears).
fn sys_tty_publish_winsize(frame: &mut SyscallFrame) -> u64 {
    let sched = crate::sched::SCHEDULER.lock();
    let publisher_is_pty = sched.current_process().trusted_pty_service;
    let publisher_is_legacy_tty = sched.current_process().trusted_tty_session_service;
    if !publisher_is_pty && !publisher_is_legacy_tty {
        return u64::MAX;
    }
    drop(sched);

    let routing_id = if publisher_is_pty {
        frame
            .rdi
            .checked_add(u64::from(::sunlight_ipc::PTY_TTY_TAB_BASE))
    } else {
        Some(frame.rdi)
    };
    let tab = match routing_id.and_then(|id| usize::try_from(id).ok()) {
        Some(tab) if tab < crate::process::tty_io::MAX_TTY_TABS => tab,
        _ => return u64::MAX,
    };
    let size = if frame.rdx == 0 {
        None
    } else {
        let Some(size) = ::sunlight_ipc::TerminalWinsize::from_wire(frame.rdx) else {
            return u64::MAX;
        };
        Some(size)
    };
    if crate::process::tty_io::publish_winsize(tab, frame.rsi, size) {
        0
    } else {
        u64::MAX
    }
}

// 160: caller-owned scope begin/status/end/cancel, or trusted PTY delivery.
fn sys_foreground(frame: &mut SyscallFrame) -> u64 {
    let mut sched = crate::sched::SCHEDULER.lock();
    let current = sched.current_process_index().unwrap();
    let broker = sched.processes[current].foreground.incarnation;
    if frame.rdi == 9 {
        if !sched.processes[current].trusted_pty_service || frame.rdx == 0 {
            return u64::MAX;
        }
        let mut live = 0u64;
        let mut descriptors = 0u64;
        for p in &sched.processes {
            if p.foreground.matches_session(broker, frame.rsi, frame.rdx) {
                if !p.is_exiting() {
                    live += 1;
                }
                descriptors += (0..256).filter(|fd| p.fd_table.get(*fd).is_some()).count() as u64;
            }
        }
        return live | (descriptors << 32);
    }
    if frame.rdi == 6 {
        if !sched.processes[current].trusted_pty_service || frame.r8 == 0 {
            return u64::MAX;
        }
        let Some(index) = sched.process_index_by_pid(frame.rsi as usize) else {
            return u64::MAX;
        };
        if sched.processes[index].is_exiting()
            || sched.processes[index].foreground.incarnation != frame.r9
        {
            return u64::MAX;
        }
        let f = &mut sched.processes[index].foreground;
        if f.session != 0 && !f.matches_session(broker, frame.rdx, frame.r8) {
            return u64::MAX;
        }
        f.session_owner = true;
        f.session_broker = broker;
        f.session = frame.rdx;
        f.generation = frame.r8;
        return 0;
    }
    if frame.rdi == 4 {
        if !sched.processes[current].trusted_pty_service || !matches!(frame.r8, 1 | 2) {
            return u64::MAX;
        }
        if frame.rdx == 0 {
            return u64::MAX;
        }
        for index in 0..sched.processes.len() {
            if sched.processes[index]
                .foreground
                .matches_session(broker, frame.rsi, frame.rdx)
                && !sched.processes[index].is_exiting()
                && sched.processes[index].foreground.session_owner
                && sched.processes[index].foreground.member == 0
            {
                sched.cancel_foreground(index, frame.r8 as u8);
                if frame.r8 == 1 {
                    sched.processes[index].foreground.forced_exit = Some(129);
                    let pid = sched.processes[index].pid;
                    sched.wake_for_signal(pid);
                    if let Some(cpu) = sched.live_owner_core(index) {
                        crate::sched::request_reschedule_on(cpu);
                    }
                }
            }
        }
        return 0;
    }
    match frame.rdi {
        0 => {
            if sched.processes[current].is_linux_compat() {
                return u64::MAX;
            }
            sched.processes[current]
                .foreground
                .begin()
                .unwrap_or(u64::MAX)
        }
        1 => u64::from(sched.processes[current].foreground.cancel),
        5 => sched.processes[current].foreground.owned,
        // A member may report fatal execution failure only for the scope it
        // belongs to. No user-provided scope/PID selects this operation.
        8 => {
            let scope = sched.processes[current].foreground.execution();
            if scope == 0 {
                return u64::MAX;
            }
            let Some(owner) = sched
                .processes
                .iter()
                .position(|p| p.foreground.owned == scope && !p.is_exiting())
            else {
                return u64::MAX;
            };
            sched.cancel_foreground(owner, 126);
            0
        }
        7 => {
            let scope = sched.processes[current].foreground.owned;
            if scope == 0 || scope != frame.rsi {
                return u64::MAX;
            }
            let mut live = 0u64;
            let mut descriptors = 0u64;
            for p in &sched.processes {
                if p.foreground.member == scope {
                    if !p.is_exiting() {
                        live += 1;
                    }
                    descriptors +=
                        (0..256).filter(|fd| p.fd_table.get(*fd).is_some()).count() as u64;
                }
            }
            live | (descriptors << 32)
        }

        2 | 3 => {
            if frame.rsi == 0 || frame.rsi != sched.processes[current].foreground.owned {
                return u64::MAX;
            }
            sched.cancel_foreground(current, if frame.rdi == 3 { 2 } else { 1 });
            if frame.rdi == 2 {
                sched.processes[current].foreground.owned = 0;
                sched.processes[current].foreground.cancel = 0;
            }
            0
        }
        _ => u64::MAX,
    }
}

/// PTY-broker-only generation-qualified geometry attachment.
fn sys_tty_attach_process(frame: &mut SyscallFrame) -> u64 {
    let sched = crate::sched::SCHEDULER.lock();
    if !sched.current_process().trusted_pty_service {
        return u64::MAX;
    }
    drop(sched);

    let pid = frame.rdi as usize;
    let Some(routing_id) = frame
        .rsi
        .checked_add(u64::from(::sunlight_ipc::PTY_TTY_TAB_BASE))
    else {
        return u64::MAX;
    };
    let Ok(tab) = u8::try_from(routing_id) else {
        return u64::MAX;
    };
    if frame.rdx == 0 || crate::process::tty_io::winsize(tab as usize, frame.rdx).is_none() {
        return u64::MAX;
    }

    let mut sched = crate::sched::SCHEDULER.lock();
    let Some(index) = sched.process_index_by_pid(pid) else {
        return u64::MAX;
    };
    if matches!(
        sched.processes[index].state,
        ProcessState::Finished | ProcessState::Reaped
    ) {
        return u64::MAX;
    }
    sched.processes[index].tty_tab = Some(tab);
    sched.processes[index].tty_generation = frame.rdx;
    0
}

fn process_winsize(process: &crate::process::Process) -> Option<::sunlight_ipc::TerminalWinsize> {
    let tab = process.tty_tab? as usize;
    if process.tty_generation == 0 {
        // Legacy framebuffer TTY fallback. It has no PTY broker attachment;
        // dynamic graphical terminals always carry a non-zero generation.
        return crate::process::tty_io::winsize(tab, 0)
            .or(Some(::sunlight_ipc::TerminalWinsize::new(80, 25, 0, 0)));
    }
    crate::process::tty_io::winsize(tab, process.tty_generation)
}

fn sys_tty_get_winsize() -> u64 {
    let sched = crate::sched::SCHEDULER.lock();
    process_winsize(sched.current_process()).map_or(u64::MAX, |size| size.to_wire())
}

/// Syscall: Setuid (37)
/// rdi = uid to set
/// Returns 0 on success, -1 on error
fn sys_setuid(frame: &mut SyscallFrame) -> u64 {
    let new_uid = frame.rdi as u32;

    let mut sched = crate::sched::SCHEDULER.lock();
    let process = sched.current_process_mut();
    let current_uid = process.uid;

    // Only root (UID 0) can call setuid for other users
    // Any user can setuid to their own uid
    if current_uid == 0 || new_uid == current_uid {
        process.uid = new_uid;
        crate::serial_println!(
            "[SYSCALL] setuid: pid={} uid {}→{}",
            process.pid,
            current_uid,
            new_uid
        );
        // Credentials are per-process, even for native shared-cwd siblings.
        // Commit and withdrawal share the scheduler guard; stale copyout and
        // queued provisioning cannot observe a changed but still-live grant.
        if current_uid != new_uid {
            let idx = sched.current_process_index().unwrap_or(0);
            crate::ipc::withdraw_vfs_root_profile(idx, &mut sched);
        }
        0
    } else {
        crate::serial_println!(
            "[SYSCALL] setuid: EPERM (uid {} cannot setuid to {})",
            current_uid,
            new_uid
        );
        u64::MAX // -1 (EPERM)
    }
}

/// Syscall: Setgid (38)
/// rdi = gid to set
/// Returns 0 on success, -1 on error
fn sys_setgid(frame: &mut SyscallFrame) -> u64 {
    let new_gid = frame.rdi as u32;

    let mut sched = crate::sched::SCHEDULER.lock();
    let process = sched.current_process_mut();
    let current_uid = process.uid;
    let current_gid = process.gid;

    // Only root (UID 0) can call setgid for other groups
    // Any user can setgid to their own gid
    if current_uid == 0 || new_gid == current_gid {
        process.gid = new_gid;
        crate::serial_println!(
            "[SYSCALL] setgid: pid={} gid {}→{}",
            process.pid,
            current_gid,
            new_gid
        );
        // Credentials are per-process, even for native shared-cwd siblings.
        // Commit and withdrawal share the scheduler guard; stale copyout and
        // queued provisioning cannot observe a changed but still-live grant.
        if current_gid != new_gid {
            let idx = sched.current_process_index().unwrap_or(0);
            crate::ipc::withdraw_vfs_root_profile(idx, &mut sched);
        }
        0
    } else {
        crate::serial_println!(
            "[SYSCALL] setgid: EPERM (uid {} cannot setgid to {})",
            current_uid,
            new_gid
        );
        u64::MAX // -1 (EPERM)
    }
}

fn clamp_nice(raw: i64) -> i8 {
    raw.clamp(-10, 10) as i8
}

/// Syscall: GetNice (84)
/// rdi = pid (0 means current process)
/// Returns signed nice encoded in u64, or u64::MAX on failure.
fn sys_getnice(frame: &mut SyscallFrame) -> u64 {
    let sched = crate::sched::SCHEDULER.lock();

    let current_pid = sched.current_process().pid;
    let current_uid = sched.current_process().uid;
    let target_pid = if frame.rdi == 0 {
        current_pid
    } else {
        frame.rdi as usize
    };

    let Some(target) = sched.processes.iter().find(|p| p.pid == target_pid) else {
        crate::serial_println!("[SYSCALL] getnice: no such pid {}", target_pid);
        return u64::MAX;
    };

    if current_uid != 0 && target.uid != current_uid {
        crate::serial_println!(
            "[SYSCALL] getnice: EPERM current_uid={} target_uid={} pid={}",
            current_uid,
            target.uid,
            target_pid
        );
        return u64::MAX;
    }

    (target.nice as i64) as u64
}

/// Syscall: SetNice (83)
/// rdi = pid (0 means current process)
/// rsi = absolute nice value (kernel clamps to -10..=10)
/// Returns signed nice encoded in u64, or u64::MAX on failure.
fn sys_setnice(frame: &mut SyscallFrame) -> u64 {
    let mut sched = crate::sched::SCHEDULER.lock();

    let current_pid = sched.current_process().pid;
    let current_uid = sched.current_process().uid;
    let target_pid = if frame.rdi == 0 {
        current_pid
    } else {
        frame.rdi as usize
    };
    let new_nice = clamp_nice(frame.rsi as i64);

    let Some(target_idx) = sched.processes.iter().position(|p| p.pid == target_pid) else {
        crate::serial_println!("[SYSCALL] setnice: no such pid {}", target_pid);
        return u64::MAX;
    };

    let target_uid = sched.processes[target_idx].uid;
    let old_nice = sched.processes[target_idx].nice;

    if current_uid != 0 {
        if target_uid != current_uid {
            crate::serial_println!(
                "[SYSCALL] setnice: EPERM cross-uid current_uid={} target_uid={} pid={}",
                current_uid,
                target_uid,
                target_pid
            );
            return u64::MAX;
        }
        if new_nice < old_nice {
            crate::serial_println!(
                "[SYSCALL] setnice: EPERM raise-priority denied uid={} pid={} old={} new={}",
                current_uid,
                target_pid,
                old_nice,
                new_nice
            );
            return u64::MAX;
        }
    }

    sched.processes[target_idx].nice = new_nice;
    crate::serial_println!(
        "[SYSCALL] setnice: pid={} uid={} {}→{}",
        target_pid,
        target_uid,
        old_nice,
        new_nice
    );
    (new_nice as i64) as u64
}

const O_CREAT: u64 = 0x40;
const O_EXCL: u64 = 0x80;
const O_TRUNC: u64 = 0x200;
const O_APPEND: u64 = 0x400;
const O_CLOEXEC: u64 = 0x0008_0000;
const O_NOFOLLOW: u64 = 0x0002_0000;
const O_DIRECTORY: u64 = 0x1_0000;
const O_ACCMODE: u64 = 0x3;
static YAZI_CONFIG_LOOKUP_SEEN: core::sync::atomic::AtomicBool =
    core::sync::atomic::AtomicBool::new(false);
#[cfg(not(feature = "vfs_c2e_candidate"))]
const PRIVATE_SECRET_DIR: &str = "/etc/sunlight";
const PRIVATE_SECRET_MODE: u16 = 0o600;

fn private_secret_child(path: &str) -> bool {
    path.strip_prefix("/etc/sunlight/")
        .map(|name| !name.is_empty() && !name.contains('/'))
        .unwrap_or(false)
}

fn private_secret_temp(path: &str) -> bool {
    private_secret_child(path)
        && path
            .strip_prefix("/etc/sunlight/")
            .map(|name| name.starts_with('.') && name.contains(".tmp."))
            .unwrap_or(false)
}

fn has_host_key_admin() -> bool {
    crate::sched::with_scheduler(|sched| {
        sched
            .current_process()
            .service_lookup_restrictions
            .map(|mask| mask & crate::ipc::ServiceCapability::HostKeyAdmin.bit() != 0)
            .unwrap_or(false)
    })
}

fn has_storage_admin() -> bool {
    crate::sched::with_scheduler(|sched| {
        let caller = sched.current_process();
        ::sunlight_ipc::storage::authorized(caller.uid, caller.service_lookup_restrictions)
    })
}

/// Native StorageCtl (168). Credentials always come from the running process;
/// no caller identity or trust assertion is accepted in the request.
fn sys_storage_ctl(frame: &mut SyscallFrame) -> u64 {
    use ::sunlight_ipc::storage as api;
    if frame.rdi == api::ACCESS_STATUS {
        #[cfg(not(feature = "vfs_c1e2_test"))]
        return (-95i64) as u64;
        #[cfg(feature = "vfs_c1e2_test")]
        {
            use ::sunlight_ipc::vfs_rpc::access;
            if crate::sched::with_scheduler(|sched| {
                sched.current_process().vfs_root_rebased
                    || sched.current_shared_process().vfs_root_rebased
            }) {
                return (-95i64) as u64;
            }
            let length = frame.rsi as usize;
            if !(access::HEADER + 1..=access::MAX).contains(&length) {
                return (-22i64) as u64;
            }
            let mut bytes = alloc::vec![0; length];
            if copy_from_user(frame.rdx, &mut bytes).is_err() {
                return (-14i64) as u64;
            }
            let Some((id, selector, path)) = access::decode(&bytes) else {
                return (-22i64) as u64;
            };
            let operation = crate::ipc::FileOperation::AccessStatus { id, selector, path };
            return service_file(frame, operation, None, None, |frame, completion| {
                if completion.errno != 0 {
                    return (-(completion.errno as i64)) as u64;
                }
                if access::Status::parse(&completion.payload, id).is_none() {
                    return (-5i64) as u64;
                }
                if copy_to_user(frame.rdx, &completion.payload).is_err() {
                    return (-14i64) as u64;
                }
                access::SIZE as u64
            });
        }
    }
    if !api::read_only(frame.rdi) && !has_storage_admin() {
        return (-1i64) as u64;
    }
    if matches!(frame.rdi, api::ENUMERATE | api::INVENTORY) {
        let Some(info) = crate::storage::DEVICES.lock().enumerate(frame.rsi as usize) else {
            return 0;
        };
        let mut record = [0u8; api::INVENTORY_RECORD_SIZE];
        let words = [
            info.id, info.parent, info.start, info.blocks, info.operations,
            info.partition, info.layout, 512,
        ];
        for (slot, word) in record.chunks_exact_mut(8).zip(words) {
            slot.copy_from_slice(&word.to_le_bytes());
        }
        let size = if frame.rdi == api::INVENTORY {
            record[64..80].copy_from_slice(&info.uuid);
            record[80..96].copy_from_slice(&info.type_uuid);
            api::INVENTORY_RECORD_SIZE
        } else {
            api::DEVICE_RECORD_SIZE
        };
        return if copy_to_user(frame.rdx, &record[..size]).is_ok() { 1 } else { (-14i64) as u64 };
    }
    #[cfg(feature = "vfs_c1e2_test")]
    {
        let inventory = matches!(frame.rdi, api::LIST_MOUNTS | api::INVENTORY_MOUNTS);
        let remote_unmount = frame.rdi == api::UNMOUNT && frame.rsi & api::SERVICE_MOUNT_BIT != 0;
        if inventory || remote_unmount {
            if crate::sched::with_scheduler(|sched| {
                sched.current_process().vfs_root_rebased
                    || sched.current_shared_process().vfs_root_rebased
            }) {
                return (-95i64) as u64;
            }
            let operation = if inventory {
                crate::ipc::FileOperation::InventoryStorage { index: frame.rsi }
            } else {
                crate::ipc::FileOperation::UnmountStorage { token: frame.rsi }
            };
            return service_file(frame, operation, None, None, |frame, completion| {
                if completion.errno != 0 || !inventory {
                    return (-(completion.errno as i64)) as u64;
                }
                if completion.result0 == 1 {
                    return if copy_to_user(frame.rdx, &completion.payload).is_ok() {
                        1
                    } else {
                        (-14i64) as u64
                    };
                }
                0
            });
        }
    }
    #[cfg(feature = "vfs_c1e2_test")]
    if matches!(frame.rdi, api::ABORT_PREPARATION | api::PUBLISH_PREPARATION) {
        if frame.rsi == 0 {
            return (-2i64) as u64;
        }
        let operation = if frame.rdi == api::PUBLISH_PREPARATION {
            crate::ipc::FileOperation::PublishStorage { token: frame.rsi }
        } else {
            crate::ipc::FileOperation::AbortStorage { token: frame.rsi }
        };
        return service_file(
            frame,
            operation,
            None,
            None,
            |_, completion| (-(completion.errno as i64)) as u64,
        );
    }
    if frame.rdi == api::AUTOMATIC_MNT_SOURCE {
        #[cfg(feature = "vfs_c2j1b_candidate")]
        return crate::persistent_boot_mount::automatic_mnt_source().unwrap_or(0);
        #[cfg(not(feature = "vfs_c2j1b_candidate"))]
        return 0;
    }
    let target = if frame.rdi == api::MOUNT_FAT32 {
        match read_user_cstr(frame.rdx, api::TARGET_MAX) {
            Ok(bytes) => match alloc::string::String::from_utf8(bytes) {
                Ok(path) => Some(path),
                Err(_) => return (-22i64) as u64,
            },
            Err(_) => return (-14i64) as u64,
        }
    } else {
        None
    };
    #[cfg(not(any(feature = "vfs_c1e1_test", feature = "vfs_c2j2b_candidate")))]
    drop(target);
    #[cfg(feature = "vfs_c2j2b_candidate")]
    let service_mount = if target.is_some() {
        let device = crate::storage::DEVICES.lock().get(frame.rsi);
        let Some(info) = device else { return (-2i64) as u64 };
        let parent = if info.parent == 0 { info.id } else { info.parent };
        if cfg!(feature = "vfs_c2j3a_candidate")
            || parent != crate::VIRTIO_DEVICE_ID.load(core::sync::atomic::Ordering::Acquire)
        {
            if let Err(error) = crate::storage::service_mount_extent(frame.rsi) {
                return crate::storage::error(error);
            }
            true
        } else {
            false
        }
    } else {
        false
    };
    #[cfg(feature = "vfs_c1e1_test")]
    if let Some(path) = target.as_deref().filter(|_| {
        #[cfg(feature = "vfs_c2j2b_candidate")]
        {
            service_mount
        }
        #[cfg(all(feature = "vfs_c1e2_test", not(feature = "vfs_c2j2b_candidate")))]
        {
            let device = crate::storage::DEVICES.lock().get(frame.rsi);
            device.is_some_and(|info| {
                let parent = if info.parent == 0 { info.id } else { info.parent };
                crate::vfs_n1j_test::reserves_storage_parent(parent)
            })
        }
        #[cfg(not(feature = "vfs_c1e2_test"))]
        true
    }) {
        let source = frame.rsi;
        #[cfg(feature = "vfs_c2i1_candidate")]
        if !crate::persistent_boot_mount::permits_target(source, path) {
            return (-1i64) as u64;
        }
        #[cfg(feature = "vfs_c2i1_candidate")]
        let user_data_uid = match crate::persistent_boot_mount::user_data_owner(source, path) {
            Ok(owner) => owner,
            Err(()) => return (-1i64) as u64,
        };
        #[cfg(not(feature = "vfs_c2i1_candidate"))]
        let user_data_uid = None;
        return service_file(
            frame,
            crate::ipc::FileOperation::PrepareStorage { source, path, protected_boot: false, user_data_uid },
            None,
            None,
            |_, completion| {
                if cfg!(feature = "vfs_c1e2_test") && completion.errno == 0 {
                    completion.result1
                } else {
                    (-(completion.errno as i64)) as u64
                }
            },
        );
    }
    (-22i64) as u64
}

#[cfg(feature = "vfs_c2j3a_candidate")]
fn sys_protected_boot_handoff(frame: &mut SyscallFrame) -> u64 {
    use ::sunlight_ipc::storage as api;
    use crate::ipc::FileOperation;
    use core::sync::atomic::{AtomicU64, Ordering};
    static WAITING: AtomicU64 = AtomicU64::new(0);
    static RESUME: AtomicU64 = AtomicU64::new(0);
    if option_env!("SUNLIGHT_QT27") == Some("1") && frame.rdi == 2703 {
        if !crate::sched::with_scheduler(|s| s.current_process().trusted_vfs_service) {
            return (-1i64) as u64;
        }
        WAITING.store(frame.rsi, Ordering::Release);
        return u64::from(RESUME.load(Ordering::Acquire) == frame.rsi);
    }
    if !crate::sched::with_scheduler(|sched| {
        let process = sched.current_process();
        if option_env!("SUNLIGHT_QT27") == Some("1") && matches!(frame.rdi, 2701 | 2901 | 2902 | 2903) &&
            process.uid == 0 && process.ppid == 1 && process.name_str() == "storagectl" {
            return true;
        }
        process.uid == 0 && sched.supervision.is_bootstrap(
            crate::sched::Scheduler::supervision_identity(process),
        )
    }) {
        return (-1i64) as u64;
    }
    if option_env!("SUNLIGHT_QT27") == Some("1") {
        match frame.rdi {
            2900 | 2901 if option_env!("SUNLIGHT_QT27_CASE") == Some("vm") => return crate::sched::with_scheduler(|sched|
                crate::ipc::vfs_registration::map_backing(sched, &crate::capability::CAP_BROKER.lock(), frame.rdx, frame.rdi == 2900)
                    .unwrap_or((-5i64) as u64)),
            2902 if option_env!("SUNLIGHT_QT27_CASE") == Some("vm") => {
                WAITING.store(crate::sched::with_scheduler(|s| s.current_pid()) as u64, Ordering::Release);
                return RESUME.load(Ordering::Acquire);
            }
            2903 if option_env!("SUNLIGHT_QT27_CASE") == Some("vm") => return RESUME.load(Ordering::Acquire),
            2904 if matches!(option_env!("SUNLIGHT_QT27_CASE"), Some("vm" | "linux-cycle")) => return crate::sched::with_scheduler(|_| {
                let obligations = crate::ipc::vfs_registration::backing_obligations();
                if obligations != 0 { return 1; }
                let regions = crate::process::address_space::AddressSpace::immutable_region_count();
                let pmm = crate::PMM.lock();
                let original = pmm.owned_frame_count(frame.rsi as u32);
                let replacement = pmm.owned_frame_count(frame.rdx as u32);
                let refs = pmm.backing_reference_count();
                crate::serial_println!("[QT29] final obligations={} mapped_regions={} pmm_refs={} child_owned_frames=[{},{}]",
                    obligations, regions, refs, original, replacement);
                assert_eq!((regions, refs, original, replacement), (0, 0, 0, 0));
                0
            }),
            2704 => return WAITING.load(Ordering::Acquire),
            2705 => { RESUME.store(frame.rdx, Ordering::Release); return 0; }
            2701 => {
                let Ok(fd) = i32::try_from(frame.rsi) else { return (-9i64) as u64 };
                let Some((token, authority, rights)) = service_fd(fd) else { return (-9i64) as u64 };
                if !rights.contains(crate::process::fd_table::CapRights::new(
                    crate::process::fd_table::CapRights::READ)) { return (-13i64) as u64; }
                return service_file(frame, FileOperation::AcquireBacking {
                    token, offset: 0, length: api::runtime_resource::SIZE as u64,
                }, Some(authority), None, |_, reply| {
                    if reply.errno == 0 { reply.result0 } else { (-(reply.errno as i64)) as u64 }
                });
            }
            2702 => return crate::sched::with_scheduler(|sched| {
                let caps = crate::capability::CAP_BROKER.lock();
                if crate::ipc::vfs_registration::release_caller_backing(sched, &caps, frame.rdx) {
                    0
                } else { (-5i64) as u64 }
            }),
            _ => {}
        }
    }
    if matches!(frame.rdi, api::PUBLISH_RUNTIME | api::RETIRE_RUNTIME) {
        use crate::process::fd_table::CapRights;
        let Ok(fd) = i32::try_from(frame.rsi) else { return (-9i64) as u64 };
        let Some((token, authority, rights)) = service_fd(fd) else { return (-9i64) as u64 };
        if !rights.contains(CapRights::new(CapRights::WRITE)) { return (-13i64) as u64; }
        let operation = if frame.rdi == api::RETIRE_RUNTIME {
            FileOperation::RetireRuntime { token, generation: frame.rdx }
        } else {
            FileOperation::PublishRuntime { token, artifact: frame.rdx }
        };
        return service_file(frame, operation, Some(authority), None, |_, reply| {
            if option_env!("SUNLIGHT_QT18_CENSUS") == Some("1") && reply.errno == 0 {
                let (rows, refs) = crate::process::fd_table::FdTable::service_description_counts();
                crate::serial_println!("[RUNTIME-CENSUS] op={} generation={} descriptions={} refs={}",
                    reply.op, reply.result0, rows, refs);
            }
            if reply.errno == 0 { reply.result0 } else { (-(reply.errno as i64)) as u64 }
        });
    }
    if !crate::persistent_boot_mount::protected_boot_required() {
        return 0;
    }
    let operation = match frame.rdi {
        api::MOUNT_FAT32 if frame.rsi == 0 => {
            let Some((source, path)) = crate::vfs_n1j_test::protected_boot() else {
                return (-5i64) as u64;
            };
            FileOperation::PrepareStorage { source, path, protected_boot: true, user_data_uid: None }
        }
        api::PUBLISH_PREPARATION if frame.rsi != 0 => FileOperation::PublishStorage { token: frame.rsi },
        api::ABORT_PREPARATION if frame.rsi != 0 => FileOperation::AbortStorage { token: frame.rsi },
        _ => return (-22i64) as u64,
    };
    let prepare = frame.rdi == api::MOUNT_FAT32;
    service_file(frame, operation, None, None, |_, reply| {
        if prepare && reply.errno == 0 {
            reply.result1
        } else {
            (-(reply.errno as i64)) as u64
        }
    })
}

/// Syscall: open (40).
/// rdi = pathname (user-space pointer), rsi = flags, rdx = creation mode
fn sys_open(frame: &mut SyscallFrame) -> u64 {
    let path_bytes = match read_user_cstr(frame.rdi, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return user_memory_failure(error),
    };
    let raw = match core::str::from_utf8(&path_bytes) {
        Ok(s) => s,
        Err(_) => return service_errno_raw(22, current_is_linux()),
    };
    let (flags, mode) = (frame.rsi, frame.rdx);
    if file_open_routed() || (downloads_cwd() && !raw.starts_with('/')) {
        return open_resolved_path(frame, raw, flags, mode);
    }
    let path = resolve_current_path(raw);
    open_resolved_path(frame, &path, flags, mode)
}

fn downloads_cwd() -> bool {
    cfg!(feature = "vfs_c2e_candidate")
        && crate::sched::with_scheduler(|sched| sched.current_shared_process().vfs_downloads_cwd)
}

fn file_open_routed() -> bool {
    crate::sched::with_scheduler(|sched| sched.current_process().vfs_file_routed)
}

#[cfg(feature = "vfs_c2e_candidate")]
fn downloads_route(path: &str) -> bool {
    sunlight_fs::path::service_downloads(path)
}

fn downloads_route_valid(path: &str) -> bool {
    sunlight_fs::path::validate_absolute(path).is_ok()
        && !path.contains("//")
        && !crate::sched::with_scheduler(|sched| {
            sched.current_process().vfs_root_rebased
                || sched.current_shared_process().vfs_root_rebased
        })
}

fn open_resolved_path(frame: &mut SyscallFrame, path: &str, flags: u64, mode: u64) -> u64 {
    let linux = current_is_linux();
    if path == crate::process::mmap::SHARED_PAGE_PATH {
        use crate::process::fd_table::{CapRights, FileHandle};
        let allowed_flags = O_ACCMODE | O_CLOEXEC;
        if flags & !allowed_flags != 0 || flags & O_ACCMODE != 0 && flags & O_ACCMODE != 2 {
            return service_errno_raw(22, linux);
        }
        let mut sched = crate::sched::SCHEDULER.lock();
        if sched.current_process().uid != 0 {
            return service_errno_raw(13, linux);
        }
        let mut rights = CapRights::READ | CapRights::MMAP_R;
        if flags & O_ACCMODE == 2 {
            rights |= CapRights::WRITE | CapRights::MMAP_W;
        }
        return sched.current_shared_process_mut().fd_table
            .open(FileHandle::SHARED_PAGE, CapRights::new(rights), flags as u32)
            .map_or(if linux { linux_errno(24) } else { u64::MAX }, |fd| fd as u64);
    }
    if path == "/dev/null" && current_is_linux() {
        use crate::process::fd_table::{CapRights, FileHandle};
        let Ok(open) = sunlight_compat_linux::open_flags::parse(flags) else {
            return linux_errno(22);
        };
        if open.directory {
            return linux_errno(20);
        }
        if open.create && open.exclusive {
            return linux_errno(17);
        }
        let mut rights = CapRights::FSTAT;
        if open.read {
            rights |= CapRights::READ;
        }
        if open.write {
            rights |= CapRights::WRITE;
        }
        return crate::sched::SCHEDULER.lock().current_shared_process_mut().fd_table
            .open(FileHandle::NULL_DEVICE, CapRights::new(rights), flags as u32)
            .map_or(linux_errno(24), |fd| fd as u64);
    }
    if procfs::owns(path) && current_is_linux() {
        // This namespace is kernel virtual: no native VFS or service traversal.
        return procfs::open(frame, path, flags);
    }
    if private_secret_child(path) {
        use ::sunlight_ipc::vfs_rpc::file_transport as api;
        let linux = current_is_linux();
        if !has_host_key_admin() || flags & !(O_CLOEXEC | O_NOFOLLOW) != 0
            || api::private_temp(path) || !downloads_route_valid(path)
        {
            return service_errno_raw(13, linux);
        }
        return service_file(
            frame,
            crate::ipc::FileOperation::Open {
                anchor: 0, path, access: api::ACCESS_READ | api::OPEN_PRIVATE, mode: 0,
            },
            None, Some((api::ACCESS_READ, flags as u32 & O_CLOEXEC as u32)),
            |_, done| {
                if done.errno == 0 { done.result0 } else { service_errno_raw(done.errno, linux) }
            },
        );
    }
    if file_open_routed() || (downloads_cwd() && !path.starts_with('/')) {
        return service_open(frame, path, flags, mode, current_is_linux());
    }
    #[cfg(feature = "vfs_c2e_candidate")]
    if downloads_route(path) {
        if !downloads_route_valid(path) {
            return service_errno_raw(22, linux);
        }
        return service_open(frame, path, flags, mode, current_is_linux());
    }
    service_errno_raw(5, current_is_linux())
}


/// Create an exclusive mode-0600 private staging file.  The restricted
/// directory and capability check keep this operation from becoming a generic
/// privileged file-creation deputy.
fn sys_secret_create(frame: &mut SyscallFrame) -> u64 {
    let path_bytes = match read_user_cstr(frame.rdi, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return user_memory_failure(error),
    };
    let path = match core::str::from_utf8(&path_bytes) {
        Ok(path) if private_secret_temp(path) => path,
        _ => return u64::MAX,
    };
    if frame.rsi as u16 != PRIVATE_SECRET_MODE || !has_host_key_admin() {
        return u64::MAX;
    }
    use ::sunlight_ipc::vfs_rpc::file_transport as api;
    if !downloads_route_valid(path) {
        return u64::MAX;
    }
    service_file(
        frame,
        crate::ipc::FileOperation::Open {
            anchor: 0, path, mode: u64::from(PRIVATE_SECRET_MODE),
            access: api::OPEN_PRIVATE | api::ACCESS_WRITE | api::OPEN_CREATE | api::OPEN_EXCLUSIVE,
        },
        None, Some((api::ACCESS_WRITE, O_CLOEXEC as u32)),
        |_, done| secret_service_result(done.errno, done.result0),
    )
}

/// Publish a private temp file. rdi=temporary path, rsi=destination path,
/// rdx=mode, r10=0 create-if-absent / 1 replace-existing.
fn sys_secret_publish(frame: &mut SyscallFrame) -> u64 {
    let temp_bytes = match read_user_cstr(frame.rdi, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return user_memory_failure(error),
    };
    let destination_bytes = match read_user_cstr(frame.rsi, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return user_memory_failure(error),
    };
    let temp = match core::str::from_utf8(&temp_bytes) {
        Ok(path) if private_secret_temp(path) => path,
        _ => return u64::MAX,
    };
    let destination = match core::str::from_utf8(&destination_bytes) {
        Ok(path) if private_secret_child(path) && !private_secret_temp(path) => path,
        _ => return u64::MAX,
    };
    if frame.rdx as u16 != PRIVATE_SECRET_MODE || frame.r10 > 1 || !has_host_key_admin() {
        return u64::MAX;
    }
    use crate::process::fd_table::CapRights;
    let Ok(fd) = i32::try_from(frame.r8) else { return u64::MAX };
    let Some((token, authority, rights)) = service_fd(fd) else { return u64::MAX };
    if !rights.contains(CapRights::new(CapRights::WRITE))
        || !downloads_route_valid(temp) || !downloads_route_valid(destination)
    {
        return u64::MAX;
    }
    let mut paths = alloc::string::String::new();
    if paths.try_reserve_exact(temp.len() + 1 + destination.len()).is_err() {
        return u64::MAX;
    }
    paths.push_str(temp);
    paths.push('\0');
    paths.push_str(destination);
    service_file(
        frame,
        crate::ipc::FileOperation::PublishPrivate {
            token, paths: &paths, replace: frame.r10 == 1,
        },
        Some(authority), None,
        |_, done| secret_service_result(done.errno, done.result0),
    )
}

fn secret_service_result(errno: u64, result: u64) -> u64 {
    match errno {
        0 => result,
        17 => u64::MAX - 1,
        _ => u64::MAX,
    }
}

fn sys_secret_remove_temp(frame: &mut SyscallFrame) -> u64 {
    let path_bytes = match read_user_cstr(frame.rdi, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return user_memory_failure(error),
    };
    // Only the description owner can discard a stage. The empty-path query
    // tells libc to keep the staging descriptor open through publication.
    if path_bytes.is_empty() && has_host_key_admin() {
        1
    } else {
        u64::MAX
    }
}

/// Linux x86-64 statfs from the caller's retained service namespace.
fn sys_linux_statfs(frame: &mut SyscallFrame) -> u64 {
    let out = frame.rsi;
    let bytes = match read_user_cstr(frame.rdi, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return user_memory_failure(error),
    };
    let Ok(path) = core::str::from_utf8(&bytes) else {
        return linux_errno(22);
    };
    if path.is_empty() {
        return linux_errno(2);
    }
    service_mount_observation(frame, Some(path), |sched, completion| {
        let word = |offset| u32::from_le_bytes(
            completion.payload[offset..offset + 4].try_into().unwrap(),
        );
        let record = linux_statfs_record(word(12), word(0), word(4), word(8));
        let copied = crate::memory::user::current_hhdm().and_then(|hhdm| {
            crate::memory::user::copy_to_process_bytes(sched.current_process(), hhdm, out, &record)
        });
        copied.map_or_else(|error| user_memory_failure_for(true, error), |()| 0)
    })
}

fn linux_statfs_record(fs_type: u32, unit: u32, blocks: u32, free: u32) -> [u8; 120] {
    let mut record = [0u8; 120];
    for (offset, value) in [
        (0, u64::from(fs_type)),
        (8, u64::from(unit)),
        (16, u64::from(blocks)),
        (24, u64::from(free)),
        (32, u64::from(free)),
        (64, 255),
        (72, u64::from(unit)),
    ] {
        record[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
    }
    record
}

fn service_mount_observation(
    frame: &mut SyscallFrame,
    path: Option<&str>,
    complete: impl FnOnce(&mut crate::sched::Scheduler, crate::ipc::FileCompletion) -> u64,
) -> u64 {
    let mut sched = crate::sched::SCHEDULER.lock();
    let caps = crate::capability::CAP_BROKER.lock();
    let pid = sched.current_pid();
    let result = crate::ipc::vfs_file_call(
        pid, crate::ipc::FileOperation::ObserveMount { path }, None, &mut sched, &caps,
        |_, _, _| Err(5),
    );
    match result {
        Ok(crate::ipc::FileCall::Pending) => {
            sched.account_and_apply_churn_penalty();
            let tick = sched.global_tick;
            if let Some(index) = sched.current_process_index() {
                sched.processes[index].block_start_tick = tick;
                sched.remove_from_ready_queues(index);
            }
            frame.rcx = frame.rcx.saturating_sub(2);
            crate::sched::request_reschedule();
            frame.rax
        }
        Ok(crate::ipc::FileCall::Complete(completion)) if completion.errno == 0 => {
            complete(&mut sched, completion)
        }
        Ok(crate::ipc::FileCall::Complete(completion)) => linux_errno(completion.errno),
        Err(_) => linux_errno(5),
    }
}

/// Read-only canonical observation. Capacity includes the terminating NUL;
/// short output buffers are untouched, and success returns payload length.
fn sys_resolve_path(frame: &mut SyscallFrame) -> u64 {
    if frame.rsi == 0 || frame.rdx == 0 || frame.r10 & !1 != 0 {
        return ERR_EINVAL;
    }
    let bytes = match read_user_cstr(frame.rdi, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(crate::memory::user::UserMemoryError::StringTooLong) => return ERR_ERANGE,
        Err(error) => return user_memory_failure(error),
    };
    let path = match core::str::from_utf8(&bytes) {
        Ok(path) => path,
        Err(_) => return ERR_EINVAL,
    };
    if path.is_empty() {
        return ERR_NOENT;
    }
    #[cfg(feature = "vfs_c2e_candidate")]
    if file_open_routed() || (downloads_cwd() && !path.starts_with('/')) {
        return service_file(
            frame, crate::ipc::FileOperation::ResolvePath { path, directory: frame.r10 != 0, access_mode: 0 },
            None, None, |frame, mut done| {
                if done.errno != 0 {
                    return service_errno_raw(done.errno, false);
                }
                if done.payload.len() as u64 >= frame.rdx {
                    return ERR_ERANGE;
                }
                if done.payload.try_reserve(1).is_err() {
                    return ERR_ENOMEM;
                }
                done.payload.push(0);
                copy_to_user(frame.rsi, &done.payload).map_or_else(|error| error, |_| done.result0)
            },
        );
    }
    ERR_EIO
}

fn sys_chdir(frame: &mut SyscallFrame) -> u64 {
    sys_service_directory_transition(frame, false)
}

fn sys_service_directory_transition(frame: &mut SyscallFrame, root: bool) -> u64 {
    use ::sunlight_ipc::vfs_rpc::chdir_transport::Kind;
    let kind = if root { Kind::Root } else { Kind::Directory };
    let origin = (frame.rcx, frame.rdi);
    let account = |sched: &mut crate::sched::Scheduler| {
        sched.account_and_apply_churn_penalty();
        let tick = sched.global_tick;
        if let Some(idx) = sched.current_process_index() {
            sched.processes[idx].block_start_tick = tick;
            sched.remove_from_ready_queues(idx);
        }
    };
    let resumed = {
        let mut sched = crate::sched::SCHEDULER.lock();
        let pid = sched.current_pid();
        let result = crate::ipc::vfs_chdir_resume(pid, origin, kind, &mut sched);
        if matches!(result, Ok(Some(None))) {
            account(&mut sched);
        }
        result
    };
    let result = match resumed {
        Ok(Some(result)) => Ok(result),
        Err(error) => Err(error),
        Ok(None) => {
            if root && crate::sched::with_scheduler(|s| s.current_process().uid != 0) {
                return ERR_EACCES;
            }
            let bytes = match read_user_cstr(frame.rdi, USER_PATH_MAX) {
                Ok(bytes) => bytes,
                Err(error) => return user_memory_failure(error),
            };
            let mut sched = crate::sched::SCHEDULER.lock();
            let pid = sched.current_pid();
            let idx = sched.current_process_index().unwrap();
            let owner = sched.shared_process_index(idx);
            let service = root
                || sched.processes[idx].vfs_stat_routed
                || sched.processes[owner].vfs_stat_routed
                || sched.processes[owner].vfs_downloads_cwd;
            let path = match core::str::from_utf8(&bytes) {
                Ok(path) if !path.is_empty() => path,
                _ if service => return ERR_EINVAL,
                Ok(_) => return ERR_NOENT,
                Err(_) => return u64::MAX,
            };
            use crate::ipc::DirectoryRoute;
            let route = if root {
                Ok(DirectoryRoute::Service(
                    kind,
                    alloc::borrow::Cow::Borrowed(path),
                ))
            } else {
                crate::ipc::route_vfs_directory(&sched, idx, path, || Err(ERR_EIO))
            };
            let (kind, path) = match route {
                Ok(DirectoryRoute::Service(kind, path)) => (kind, path),
                Ok(DirectoryRoute::Legacy(_)) => return ERR_EIO,
                Err(error) => return error,
            };
            let caps = crate::capability::CAP_BROKER.lock();
            let result = crate::ipc::vfs_chdir_call(pid, &path, origin, kind, &mut sched, &caps);
            if matches!(result, Ok(None)) {
                account(&mut sched);
            }
            result
        }
    };
    match result {
        Ok(None) => {
            frame.rcx = frame.rcx.saturating_sub(2);
            crate::sched::request_reschedule();
            frame.rax
        }
        Ok(Some(0)) => 0,
        Ok(Some(2)) => ERR_NOENT,
        Ok(Some(20)) => ERR_ENOTDIR,
        Ok(Some(13 | 1)) => ERR_EACCES,
        Ok(Some(12)) | Err(crate::ipc::StatError::Capacity) => ERR_ENOMEM,
        Ok(Some(22 | 36)) => ERR_EINVAL,
        Err(
            crate::ipc::StatError::Identity
            | crate::ipc::StatError::Prepare
            | crate::ipc::StatError::Busy,
        ) => u64::MAX - 1,
        _ => ERR_EIO,
    }
}

fn sys_getcwd(frame: &mut SyscallFrame) -> u64 {
    let buf_len = frame.rsi as usize;
    if frame.rdi == 0 || buf_len == 0 {
        return ERR_EINVAL;
    }
    let cwd = crate::sched::with_scheduler(|s| s.current_shared_process().cwd.clone());
    let bytes = cwd.as_bytes();
    if bytes.len() >= buf_len {
        return ERR_ERANGE;
    }
    let copy_len = bytes.len().min(buf_len - 1);
    let mut output = alloc::vec::Vec::new();
    if output.try_reserve_exact(copy_len + 1).is_err() {
        return ERR_EIO;
    }
    output.extend_from_slice(&bytes[..copy_len]);
    output.push(0);
    if let Err(error) = copy_to_user(frame.rdi, &output) {
        return error;
    }
    frame.rdi // return buf pointer per Linux getcwd ABI
}

/// Copied regular-file continuation for explicitly selected callers. The kernel
/// owns admission, parking and completion; the service owns the description,
/// offset and backend lifetime. Only validated, initialized bytes reach user
/// memory, and a failed user copy never retransmits an executed operation.
type ServiceFdAuthority = (::sunlight_ipc::vfs_rpc::lifecycle::Caller, u64);

fn qt19_trace_file(sched: &crate::sched::Scheduler) -> bool {
    use core::sync::atomic::{AtomicUsize, Ordering};
    static REMAINING: AtomicUsize = AtomicUsize::new(192);
    option_env!("SUNLIGHT_QT19_TRACE") == Some("1")
        && !sched.supervision.is_bootstrap(
            crate::sched::Scheduler::supervision_identity(sched.current_process()),
        )
        && REMAINING.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |remaining| {
            remaining.checked_sub(1)
        }).is_ok()
}

fn service_file(
    frame: &mut SyscallFrame,
    operation: crate::ipc::FileOperation<'_>,
    descriptor: Option<ServiceFdAuthority>,
    open_flags: Option<(u64, u32)>,
    complete: impl FnOnce(&mut SyscallFrame, crate::ipc::FileCompletion) -> u64,
) -> u64 {
    let result = {
        let mut sched = crate::sched::SCHEDULER.lock();
        let caps = crate::capability::CAP_BROKER.lock();
        let pid = sched.current_pid();
        let open_path = match &operation {
            // An install-only entry carries no path and never publishes.
            crate::ipc::FileOperation::Open { path, .. } if !path.is_empty() => Some(*path),
            _ => None,
        };
        let result = crate::ipc::vfs_file_call(
            pid, operation, descriptor, &mut sched, &caps,
            |sched, token, epoch| {
                let (access, flags) = open_flags.ok_or(5u64)?;
                let result = install_service_fd(sched, token, epoch, access, flags);
                if let (Ok(fd), Some(path)) = (result, open_path) {
                    if qt19_trace_file(sched) {
                        let process = sched.current_process();
                        crate::serial_println!("[QT19-FD] open owner={:?} name={} fd={fd} token={token} epoch={epoch} path={path:?}",
                            crate::ipc::vfs_process_identity(process), process.name_str());
                    }
                }
                result
            },
        );
        if matches!(result, Ok(crate::ipc::FileCall::Pending)) {
            sched.account_and_apply_churn_penalty();
            let tick = sched.global_tick;
            if let Some(idx) = sched.current_process_index() {
                sched.processes[idx].block_start_tick = tick;
                sched.remove_from_ready_queues(idx);
            }
        }
        result
    };
    match result {
        Ok(crate::ipc::FileCall::Pending) => {
            frame.rcx = frame.rcx.saturating_sub(2);
            crate::sched::request_reschedule();
            frame.rax
        }
        Ok(crate::ipc::FileCall::Complete(completion)) => complete(frame, completion),
        Err(_) => service_errno_raw(5, current_is_linux()),
    }
}

#[cfg(all(debug_assertions, feature = "vfs_d1b_test"))]
fn descriptor_probe_pread(frame: &mut SyscallFrame) -> u64 {
    use crate::process::fd_table::CapRights;
    use ::sunlight_ipc::vfs_rpc::file_transport::IO_BYTES;

    if !crate::sched::with_scheduler(|sched| sched.current_process().vfs_file_routed) {
        return ERR_EACCES;
    }
    let Some((token, authority, rights)) = service_fd(frame.rdi as i32) else {
        return ERR_EBADF;
    };
    if !rights.contains(CapRights::new(CapRights::READ)) {
        return ERR_EACCES;
    }
    if frame.rdx == 0 {
        return 0;
    }
    if frame.rdx > isize::MAX as u64 || frame.r10 > i64::MAX as u64 {
        return ERR_EINVAL;
    }
    let operation = crate::ipc::FileOperation::Pread {
        token,
        offset: frame.r10,
        length: (frame.rdx as usize).min(IO_BYTES),
    };
    service_file(frame, operation, Some(authority), None, |frame, completion| {
        if completion.errno != 0 {
            return service_errno_raw(completion.errno, false);
        }
        match copy_to_user(frame.rsi, &completion.payload) {
            Ok(()) => completion.result0,
            Err(error) => error,
        }
    })
}

fn current_is_linux() -> bool {
    crate::sched::with_scheduler(|sched| sched.current_process().is_linux_compat())
}

/// Resolve the opaque token for a service-backed descriptor without exposing
/// the backend handle. Returns the caller's rights for capability checks.
fn service_fd(fd: i32) -> Option<(u64, ServiceFdAuthority, crate::process::fd_table::CapRights)> {
    service_fd_with_status(fd).map(|(token, authority, rights, _)| (token, authority, rights))
}

fn service_fd_with_status(
    fd: i32,
) -> Option<(u64, ServiceFdAuthority, crate::process::fd_table::CapRights, u32)> {
    let sched = crate::sched::SCHEDULER.lock();
    let table = &sched.current_shared_process().fd_table;
    let entry = table.get(fd)?;
    if !entry.handle.is_service() {
        return None;
    }
    let (token, epoch) = crate::process::fd_table::service_description(entry.handle.service_index())?;
    // The descriptor lives in this slot's table. A shared table names its
    // owner here, never the issuing worker, so the service sees the exact
    // caller that admitted the op. The opaque token still proves the object.
    let caller = crate::ipc::shared_descriptor_caller(&sched)?;
    Some((token, (caller, epoch), entry.rights, table.status_flags(fd).unwrap_or(0)))
}

fn service_errno_raw(errno: u64, is_linux: bool) -> u64 {
    if is_linux {
        return linux_errno(errno);
    }
    match errno {
        2 => ERR_NOENT,
        9 => ERR_EBADF,
        13 => ERR_EACCES,
        16 => ERR_EBUSY,
        17 => ERR_EEXIST,
        95 => ERR_EOPNOTSUPP,
        20 => ERR_ENOTDIR,
        21 => ERR_EISDIR,
        22 => ERR_EINVAL,
        28 => ERR_ENOSPC,
        12 => ERR_ENOMEM,
        _ => ERR_EIO,
    }
}

fn install_service_fd(
    sched: &mut crate::sched::Scheduler,
    token: u64,
    epoch: u64,
    access: u64,
    flags: u32,
) -> Result<u64, u64> {
    use crate::process::fd_table::CapRights;
    use ::sunlight_ipc::vfs_rpc::file_transport as api;
    let mut rights = CapRights::FSTAT;
    if access & api::ACCESS_READ != 0 {
        rights |= CapRights::READ;
    }
    if access & api::ACCESS_WRITE != 0 {
        rights |= CapRights::WRITE;
    }
    match sched.current_shared_process_mut().fd_table.open_service(
        token,
        epoch,
        CapRights::new(rights),
        flags,
    ) {
        Ok(fd) => {
            #[cfg(feature = "vfs_c2j3a_native_io_test")]
            crate::serial_println!(
                "[BOOT-IO] installed service description pid={} linux={} fd={} epoch={}",
                sched.current_pid(), sched.current_process().is_linux_compat(), fd, epoch,
            );
            Ok(fd as u64)
        }
        Err(_) => Err(24),
    }
}

/// Admission and descriptor installation for a copied native/Linux open.
fn service_open(frame: &mut SyscallFrame, path: &str, flags: u64, mode: u64, is_linux: bool) -> u64 {
    service_open_at(frame, path, flags, mode, is_linux, None)
}

fn service_open_at(
    frame: &mut SyscallFrame,
    path: &str,
    flags: u64,
    mode: u64,
    is_linux: bool,
    directory: Option<(u64, ServiceFdAuthority)>,
) -> u64 {
    service_open_publish(frame, path, flags, mode, is_linux, directory)
}

fn service_open_publish(
    frame: &mut SyscallFrame,
    path: &str,
    flags: u64,
    mode: u64,
    is_linux: bool,
    directory: Option<(u64, ServiceFdAuthority)>,
) -> u64 {
    use ::sunlight_ipc::vfs_rpc::file_transport as api;
    let parsed = if is_linux {
        sunlight_compat_linux::open_flags::parse(flags)
    // The service namespace has no symlink objects. Preserve NOFOLLOW in the
    // descriptor status as on the copied Linux path.
    } else if flags & !(O_ACCMODE | O_CREAT | O_EXCL | O_TRUNC | O_APPEND | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW) == 0 {
        sunlight_compat_linux::open_flags::parse(flags)
    } else {
        return service_errno_raw(95, is_linux);
    };
    let Ok(parsed) = parsed else {
        return service_errno_raw(22, is_linux);
    };
    if parsed.directory && (!cfg!(feature = "vfs_c2e_candidate")
            || parsed.write || parsed.create || parsed.exclusive || parsed.truncate
            || parsed.status & O_APPEND as u32 != 0)
    {
        return service_errno_raw(95, is_linux);
    }
    let descriptor_flags = parsed.status | if parsed.cloexec { O_CLOEXEC as u32 } else { 0 };
    let (read, write) = (parsed.read, parsed.write);
    let access = match (read, write) {
        (true, true) => api::ACCESS_READ | api::ACCESS_WRITE,
        (true, false) => api::ACCESS_READ,
        _ => api::ACCESS_WRITE,
    };
    let mut options = access;
    #[cfg(feature = "vfs_c2k2b2_candidate")]
    if !is_linux
        && (api::KV_STATE_LOGS.contains(&path) || api::KV_SESSION_LOGS.contains(&path))
        && crate::sched::with_scheduler(|sched| sched.current_process().trusted_kv_service)
    {
        options |= api::OPEN_TRUSTED_KV;
    }
    if parsed.directory {
        options |= api::OPEN_DIRECTORY;
    }
    if parsed.create {
        options |= api::OPEN_CREATE;
    }
    if parsed.exclusive {
        options |= api::OPEN_EXCLUSIVE;
    }
    if parsed.truncate {
        options |= api::OPEN_TRUNCATE;
    }
    if options & api::OPEN_TRUSTED_KV == 0 && (parsed.create || parsed.truncate) && has_storage_admin() {
        options |= api::OPEN_STORAGE_ADMIN;
    }
    let mode = if parsed.create {
        let permissions = mode & 0o777;
        if permissions == 0 && !is_linux { 0o644 } else { permissions }
    } else {
        0
    };
    service_file(
        frame,
        crate::ipc::FileOperation::Open {
            anchor: directory.map_or(0, |(token, _)| token),
            path,
            access: options,
            mode,
        },
        directory.map(|(_, authority)| authority),
        Some((access, descriptor_flags)),
        move |_frame, completion| {
            if completion.errno != 0 {
                return service_errno_raw(completion.errno, is_linux);
            }
            completion.result0
        },
    )
}

/// Copied metadata pilot within the provisioned root/cwd.
fn sys_vfs_stat(frame: &mut SyscallFrame) -> u64 {
    use ::sunlight_ipc::vfs_rpc::{response::METADATA_BYTES, stat_transport as api};
    let mut path_bytes = [0; api::MAX_LOOKUP_PATH];
    let path = if frame.rdi == api::PATH_METADATA {
        let Some(length) = api::path_length(frame.rdx, frame.r9, [frame.r10, frame.r12]) else {
            return api::INVALID;
        };
        if let Err(error) = copy_from_user(frame.r8, &mut path_bytes[..length]) {
            return error;
        }
        match core::str::from_utf8(&path_bytes[..length]) {
            Ok(path) if !path.as_bytes().contains(&0) => path,
            _ => return api::INVALID,
        }
    } else {
        if api::copy_length(
            frame.rdi,
            frame.r8,
            frame.rdx,
            [frame.r9, frame.r10, frame.r12],
        )
        .is_none()
        {
            return api::INVALID;
        }
        "/"
    };
    match frame.rdi {
        api::ROOT_METADATA | api::PATH_METADATA => {
            let result = {
                let mut sched = crate::sched::SCHEDULER.lock();
                let caps = crate::capability::CAP_BROKER.lock();
                let pid = sched.current_pid();
                let result = crate::ipc::stat_path_call(pid, path, &mut sched, &caps);
                if matches!(result, Ok(crate::ipc::StatCall::Pending)) {
                    sched.account_and_apply_churn_penalty();
                    let tick = sched.global_tick;
                    if let Some(idx) = sched.current_process_index() {
                        sched.processes[idx].block_start_tick = tick;
                        sched.remove_from_ready_queues(idx);
                    }
                }
                result
            };
            match result {
                Ok(crate::ipc::StatCall::Pending) => {
                    crate::sched::request_reschedule();
                    api::PENDING
                }
                Ok(crate::ipc::StatCall::Complete(mut completion)) => {
                    let caller = completion.caller();
                    let result = match completion.bytes() {
                        Ok(bytes) => {
                            crate::memory::user::copy_to_current_checked(frame.rsi, &bytes, |p| {
                                !p.is_exiting()
                                    && p.vfs_root_metadata
                                    && crate::ipc::vfs_process_identity(p) == caller
                            })
                            .map(|_| 0)
                            .unwrap_or_else(user_memory_failure)
                        }
                        Err(error) => error,
                    };
                    // Completion owns resources beyond all lifecycle and copy
                    // guards; releasing the final namespace pin records cleanup.
                    drop(completion);
                    crate::ipc::reconcile_vfs_namespaces();
                    crate::serial_println!(
                        "[VFS-RPC] root stat result caller={} status={:#x}",
                        caller.pid,
                        result
                    );
                    result
                }
                Err(crate::ipc::StatError::Prepare) | Err(crate::ipc::StatError::Identity) => {
                    api::NOT_READY
                }
                Err(_) => api::IO_ERROR,
            }
        }
        api::NEXT => {
            let mut packet = [0; api::PACKET_BYTES];
            let (pid, result) = {
                let sched = crate::sched::SCHEDULER.lock();
                let caps = crate::capability::CAP_BROKER.lock();
                let pid = sched.current_pid();
                (
                    pid,
                    crate::ipc::vfs_take_stat(pid, frame.r8, &mut packet[8..], &sched, &caps),
                )
            };
            match result {
                Ok(Some((_, length))) => {
                    packet[..8].copy_from_slice(&(length as u64).to_le_bytes());
                    if let Err(error) = copy_to_user(frame.rsi, &packet) {
                        let mut sched = crate::sched::SCHEDULER.lock();
                        let caps = crate::capability::CAP_BROKER.lock();
                        crate::ipc::stat_copy_failed(pid, frame.r8, &mut sched, &caps);
                        return error;
                    }
                    #[cfg(feature = "cpu_accounting_diag")]
                    crate::telemetry::vfs_activity::copied(pid, packet.len(), true);
                    0
                }
                Ok(None) => api::EMPTY,
                Err(_) => api::INVALID,
            }
        }
        api::COMPLETE => {
            let mut bytes = [0; api::REPLY_BYTES];
            if let Err(error) = copy_from_user(frame.rsi, &mut bytes) {
                return error;
            }
            // Preserve the raw correlation ID even for malformed output lengths
            // or padding. Only the authenticated bound request can be failed.
            let mut words = [0; 4];
            for (word, chunk) in words.iter_mut().zip(bytes[..32].chunks_exact(8)) {
                *word = u64::from_le_bytes(chunk.try_into().unwrap());
            }
            let reply = api::decode_reply(&bytes).unwrap_or(
                ::sunlight_ipc::vfs_rpc::response::ReplyMessage {
                    label: ::sunlight_ipc::vfs_rpc::REPLY,
                    words,
                    word_count: 4,
                    cap_count: 1,
                    output: &bytes[32..32 + METADATA_BYTES],
                },
            );
            let mut sched = crate::sched::SCHEDULER.lock();
            let caps = crate::capability::CAP_BROKER.lock();
            let pid = sched.current_pid();
            match crate::ipc::vfs_complete_stat(pid, frame.r8, reply, &mut sched, &caps) {
                Ok(()) => {
                    #[cfg(feature = "cpu_accounting_diag")]
                    crate::telemetry::vfs_activity::copied(pid, bytes.len(), false);
                    0
                }
                Err(_) => api::INVALID,
            }
        }
        _ => api::INVALID,
    }
}

/// Syscall 180: service-only, exact-size copied retention frames. User copies never occur
/// under scheduler/broker/runtime locks. No user-selected target or capability.
fn sys_vfs_retention(frame: &mut SyscallFrame) -> u64 {
    #[cfg(feature = "vfs_c1e2_test")]
    if frame.rdi == 0x10c {
        if frame.rdx != 0 || frame.r9 != 0 || frame.r10 != 0 || frame.r12 != 0 {
            return u64::MAX;
        }
        return if crate::ipc::vfs_registration::retire_storage_fixture_caller(
            frame.rsi, frame.r8, &mut sched::SCHEDULER.lock(),
        ) { 0 } else { u64::MAX };
    }
    #[cfg(feature = "vfs_c1e1_test")]
    if frame.rdi == 0x10a {
        if frame.rsi == 0 || frame.rdx != 0 || frame.r9 != 0 || frame.r10 != 0 || frame.r12 != 0 {
            return u64::MAX;
        }
        let sched = sched::SCHEDULER.lock();
        let caps = crate::capability::CAP_BROKER.lock();
        let caller = crate::ipc::vfs_registration::process_identity(sched.current_process());
        return crate::ipc::vfs_registration::acquire_storage(
            caller, frame.r8, frame.rsi, &sched, &caps,
        ).unwrap_or(u64::MAX);
    }
    #[cfg(feature = "vfs-n1m-test")]
    if (0x100..=0x105).contains(&frame.rdi)
        || (cfg!(feature = "vfs-n1o-test") && (0x106..=0x109).contains(&frame.rdi))
        || (cfg!(feature = "vfs_c1e2_test") && frame.rdi == 0x10b)
        || (cfg!(feature = "vfs_c2i1_candidate") && matches!(frame.rdi, 0x10d..=0x111))
    {
        let op = frame.rdi;
        let lba = frame.rdx;
        if frame.r9 != 0 || frame.r10 != 0 || frame.r12 != 0
            || (matches!(op, 0x100 | 0x103 | 0x104 | 0x106..=0x109 | 0x10b | 0x10d..=0x111)
                && (frame.rsi != 0 || lba != 0))
        {
            return u64::MAX;
        }
        let caller = {
            let sched = sched::SCHEDULER.lock();
            crate::ipc::vfs_registration::process_identity(sched.current_process())
        };
        let mut bytes = [0; 512];
        if matches!(op, 0x102 | 0x105) && copy_from_user(frame.rsi, &mut bytes).is_err() {
            return u64::MAX;
        }
        let Ok(result) = crate::vfs_n1j_test::native_block(caller, op, lba, frame.r8, &mut bytes) else {
            return u64::MAX;
        };
        if op == 0x101 && copy_to_user(frame.rsi, &bytes).is_err() {
            return u64::MAX;
        }
        return result;
    }
    use ::sunlight_ipc::vfs_rpc::retention::{transport as api, wire::FRAME_BYTES};
    let length = match api::copy_length(
        frame.rdi,
        frame.r8,
        frame.rdx,
        [frame.r9, frame.r10, frame.r12],
    ) {
        Some(length) => length,
        _ => return u64::MAX,
    };
    // The copied file channel shares this syscall but uses its own pull/reply
    // opcodes and a much larger fixed frame. Dispatch it before the small
    // retention buffer below and keep the 4 KiB frame on the heap.
    {
        use ::sunlight_ipc::vfs_rpc::file_transport as file;
        if matches!(frame.rdi, file::NEXT | file::REPLY | file::VALIDATE_OPEN) {
            let mut buffer = alloc::vec::Vec::new();
            if buffer.try_reserve_exact(file::FRAME_BYTES).is_err() {
                return u64::MAX;
            }
            buffer.resize(file::FRAME_BYTES, 0);
            let bytes: &mut [u8; file::FRAME_BYTES] = match buffer.as_mut_slice().try_into() {
                Ok(bytes) => bytes,
                Err(_) => return u64::MAX,
            };
            if matches!(frame.rdi, file::REPLY | file::VALIDATE_OPEN) {
                if let Err(error) = copy_from_user(frame.rsi, bytes) {
                    return error;
                }
            }
            let (_pid, result) = {
                let mut sched = crate::sched::SCHEDULER.lock();
                let caps = crate::capability::CAP_BROKER.lock();
                let pid = sched.current_pid();
                (pid, crate::ipc::vfs_file_control(pid, frame.rdi, frame.r8, bytes, &mut sched, &caps))
            };
            return match result {
                Ok(crate::ipc::FileControl::Filled) => match {
                    static FAILED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
                    if option_env!("SUNLIGHT_QT27_CASE") == Some("faults")
                        && file::Request::decode(bytes).is_ok_and(|r| r.op == file::RELEASE_BACKING)
                        && !FAILED.swap(true, core::sync::atomic::Ordering::AcqRel) {
                        crate::serial_println!("[QT27] release copy failure injected");
                        Err(ERR_EIO)
                    } else { copy_to_user(frame.rsi, bytes) }
                } {
                    Ok(()) => {
                        #[cfg(feature = "cpu_accounting_diag")]
                        crate::telemetry::vfs_activity::copied(_pid, bytes.len(), true);
                        0
                    }
                    Err(error) => {
                        crate::ipc::vfs_registration::backing_copy_failed(bytes);
                        error
                    }
                },
                Ok(crate::ipc::FileControl::Empty) => file::EMPTY,
                Ok(crate::ipc::FileControl::Acked) => {
                    #[cfg(feature = "cpu_accounting_diag")]
                    crate::telemetry::vfs_activity::copied(_pid, bytes.len(), false);
                    0
                }
                Err(_) => u64::MAX,
            };
        }
    }
    use ::sunlight_ipc::vfs_rpc::chdir_transport as chdir;
    if frame.rdi == chdir::FINISH {
        let mut bytes = [0; chdir::FINISH_BYTES];
        if let Err(error) = copy_from_user(frame.rsi, &mut bytes) {
            return error;
        }
        let mut sched = crate::sched::SCHEDULER.lock();
        let caps = crate::capability::CAP_BROKER.lock();
        let pid = sched.current_pid();
        return match crate::ipc::vfs_chdir_finish(pid, frame.r8, &bytes, &mut sched, &caps, |_, _, _, _| Err(5)) {
            Ok(()) => 0,
            Err(_) => u64::MAX,
        };
    }
    let mut input = [0; FRAME_BYTES];
    if api::has_input(frame.rdi) {
        if let Err(error) = copy_from_user(frame.rsi, &mut input) {
            return error;
        }
    }
    if frame.rdi == chdir::CONTEXT {
        let result = {
            let sched = crate::sched::SCHEDULER.lock();
            let caps = crate::capability::CAP_BROKER.lock();
            crate::ipc::vfs_chdir_context(sched.current_pid(), frame.r8, &input, &sched, &caps)
        };
        return match result {
            Ok(bytes) => copy_to_user(frame.rsi, &bytes)
                .map(|_| 0)
                .unwrap_or_else(|e| e),
            Err(_) => u64::MAX,
        };
    }
    if frame.rdi == api::INITIAL_CWD {
        let result = {
            let sched = crate::sched::SCHEDULER.lock();
            let caps = crate::capability::CAP_BROKER.lock();
            crate::ipc::vfs_initial_cwd(sched.current_pid(), frame.r8, &input, &sched, &caps)
        };
        return match result {
            Ok(bytes) => match copy_to_user(frame.rsi, &bytes) {
                Ok(()) => 0,
                Err(error) => error,
            },
            Err(_) => u64::MAX,
        };
    }
    let (_pid, result) = {
        let sched = crate::sched::SCHEDULER.lock();
        let caps = crate::capability::CAP_BROKER.lock();
        let pid = sched.current_pid();
        (pid, crate::ipc::vfs_retention_control(
            pid,
            frame.rdi,
            frame.r8,
            if api::has_input(frame.rdi) {
                &input
            } else {
                &[]
            },
            &sched,
            &caps,
        ))
    };
    match result {
        Ok(Some(bytes)) => match copy_to_user(frame.rsi, &bytes[..length]) {
            Ok(()) => {
                #[cfg(feature = "cpu_accounting_diag")]
                crate::telemetry::vfs_activity::copied(_pid, length, frame.rdi == api::NEXT);
                0
            }
            Err(error) => {
                if frame.rdi == api::NEXT {
                    crate::ipc::vfs_registration::spawn::copy_failed(&bytes);
                }
                error
            }
        },
        Ok(None) if frame.rdi == api::NEXT => api::EMPTY,
        Ok(None) => {
            #[cfg(feature = "cpu_accounting_diag")]
            if api::has_input(frame.rdi) {
                crate::telemetry::vfs_activity::copied(_pid, input.len(), false);
            }
            0
        }
        Err(_) => u64::MAX,
    }
}

/// Syscall 164: exchange/consume exact-caller VFS grants. No recipient PID ABI.
fn sys_vfs_grant(frame: &mut SyscallFrame) -> u64 {
    use ::sunlight_ipc::vfs_grants as api;
    let operation = frame.rdi;
    let token = CapabilityToken(frame.rsi);
    let mut bytes = [0u8; 64];
    let path = if operation == api::MINT_EXACT || operation == api::CONSUME {
        let length = frame.r8 as usize;
        if length == 0 || length >= bytes.len() {
            return u64::MAX;
        }
        if let Err(error) = copy_from_user(frame.rdx, &mut bytes[..length]) {
            return error;
        }
        match core::str::from_utf8(&bytes[..length]) {
            Ok(path) if api::executable_path(path) => Some(path),
            _ => return u64::MAX,
        }
    } else {
        None
    };
    // All copying is complete before taking lifecycle serialization. Trusted
    // roles and the actual pending IPC caller are resolved only at commit.
    let sched = crate::sched::SCHEDULER.lock();
    match operation {
        api::MINT_EXACT | api::MINT_BASE => {
            let tokens = match sched.try_delegate_vfs_grants(token, path) {
                Ok(tokens) => tokens,
                Err(error) => {
                    return match error {
                        crate::capability::CapError::TokenHistoryFull => {
                            api::IssuanceError::TokenHistoryFull as u64
                        }
                        crate::capability::CapError::CapabilityStoreFull => {
                            api::IssuanceError::Capacity as u64
                        }
                        crate::capability::CapError::InvalidToken
                        | crate::capability::CapError::InvalidCaller
                        | crate::capability::CapError::InsufficientRights => {
                            api::IssuanceError::Denied as u64
                        }
                        _ => api::IssuanceError::Unavailable as u64,
                    }
                }
            };
            let mut reply = IpcMsg::with_label(api::REPLY_OK);
            for (index, token) in tokens.iter().enumerate() {
                reply = reply.with_cap(index, *token);
            }
            reply.to_registers(frame);
            0
        }
        api::CONSUME => {
            if sched.consume_vfs_grant(token, path.unwrap()) {
                0
            } else {
                u64::MAX
            }
        }
        api::CANCEL => {
            sched.cancel_vfs_grant(token);
            0
        }
        _ => u64::MAX,
    }
}

/// Syscall: GrantCapability (100) — legacy bearer VFS minting gate.
/// rdi = pointer to path prefix string (NUL-terminated, <= 63 bytes)
/// rsi = access bits (read=1, write=2, execute=4)
fn sys_grant_capability_syscall(frame: &mut SyscallFrame) -> u64 {
    let path_bytes = match read_user_cstr(frame.rdi, 64) {
        Ok(bytes) => bytes,
        Err(error) => return user_memory_failure(error),
    };
    let path = match core::str::from_utf8(&path_bytes) {
        Ok(s) => s,
        Err(_) => return u64::MAX,
    };

    let mut prefix = heapless::String::<64>::new();
    if prefix.push_str(path).is_err() {
        return u64::MAX;
    }
    let flags = frame.rsi;
    let cap = crate::capability::VfsCapability {
        allowed_prefix: prefix,
        flags: crate::capability::AccessFlags {
            read: flags & 1 != 0,
            write: flags & 2 != 0,
            execute: flags & 4 != 0,
        },
    };

    match crate::sched::SCHEDULER.lock().issue_vfs_capability(cap) {
        Ok(token) => token.0,
        Err(crate::capability::CapError::InvalidCaller) => u64::MAX,
        Err(crate::capability::CapError::CapabilityStoreFull) => u64::MAX,
        Err(_) => u64::MAX,
    }
}

fn sys_set_fs_base(frame: &mut SyscallFrame) -> u64 {
    let base = frame.rdi;
    if crate::memory::user::UserAddress::new(base).is_err() {
        return u64::MAX;
    }

    unsafe {
        x86_64::registers::model_specific::Msr::new(0xC0000100).write(base);
    }

    crate::sched::with_scheduler(|sched| {
        sched.current_process_mut().fs_base = base;
    });

    0
}

/// Emulate Linux `brk(2)` for Linux-compatible binaries.
///
/// Linux returns the current break on success. On failure, it returns the
/// previous break rather than a raw error code.
fn sys_brk(frame: &mut SyscallFrame) -> u64 {
    let requested_brk = frame.rdi;
    let heap_base = crate::process::layout::USER_HEAP_START;

    let mut sched = crate::sched::SCHEDULER.lock();
    let pid = sched.current_shared_process().pid;

    let (brk_base, current_brk, mmap_next) = {
        let Some(state) = sched.current_shared_process_mut().linux_state_mut() else {
            return linux_errno(sunlight_compat_linux::abi::ENOSYS as u64);
        };
        if state.brk_base == 0 {
            state.brk_base = heap_base;
            state.brk_current = heap_base;
        }
        (
            state.brk_base,
            state.brk_current,
            sched.current_shared_process().mmap_next,
        )
    };

    if requested_brk == 0 || requested_brk < brk_base {
        return current_brk;
    }

    let Some(current_page_end) = current_brk.checked_add(0xFFF).map(|v| v & !0xFFF) else {
        return current_brk;
    };
    let Some(target_page_end) = requested_brk.checked_add(0xFFF).map(|v| v & !0xFFF) else {
        return current_brk;
    };

    if target_page_end > current_page_end {
        if mmap_next != 0 && target_page_end > mmap_next {
            return current_brk;
        }
        let size_to_map = target_page_end - current_page_end;
        let mut pmm = crate::PMM.lock();
        let result =
            crate::process::mmap::map_brk(current_page_end, size_to_map, &mut *pmm, &mut *sched);

        match result {
            Ok(_) => {
                if let Some(state) = sched.current_shared_process_mut().linux_state_mut() {
                    state.brk_current = requested_brk;
                }
            }
            Err(_) => {
                let previous = sched
                    .processes
                    .iter()
                    .find(|p| p.pid == pid)
                    .and_then(|p| p.linux_state().map(|state| state.brk_current))
                    .unwrap_or(current_brk);
                return previous;
            }
        }
    } else if target_page_end < current_page_end {
        let size_to_unmap = current_page_end - target_page_end;
        let mut pmm = crate::PMM.lock();
        if crate::process::mmap::sys_munmap(target_page_end, size_to_unmap, &mut pmm, &mut sched)
            .is_err()
        {
            return current_brk;
        }
        if let Some(state) = sched.current_shared_process_mut().linux_state_mut() {
            state.brk_current = requested_brk;
        }
    } else {
        if let Some(state) = sched.current_shared_process_mut().linux_state_mut() {
            state.brk_current = requested_brk;
        }
    }

    sched
        .current_shared_process()
        .linux_state()
        .map(|state| state.brk_current)
        .unwrap_or(current_brk)
}

const ARCH_SET_FS: u64 = 0x1002;

fn sys_arch_prctl(frame: &mut SyscallFrame) -> u64 {
    let code = frame.rdi;
    let addr = frame.rsi;

    if code == ARCH_SET_FS {
        frame.rdi = addr;
        let result = sys_set_fs_base(frame);
        return if result == u64::MAX {
            linux_errno(sunlight_compat_linux::abi::EFAULT as u64)
        } else {
            result
        };
    }

    linux_errno(sunlight_compat_linux::abi::EINVAL as u64)
}

fn linux_errno(errno: u64) -> u64 {
    sunlight_compat_linux::abi::errno_result(errno as u32)
}

fn reject_linux_wait4() -> u64 {
    // Native waitpid returns an exit code in rax and does not write *status.
    // musl wait4 expects the child pid and a Linux wait status word. Returning
    // the native result would look like a successful wait of the wrong pid.
    crate::serial_println!("[HELIOS] wait4 unsupported until blocking wait is Linux-shaped");
    linux_errno(sunlight_compat_linux::abi::ENOSYS as u64)
}

fn close_file_handle(handle: crate::process::fd_table::FileHandle) {
    if handle.is_pipe() {
        crate::process::pipe::pipe_close_end(handle.pipe_index(), handle.pipe_is_write());
    } else if handle.is_socket() {
        crate::process::pipe::socket_close(handle.socket_index(), handle.socket_endpoint());
    } else if handle.is_inet_socket() {
        crate::process::inet_socket::release(handle.inet_socket_index());
    } else if handle.is_route_netlink() {
        crate::process::route_netlink::release(handle.route_netlink_index());
    } else if handle.is_unix_socket() {
        crate::process::unix_socket::release(handle.unix_socket_index());
    } else if handle.is_epoll() {
        crate::process::epoll::free_instance(handle.epoll_index());
    }
}

fn sys_linux_eventfd2(frame: &mut SyscallFrame) -> u64 {
    use crate::process::{
        eventfd,
        fd_table::{CapRights, FileHandle},
    };
    let flags = frame.rsi;
    if flags > u32::MAX as u64 {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }
    let idx = match eventfd::create(frame.rdi as u32, flags as u32) {
        Ok(idx) => idx,
        Err(_) => return linux_errno(sunlight_compat_linux::abi::EINVAL as u64),
    };
    let result = crate::sched::with_scheduler(|sched| {
        sched.current_shared_process_mut().fd_table.open(
            FileHandle::eventfd(idx),
            CapRights::new(CapRights::READ | CapRights::WRITE | CapRights::FSTAT),
            (flags as u32 & (eventfd::EFD_CLOEXEC | eventfd::EFD_NONBLOCK)) | 2,
        )
    });
    match result {
        Ok(fd) => {
            if option_env!("SUNLIGHT_INJECT_PHASE") == Some("yazi-phase1") {
                use core::sync::atomic::{AtomicUsize, Ordering};
                static EVENTFD_TRACE_COUNT: AtomicUsize = AtomicUsize::new(0);
                if EVENTFD_TRACE_COUNT.fetch_add(1, Ordering::Relaxed) < 8 {
                    crate::serial_println!(
                        "[HELIOS-ABI-TRACE] eventfd2 fd={} flags={:#x}",
                        fd,
                        flags
                    );
                }
            }
            fd as u64
        }
        Err(_) => {
            eventfd::release(idx);
            linux_errno(sunlight_compat_linux::abi::EMFILE as u64)
        }
    }
}

fn sys_linux_sched_getaffinity(frame: &mut SyscallFrame) -> u64 {
    use sunlight_compat_linux::{abi, affinity};
    // The kernel ABI takes pid_t and unsigned int, independently of the
    // 64-bit register widths. PID 0 designates the calling task.
    let pid = frame.rdi as i32;
    let cpusetsize = frame.rsi as u32 as usize;
    if pid < 0 {
        return linux_errno(abi::ESRCH as u64);
    }
    let (bytes, copied) = {
        let sched = crate::sched::SCHEDULER.lock();
        if pid != 0
            && !sched.processes.iter().any(|p| {
                p.pid == pid as usize
                    && !matches!(
                        p.state,
                        crate::process::ProcessState::Finished
                            | crate::process::ProcessState::Reaped
                    )
            })
        {
            return linux_errno(abi::ESRCH as u64);
        }
        match affinity::mask_for_online_cores(sched.online_cores, cpusetsize) {
            Some(mask) => mask,
            None => return linux_errno(abi::EINVAL as u64),
        }
    };
    if copy_to_user(frame.rdx, &bytes).is_err() {
        return linux_errno(abi::EFAULT as u64);
    }
    if option_env!("SUNLIGHT_INJECT_PHASE") == Some("yazi-phase1") {
        use core::sync::atomic::{AtomicUsize, Ordering};
        static AFFINITY_TRACE_COUNT: AtomicUsize = AtomicUsize::new(0);
        if AFFINITY_TRACE_COUNT.fetch_add(1, Ordering::Relaxed) < 8 {
            crate::serial_println!(
                "[HELIOS-ABI-TRACE] sched_getaffinity pid={} cpusetsize={} online={} mask={:#x} ret={}",
                pid, cpusetsize, u64::from_ne_bytes(bytes).count_ones(),
                u64::from_ne_bytes(bytes), copied
            );
        }
    }
    copied as u64
}

fn sys_linux_madvise(frame: &mut SyscallFrame) -> u64 {
    use crate::process::region::{MappingKind, RegionBacking, RegionPolicy};
    use sunlight_compat_linux::{abi, madvise};

    let (start, end) = match madvise::checked_range(frame.rdi, frame.rsi, frame.rdx as u32) {
        Ok(range) if frame.rdx <= u32::MAX as u64 => range,
        _ => return linux_errno(abi::EINVAL as u64),
    };
    let Ok(span) = usize::try_from(end - start) else {
        return linux_errno(abi::EINVAL as u64);
    };
    if crate::memory::user::UserRange::new(start, span).is_err() {
        return linux_errno(abi::ENOMEM as u64);
    }
    if start == end {
        return 0;
    }
    let sched = crate::sched::SCHEDULER.lock();
    // A Linux worker borrows the group owner's VM ledger. Anonymous backing
    // is tagged with that owner's PID, so validate against the shared owner.
    let proc = sched.current_shared_process();
    let mut cursor = start;
    while cursor < end {
        let Some(region) = proc.address_space.lookup_region(cursor) else {
            return linux_errno(abi::ENOMEM as u64);
        };
        if region.kind != MappingKind::Anonymous
            || region.policy.contains(RegionPolicy::SHARED)
            || !matches!(region.backing, RegionBacking::AnonymousOwner(owner) if owner == proc.pid as u32)
        {
            return linux_errno(95); // EOPNOTSUPP: this mapping class is not supported.
        }
        cursor = region.end.min(end);
    }
    // Both observed modes can change future page content/residency. Helios's
    // eager anonymous mappings currently lack lazy discard/reclamation.
    // Report the operation unavailable after validation; no discard or
    // lazy-reclaim semantics may be advertised before the VM supports them.
    linux_errno(abi::ENOSYS as u64)
}

fn wait_linux_eventfd(
    frame: &mut SyscallFrame,
    sched: &mut crate::sched::Scheduler,
    idx: u32,
    value: u64,
    writing: bool,
) -> u64 {
    sched.block_current_linux_poll(u64::MAX);
    if let Some(state) = sched.current_process_mut().linux_state_mut() {
        state.eventfd_wait = Some((idx, value, writing));
    }
    // SYSCALL is two bytes. On wakeup retry the operation and its condition
    // atomically, rather than returning a short/zero transfer to userspace.
    frame.rcx = frame.rcx.saturating_sub(2);
    crate::sched::request_reschedule();
    0
}

fn trace_yazi_eventfd_io(operation: &str, fd: i32, value: u64) {
    if option_env!("SUNLIGHT_INJECT_PHASE") == Some("yazi-phase1") {
        use core::sync::atomic::{AtomicUsize, Ordering};
        static TRACE_COUNT: AtomicUsize = AtomicUsize::new(0);
        if TRACE_COUNT.fetch_add(1, Ordering::Relaxed) < 24 {
            crate::serial_println!(
                "[HELIOS-EVENTFD-TRACE] {} fd={} value={}",
                operation,
                fd,
                value
            );
        }
    }
}

fn wait_pipe_io(
    frame: &mut SyscallFrame,
    sched: &mut crate::sched::Scheduler,
    ring: u32,
    writing: bool,
) -> u64 {
    if sched.current_process().is_linux_compat() {
        sched.block_current_linux_poll(u64::MAX);
        if let Some(state) = sched.current_process_mut().linux_state_mut() {
            state.pipe_wait = Some((ring, writing));
        }
    } else {
        sched.block_current_native_pipe(ring, writing);
    }
    frame.rcx = frame.rcx.saturating_sub(2);
    crate::sched::request_reschedule();
    // The return value is written to RAX by syscall entry assembly. The
    // rewound instruction must re-enter with its original syscall number.
    frame.rax
}

/// The socketpair endpoints use the existing pipe rings for stream I/O.
/// Keep socket descriptor validation here; generic read remains usable on them.
const MSG_OOB: u64 = 0x01;
const MSG_DONTWAIT: u64 = 0x40;

fn socket_flag_error(linux: bool, errno: u64) -> u64 {
    if linux {
        linux_errno(errno)
    } else {
        match errno {
            9 => ERR_EBADF,
            11 => u64::MAX - 1,
            22 | 95 => ERR_EINVAL,
            _ => u64::MAX,
        }
    }
}

fn socket_send_oob(
    frame: &mut SyscallFrame,
    handle: crate::process::fd_table::FileHandle,
    linux: bool,
) -> u64 {
    let count = frame.rdx as usize;
    if count == 0 || frame.rdx > isize::MAX as u64 {
        return socket_flag_error(linux, 22);
    }
    let Some(byte_ptr) = frame.rsi.checked_add(frame.rdx - 1) else {
        return socket_flag_error(linux, 14);
    };
    if crate::memory::user::validate_current_read(byte_ptr, 1).is_err() {
        return socket_flag_error(linux, 14);
    }
    let mut byte = [0u8; 1];
    if crate::memory::user::copy_from_current(byte_ptr, &mut byte).is_err() {
        return socket_flag_error(linux, 14);
    }
    let Some((_, write)) =
        crate::process::pipe::socket_stream(handle.socket_index(), handle.socket_endpoint())
    else {
        return socket_flag_error(linux, 9);
    };
    let mut sched = crate::sched::SCHEDULER.lock();
    if !crate::process::pipe::socket_send_oob(
        handle.socket_index(),
        handle.socket_endpoint(),
        byte[0],
    ) {
        return socket_flag_error(linux, 11);
    }
    sched.wake_linux_pipe(write);
    1
}

fn socket_recv_oob(
    frame: &mut SyscallFrame,
    handle: crate::process::fd_table::FileHandle,
    linux: bool,
) -> u64 {
    if frame.rdx == 0 {
        return 0;
    }
    if frame.rdx > isize::MAX as u64
        || crate::memory::user::validate_current_write(frame.rsi, 1).is_err()
    {
        return socket_flag_error(
            linux,
            if frame.rdx > isize::MAX as u64 {
                22
            } else {
                14
            },
        );
    }
    let Some((read, _)) =
        crate::process::pipe::socket_stream(handle.socket_index(), handle.socket_endpoint())
    else {
        return socket_flag_error(linux, 9);
    };
    let mut sched = crate::sched::SCHEDULER.lock();
    let Some(byte) =
        crate::process::pipe::socket_take_oob(handle.socket_index(), handle.socket_endpoint())
    else {
        return socket_flag_error(linux, 22);
    };
    crate::process::epoll::refresh_after_io(handle, sched.current_shared_process());
    sched.wake_linux_pipe(read);
    // User-copy resolves the current address space through SCHEDULER.
    drop(sched);
    if crate::memory::user::copy_to_current(frame.rsi, &[byte]).is_err() {
        return socket_flag_error(linux, 14);
    }
    1
}

fn sys_linux_recvfrom(frame: &mut SyscallFrame) -> u64 {
    let fd = frame.rdi as i32;
    let handle = {
        let sched = crate::sched::SCHEDULER.lock();
        let Some(entry) = sched.current_shared_process().fd_table.get(fd) else {
            return linux_errno(9);
        };
        entry.handle
    };
    if handle.is_route_netlink() {
        return crate::process::route_netlink::recvfrom(frame);
    }
    if !handle.is_socket() {
        return linux_errno(88); // ENOTSOCK
    }
    if frame.r10 & !(MSG_OOB | MSG_DONTWAIT) != 0 {
        return linux_errno(95);
    } // unsupported message flags
    if frame.r8 != 0 {
        if frame.r9 == 0 {
            return linux_errno(14);
        }
        return linux_errno(38); // source address copyout is not in this observed call
    }
    if frame.rdx > isize::MAX as u64 || frame.rdx.checked_add(frame.rsi).is_none() {
        return linux_errno(22);
    }
    if crate::memory::user::validate_current_write(frame.rsi, frame.rdx as usize).is_err() {
        return linux_errno(14);
    }
    if frame.r10 & MSG_OOB != 0 {
        socket_recv_oob(frame, handle, true)
    } else {
        sys_read_with_nonblocking(frame, frame.r10 & MSG_DONTWAIT != 0)
    }
}

fn sys_linux_sendto(frame: &mut SyscallFrame) -> u64 {
    let fd = frame.rdi as i32;
    let handle = {
        let sched = crate::sched::SCHEDULER.lock();
        let Some(entry) = sched.current_shared_process().fd_table.get(fd) else {
            return linux_errno(9);
        };
        entry.handle
    };
    if handle.is_route_netlink() {
        return crate::process::route_netlink::sendto(frame);
    }
    if !handle.is_socket() {
        return linux_errno(88);
    }
    if frame.r10 & !(MSG_OOB | MSG_DONTWAIT) != 0 || frame.r8 != 0 || frame.r9 != 0 {
        return linux_errno(95);
    }
    if frame.rdx > isize::MAX as u64 || frame.rdx.checked_add(frame.rsi).is_none() {
        return linux_errno(22);
    }
    if frame.rdx != 0
        && crate::memory::user::validate_current_read(frame.rsi, frame.rdx as usize).is_err()
    {
        return linux_errno(14);
    }
    if frame.r10 & MSG_OOB != 0 {
        socket_send_oob(frame, handle, true)
    } else {
        sys_write_with_nonblocking(frame, frame.r10 & MSG_DONTWAIT != 0)
    }
}

fn sys_linux_openat(frame: &mut SyscallFrame) -> u64 {
    let dirfd = frame.rdi as i32;
    #[cfg(feature = "vfs_c2e_candidate")]
    if let Some((token, authority, rights)) = service_fd(dirfd) {
        let path = match read_user_cstr(frame.rsi, USER_PATH_MAX) {
            Ok(bytes) => bytes,
            Err(error) => return user_memory_failure(error),
        };
        let Ok(path) = core::str::from_utf8(&path) else {
            return linux_errno(22);
        };
        if path.is_empty() {
            return linux_errno(2);
        }
        if !path.starts_with('/') {
            if !rights.contains(crate::process::fd_table::CapRights::new(
                crate::process::fd_table::CapRights::FSTAT,
            )) {
                return linux_errno(13);
            }
            return service_open_at(
                frame, path, frame.rdx, frame.r10, true, Some((token, authority)),
            );
        }
    }
    let path = match linux_at_path(
        dirfd, frame.rsi, file_open_routed()
            || (dirfd == sunlight_compat_linux::abi::AT_FDCWD && downloads_cwd()),
    ) {
        Ok(path) => path,
        Err(error) => return error,
    };
    let (flags, mode) = (frame.rdx, frame.r10);
    open_resolved_path(
        frame,
        path.as_str(),
        flags,
        mode,
    )
}

fn synthetic_ino(path: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in path.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    if hash == 0 {
        1
    } else {
        hash
    }
}

fn fill_linux_stat(stat: &sunlight_fs::vfs::FileStat, ino: u64) -> [u8; 144] {
    use sunlight_fs::vfs::FileType;
    let mut record = [0u8; 144];
    record[0..8].copy_from_slice(&1u64.to_le_bytes());
    let ino = if ino == 0 { 1 } else { ino };
    record[8..16].copy_from_slice(&ino.to_le_bytes());
    record[16..24].copy_from_slice(&(stat.nlinks as u64).to_le_bytes());
    let mode: u32 = match stat.file_type {
        FileType::File => 0o100000 | (stat.mode as u32 & 0o7777),
        FileType::Directory => 0o040000 | (stat.mode as u32 & 0o7777),
    };
    record[24..28].copy_from_slice(&mode.to_le_bytes());
    record[28..32].copy_from_slice(&stat.uid.to_le_bytes());
    record[32..36].copy_from_slice(&stat.gid.to_le_bytes());
    record[48..56].copy_from_slice(&(stat.size as u64).to_le_bytes());
    record[56..64].copy_from_slice(&4096u64.to_le_bytes());
    record[64..72].copy_from_slice(&((stat.size as u64 + 511) / 512).to_le_bytes());
    crate::ipc::vfs_registration::write_linux_times(&mut record, stat.mtime_ns, stat.ctime_ns);
    record
}

/// Promote a copied file-channel fstat record to the Linux x86_64
/// `struct stat` layout for compat callers. The native record already encodes
/// the file-type bits in `mode`, so it maps directly; the inode has no path to
/// hash, so the caller passes a stable per-description value.
fn fill_linux_stat_from_native(record: &[u8; 40], ino: u64) -> [u8; 144] {
    let size = u64::from_le_bytes(record[0..8].try_into().unwrap());
    let uid = u32::from_le_bytes(record[8..12].try_into().unwrap());
    let gid = u32::from_le_bytes(record[12..16].try_into().unwrap());
    let mode = u16::from_le_bytes(record[16..18].try_into().unwrap());
    let nlinks = u32::from_le_bytes(record[20..24].try_into().unwrap());
    let mut linux = [0u8; 144];
    linux[0..8].copy_from_slice(&1u64.to_le_bytes());
    let ino = if ino == 0 { 1 } else { ino };
    linux[8..16].copy_from_slice(&ino.to_le_bytes());
    linux[16..24].copy_from_slice(&(nlinks as u64).to_le_bytes());
    linux[24..28].copy_from_slice(&u32::from(mode).to_le_bytes());
    linux[28..32].copy_from_slice(&uid.to_le_bytes());
    linux[32..36].copy_from_slice(&gid.to_le_bytes());
    linux[48..56].copy_from_slice(&size.to_le_bytes());
    linux[56..64].copy_from_slice(&4096u64.to_le_bytes());
    linux[64..72].copy_from_slice(&((size + 511) / 512).to_le_bytes());
    let mtime_ns = u64::from_le_bytes(record[24..32].try_into().unwrap());
    let ctime_ns = u64::from_le_bytes(record[32..40].try_into().unwrap());
    crate::ipc::vfs_registration::write_linux_times(&mut linux, mtime_ns, ctime_ns);
    linux
}

/// Resolve absolute and cwd-relative paths and synthetic procfs directory
/// descriptors. Service directory operations use their retained token before
/// entering this pathname-only adapter.
fn linux_resolve_at(dirfd: i32, path_ptr: u64) -> Result<alloc::string::String, u64> {
    linux_at_path(dirfd, path_ptr, false)
}

fn linux_at_path(
    dirfd: i32,
    path_ptr: u64,
    retained_open: bool,
) -> Result<alloc::string::String, u64> {
    let path_bytes = match read_user_cstr(path_ptr, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return Err(user_memory_failure(error)),
    };
    let raw = match core::str::from_utf8(&path_bytes) {
        Ok(path) => path,
        Err(_) => return Err(linux_errno(sunlight_compat_linux::abi::EINVAL as u64)),
    };
    if raw.is_empty() {
        return Err(linux_errno(sunlight_compat_linux::abi::ENOENT as u64));
    }
    if retained_open && (raw.starts_with('/') || dirfd == sunlight_compat_linux::abi::AT_FDCWD) {
        return Ok(alloc::string::String::from(raw));
    }
    let joined = if raw.starts_with('/') {
        alloc::string::String::from(raw)
    } else if dirfd == sunlight_compat_linux::abi::AT_FDCWD {
        resolve_current_path(raw)
    } else if let Some(path) = procfs::relative(dirfd, raw) {
        path?
    } else {
        if retained_open {
            return Err(linux_errno(95));
        }
        let sched = crate::sched::SCHEDULER.lock();
        return Err(match sched.current_shared_process().fd_table.get(dirfd) {
            Some(_) => linux_errno(sunlight_compat_linux::abi::ENOTDIR as u64),
            None => linux_errno(sunlight_compat_linux::abi::EBADF as u64),
        });
    };
    if joined.len() > USER_PATH_MAX {
        return Err(linux_errno(sunlight_compat_linux::abi::ENAMETOOLONG as u64));
    }
    let validated = if procfs::owns(&joined) {
        joined.trim_end_matches('/')
    } else {
        &joined
    };
    if sunlight_fs::path::validate_absolute(validated).is_err() {
        return Err(linux_errno(sunlight_compat_linux::abi::EINVAL as u64));
    }
    Ok(joined)
}

fn write_uts_field(dst: &mut [u8], value: &[u8]) {
    let copy = value.len().min(dst.len().saturating_sub(1));
    dst[..copy].copy_from_slice(&value[..copy]);
    dst[copy] = 0;
}

fn sys_linux_uname(frame: &mut SyscallFrame) -> u64 {
    let ptr = frame.rdi;
    if ptr == 0
        || crate::memory::user::UserRange::new(ptr, sunlight_compat_linux::abi::UTSNAME_SIZE)
            .is_err()
    {
        return linux_errno(sunlight_compat_linux::abi::EFAULT as u64);
    }
    let mut record = [0u8; sunlight_compat_linux::abi::UTSNAME_SIZE];
    let field = sunlight_compat_linux::abi::UTSNAME_FIELD;
    write_uts_field(&mut record[0..field], b"SunlightOS");
    write_uts_field(&mut record[field..field * 2], b"sunlight");
    write_uts_field(
        &mut record[field * 2..field * 3],
        env!("CARGO_PKG_VERSION").as_bytes(),
    );
    write_uts_field(
        &mut record[field * 3..field * 4],
        b"Helios static Linux ABI",
    );
    write_uts_field(&mut record[field * 4..field * 5], b"x86_64");
    write_uts_field(&mut record[field * 5..field * 6], b"(none)");
    match copy_to_user(ptr, &record) {
        Ok(()) => 0,
        Err(error) => error,
    }
}

fn sys_linux_gettimeofday(frame: &mut SyscallFrame) -> u64 {
    let tv_ptr = frame.rdi;
    let tz_ptr = frame.rsi;
    if tv_ptr != 0 {
        if crate::memory::user::UserRange::new(tv_ptr, sunlight_compat_linux::abi::TIMEVAL_SIZE)
            .is_err()
        {
            return linux_errno(sunlight_compat_linux::abi::EFAULT as u64);
        }
        let sec = crate::arch::x86_64::rtc::unix_time();
        if sec > i64::MAX as u64 {
            return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
        }
        let mut buf = [0u8; 16];
        buf[0..8].copy_from_slice(&(sec as i64).to_ne_bytes());
        buf[8..16].copy_from_slice(&0i64.to_ne_bytes());
        if crate::memory::user::copy_to_current(tv_ptr, &buf).is_err() {
            return linux_errno(sunlight_compat_linux::abi::EFAULT as u64);
        }
    }
    if tz_ptr != 0 {
        if crate::memory::user::UserRange::new(tz_ptr, sunlight_compat_linux::abi::TIMEZONE_SIZE)
            .is_err()
        {
            return linux_errno(sunlight_compat_linux::abi::EFAULT as u64);
        }
        if crate::memory::user::copy_to_current(tz_ptr, &[0u8; 8]).is_err() {
            return linux_errno(sunlight_compat_linux::abi::EFAULT as u64);
        }
    }
    0
}

fn sys_linux_dup3(frame: &mut SyscallFrame) -> u64 {
    let old_fd = frame.rdi as i32;
    let new_fd = frame.rsi as i32;
    let flags = frame.rdx;
    if flags & !sunlight_compat_linux::abi::O_CLOEXEC != 0 {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }
    if old_fd == new_fd {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }
    let cloexec = flags & sunlight_compat_linux::abi::O_CLOEXEC != 0;
    let mut sched = crate::sched::SCHEDULER.lock();
    let process = sched.current_shared_process_mut();
    // dup3 replaces the target's descriptor identity; see sys_dup2.
    invalidate_replaced_fd(process, old_fd, new_fd);
    match process.fd_table.dup3(old_fd, new_fd, cloexec) {
        Ok(result) => {
            let caller = crate::ipc::shared_descriptor_caller(&sched);
            drop(sched);
            if let Some(handle) = result.displaced {
                close_file_handle(handle);
            }
            if let (Some((token, epoch)), Some(caller)) = (result.service_close, caller) {
                // The displaced descriptor is already gone; publish the close
                // without parking so a re-executed dup3 cannot resend it.
                let mut sched = crate::sched::SCHEDULER.lock();
                let caps = crate::capability::CAP_BROKER.lock();
                crate::ipc::close_vfs_service_descriptor(caller, token, epoch, &mut sched, &caps);
            }
            result.fd as u64
        }
        Err(crate::process::fd_table::FdError::NoSlots) => {
            linux_errno(sunlight_compat_linux::abi::EMFILE as u64)
        }
        Err(_) => linux_errno(sunlight_compat_linux::abi::EBADF as u64),
    }
}

fn sys_linux_pread64(frame: &mut SyscallFrame) -> u64 {
    linux_positional_vfs_io(frame, false)
}

fn sys_linux_pwrite64(frame: &mut SyscallFrame) -> u64 {
    linux_positional_vfs_io(frame, true)
}

fn linux_positional_vfs_io(frame: &mut SyscallFrame, write: bool) -> u64 {
    let fd = frame.rdi as i32;
    let buf_ptr = frame.rsi;
    let count = frame.rdx;
    let offset = frame.r10 as i64;
    if count > isize::MAX as u64 {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }
    if offset < 0 {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }
    let count = count as usize;
    if count == 0 {
        return 0;
    }
    if offset as u64 > usize::MAX as u64 {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }
    let offset = offset as usize;
    if offset.checked_add(count).is_none() {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }

    if !write {
        let proc_result = crate::sched::with_scheduler(|sched| {
            procfs::read(sched, fd, buf_ptr, count, Some(offset))
        });
        if let Some(result) = proc_result {
            return result;
        }
        #[cfg(feature = "vfs_c2e_candidate")]
        if let Some((token, authority, rights)) = service_fd(fd) {
            use crate::process::fd_table::CapRights;
            use ::sunlight_ipc::vfs_rpc::file_transport::IO_BYTES;

            if !rights.contains(CapRights::new(CapRights::READ)) {
                return linux_errno(9);
            }
            let length = count.min(IO_BYTES);
            if crate::memory::user::validate_current_write(buf_ptr, length).is_err() {
                return linux_errno(14);
            }
            return service_file(
                frame,
                crate::ipc::FileOperation::Pread { token, offset: offset as u64, length },
                Some(authority),
                None,
                |frame, completion| {
                    if completion.errno != 0 {
                        return linux_errno(completion.errno);
                    }
                    copy_to_user(frame.rsi, &completion.payload)
                        .map_or_else(|_| linux_errno(14), |_| completion.result0)
                },
            );
        }
    }
    let sched = crate::sched::SCHEDULER.lock();
    let result = match sched.current_shared_process().fd_table.get(fd) {
        Some(entry) if entry.rights.contains(crate::process::fd_table::CapRights::new(
            if write { crate::process::fd_table::CapRights::WRITE }
            else { crate::process::fd_table::CapRights::READ }
        )) => sunlight_compat_linux::abi::ESPIPE,
        _ => sunlight_compat_linux::abi::EBADF,
    };
    linux_errno(result as u64)
}

fn sys_linux_getdents64(frame: &mut SyscallFrame) -> u64 {
    let fd = frame.rdi as i32;
    let dirp = frame.rsi;
    let count = frame.rdx as usize;
    if count == 0 {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }
    if dirp == 0 || crate::memory::user::UserRange::new(dirp, count).is_err() {
        return linux_errno(sunlight_compat_linux::abi::EFAULT as u64);
    }

    if let Some(result) = procfs::getdents(fd, dirp, count) {
        return result;
    }
    #[cfg(feature = "vfs_c2e_candidate")]
    if let Some((token, authority, rights)) = service_fd(fd) {
        use crate::process::fd_table::CapRights;
        use ::sunlight_ipc::vfs_rpc::file_transport::{directory_records, IO_BYTES};

        if !rights.contains(CapRights::new(CapRights::READ)) {
            return linux_errno(9);
        }
        let length = count.min(IO_BYTES);
        if crate::memory::user::validate_current_write(dirp, length).is_err() {
            return linux_errno(14);
        }
        return service_file(
            frame, crate::ipc::FileOperation::ReadDirectoryFd { token, length },
            Some(authority), None, |frame, completion| {
                if completion.errno != 0 {
                    return linux_errno(completion.errno);
                }
                if completion.payload.len() > length {
                    return linux_errno(5);
                }
                let mut position = 0;
                for record in directory_records(&completion.payload) {
                    let Some(record) = record else {
                        return linux_errno(5);
                    };
                    let mut row = [0u8; 280];
                    row[..18].copy_from_slice(&record[..18]);
                    row[18] = if record[18] == 1 { 8 } else { 4 };
                    let name_len = usize::from(record[19]);
                    row[19..19 + name_len].copy_from_slice(&record[20..20 + name_len]);
                    if copy_to_user(frame.rsi + position, &row[..record.len()]).is_err() {
                        return if position == 0 { linux_errno(14) } else { position };
                    }
                    position += record.len() as u64;
                }
                position
            },
        );
    }
    let sched = crate::sched::SCHEDULER.lock();
    match sched.current_shared_process().fd_table.get(fd) {
        Some(_) => linux_errno(sunlight_compat_linux::abi::ENOTDIR as u64),
        None => linux_errno(sunlight_compat_linux::abi::EBADF as u64),
    }
}

fn sys_linux_faccessat(frame: &mut SyscallFrame) -> u64 {
    let dirfd = frame.rdi as i32;
    let mode = frame.rdx;
    let flags = frame.r10;
    if flags & !sunlight_compat_linux::abi::FACCESSAT_SUPPORTED_FLAGS != 0 {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }
    if mode & !sunlight_compat_linux::abi::ACCESS_OK_MASK != 0 {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }
    let path = match linux_resolve_at(dirfd, frame.rsi) {
        Ok(path) => path,
        Err(error) => return error,
    };
    if procfs::owns(&path) {
        return procfs::access(&path, mode);
    }
    #[cfg(feature = "vfs_c2e_candidate")]
    if mode & !5 == 0 && file_open_routed() {
        let raw = match linux_at_path(dirfd, frame.rsi, true) {
            Ok(path) => path,
            Err(error) => return error,
        };
        return service_file(
            frame,
            crate::ipc::FileOperation::ResolvePath { path: &raw, directory: false, access_mode: mode as u8 },
            None, None, |_, completion| linux_errno(completion.errno),
        );
    }
    linux_errno(5)
}

#[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
fn namespace_mutation_routed(first: (i32, u64), second: Option<(i32, u64)>) -> bool {
    let selected = crate::sched::with_scheduler(|sched| {
        let current = sched.current_process();
        let shared = sched.current_shared_process();
        (cfg!(feature = "vfs_c2j3a_candidate")
            && (current.vfs_file_routed || shared.vfs_file_routed))
        || (cfg!(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate"))
            && (current.vfs_stat_routed || shared.vfs_stat_routed)
            && (cfg!(feature = "vfs_c1e2_test")
                || current.vfs_file_routed || shared.vfs_file_routed))
    });
    let relative_to_cwd = |(dirfd, ptr)| {
        dirfd == sunlight_compat_linux::abi::AT_FDCWD
            && crate::memory::user::read_value::<1>(ptr).is_ok_and(|first| first != [b'/'])
    };
    selected || (downloads_cwd() && (relative_to_cwd(first) || second.is_some_and(relative_to_cwd)))
}

#[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
fn service_namespace_mutation(
    frame: &mut SyscallFrame,
    op: u64,
    flags: u64,
    first: (i32, u64),
    second: Option<(i32, u64)>,
) -> u64 {
    use ::sunlight_ipc::vfs_rpc::file_transport as api;
    let linux = current_is_linux();
    let error = |errno| {
        if linux || op == api::MKDIR || errno == 16 {
            service_errno_raw(errno, linux)
        } else {
            u64::MAX
        }
    };
    let read = |(dirfd, ptr)| {
        let bytes = read_user_cstr(ptr, USER_PATH_MAX).map_err(user_memory_failure)?;
        let path = core::str::from_utf8(&bytes).map_err(|_| error(22))?;
        if path.is_empty() {
            return Err(error(2));
        }
        if !path.starts_with('/') && dirfd != sunlight_compat_linux::abi::AT_FDCWD {
            return Err(error(95));
        }
        if linux && procfs::owns(path) {
            return Err(error(30));
        }
        Ok(bytes)
    };
    let mut paths = match read(first) {
        Ok(bytes) => bytes,
        Err(error) => return error,
    };
    if let Some(second) = second {
        let target = match read(second) {
            Ok(bytes) => bytes,
            Err(error) => return error,
        };
        if paths.try_reserve_exact(1 + target.len()).is_err() {
            return error(12);
        }
        paths.push(0);
        paths.extend_from_slice(&target);
    }
    let paths = core::str::from_utf8(&paths).expect("validated mutation paths");
    submit_service_mutation(frame, op, flags, paths)
}

#[cfg(feature = "vfs_c2e_candidate")]
fn downloads_mutation(
    frame: &mut SyscallFrame, op: u64, flags: u64, first: &str, second: Option<&str>,
) -> Option<u64> {
    let first_owned = downloads_route(first);
    let second_owned = second.is_some_and(downloads_route);
    if !first_owned && !second_owned {
        return None;
    }
    if second.is_some() && first_owned != second_owned {
        return Some(service_errno_raw(18, current_is_linux()));
    }
    if !downloads_route_valid(first) || second.is_some_and(|path| !downloads_route_valid(path)) {
        return Some(service_errno_raw(22, current_is_linux()));
    }
    if let Some(second) = second {
        let mut paths = alloc::string::String::new();
        if paths.try_reserve_exact(first.len() + 1 + second.len()).is_err() {
            return Some(service_errno_raw(12, current_is_linux()));
        }
        paths.push_str(first);
        paths.push('\0');
        paths.push_str(second);
        Some(submit_service_mutation(frame, op, flags, &paths))
    } else {
        Some(submit_service_mutation(frame, op, flags, first))
    }
}

#[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
fn submit_service_mutation(frame: &mut SyscallFrame, op: u64, flags: u64, paths: &str) -> u64 {
    submit_service_mutation_at(frame, op, flags, paths, None)
}

#[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
fn submit_service_mutation_at(
    frame: &mut SyscallFrame,
    op: u64,
    flags: u64,
    paths: &str,
    directory: Option<(u64, ServiceFdAuthority)>,
) -> u64 {
    let linux = current_is_linux();
    let error = |errno| {
        if linux || op == ::sunlight_ipc::vfs_rpc::file_transport::MKDIR || errno == 16 {
            service_errno_raw(errno, linux)
        } else {
            u64::MAX
        }
    };
    let storage_admin = has_storage_admin();
    let mut sched = crate::sched::SCHEDULER.lock();
    let caps = crate::capability::CAP_BROKER.lock();
    let pid = sched.current_pid();
    match crate::ipc::vfs_file_call(
        pid, crate::ipc::FileOperation::MutateNamespace {
            op, flags, paths, storage_admin,
            anchor: directory.map_or(0, |(token, _)| token),
        },
        directory.map(|(_, authority)| authority), &mut sched, &caps, |_, _, _| Err(5),
    ) {
        Ok(crate::ipc::FileCall::Pending) => {
            sched.account_and_apply_churn_penalty();
            let tick = sched.global_tick;
            if let Some(index) = sched.current_process_index() {
                sched.processes[index].block_start_tick = tick;
                sched.remove_from_ready_queues(index);
            }
            frame.rcx = frame.rcx.saturating_sub(2);
            crate::sched::request_reschedule();
            frame.rax
        }
        Ok(crate::ipc::FileCall::Complete(completion)) if completion.errno == 0 => 0,
        Ok(crate::ipc::FileCall::Complete(completion)) => error(completion.errno),
        Err(_) => error(5),
    }
}

#[cfg(feature = "vfs_c2e_candidate")]
fn downloads_at_mutation(
    frame: &mut SyscallFrame,
    op: u64,
    flags: u64,
    first: (i32, u64),
    second: Option<(i32, u64)>,
) -> Option<u64> {
    let read = |(fd, ptr)| {
        let (token, authority, rights) = service_fd(fd)?;
        let path = match read_user_cstr(ptr, USER_PATH_MAX) {
            Ok(bytes) => bytes,
            Err(error) => return Some(Err(user_memory_failure(error))),
        };
        if path.starts_with(b"/") {
            return None;
        }
        if !rights.contains(crate::process::fd_table::CapRights::new(
            crate::process::fd_table::CapRights::FSTAT,
        )) {
            return Some(Err(linux_errno(13)));
        }
        if path.is_empty() {
            return Some(Err(linux_errno(2)));
        }
        Some(alloc::string::String::from_utf8(path)
            .map(|path| ((token, authority), path))
            .map_err(|_| linux_errno(22)))
    };
    let first = read(first);
    let target = second.and_then(read);
    match (first, target) {
        (None, None) => None,
        (Some(Err(error)), _) | (_, Some(Err(error))) => Some(error),
        (Some(Ok((directory, path))), None) if second.is_none() => {
            Some(submit_service_mutation_at(frame, op, flags, &path, Some(directory)))
        }
        (Some(Ok((directory, mut path))), Some(Ok((other, target)))) => {
            if directory.1 != other.1 {
                return Some(linux_errno(9));
            }
            if path.try_reserve_exact(1 + target.len()).is_err() {
                return Some(linux_errno(12));
            }
            path.push('\0');
            path.push_str(&target);
            Some(submit_service_mutation_at(frame, op, other.0, &path, Some(directory)))
        }
        _ => Some(linux_errno(18)),
    }
}

fn sys_linux_mkdirat(frame: &mut SyscallFrame) -> u64 {
    #[cfg(feature = "vfs_c2e_candidate")]
    if let Some(result) = downloads_at_mutation(
        frame, ::sunlight_ipc::vfs_rpc::file_transport::MKDIR, frame.rdx & 0o777, (frame.rdi as i32, frame.rsi), None,
    ) {
        return result;
    }
    #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
    if namespace_mutation_routed((frame.rdi as i32, frame.rsi), None) {
        return service_namespace_mutation(frame, ::sunlight_ipc::vfs_rpc::file_transport::MKDIR,
            frame.rdx & 0o777, (frame.rdi as i32, frame.rsi), None);
    }
    let dirfd = frame.rdi as i32;
    let path = match linux_resolve_at(dirfd, frame.rsi) {
        Ok(path) => path,
        Err(error) => return error,
    };
    #[cfg(feature = "vfs_c2e_candidate")]
    if let Some(result) = downloads_mutation(frame, ::sunlight_ipc::vfs_rpc::file_transport::MKDIR,
        frame.rdx & 0o777, &path, None) {
        return result;
    }
    if procfs::owns(&path) {
        return linux_errno(30);
    }
    linux_errno(5)
}

fn sys_linux_readlinkat(frame: &mut SyscallFrame) -> u64 {
    let dirfd = frame.rdi as i32;
    let buf_ptr = frame.rdx;
    let bufsiz = frame.r10;
    if bufsiz > isize::MAX as u64 {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }
    if bufsiz != 0
        && (buf_ptr == 0 || crate::memory::user::UserRange::new(buf_ptr, bufsiz as usize).is_err())
    {
        return linux_errno(sunlight_compat_linux::abi::EFAULT as u64);
    }
    let path = match linux_resolve_at(dirfd, frame.rsi) {
        Ok(path) => path,
        Err(error) => return error,
    };
    if procfs::owns(&path) {
        return procfs::readlink(&path, buf_ptr, bufsiz as usize);
    }
    linux_errno(5)
}

fn abandon_process_fds(sched: &mut crate::sched::Scheduler, fds: [i32; 2]) {
    for fd in fds {
        if let Ok(entry) = sched.current_shared_process_mut().fd_table.take(fd) {
            if entry.release_backend {
                close_file_handle(entry.handle);
            }
        }
    }
}

fn sys_linux_set_tid_address(frame: &mut SyscallFrame) -> u64 {
    let tidptr = frame.rdi;
    if tidptr != 0 && crate::memory::user::UserAddress::new(tidptr).is_err() {
        return linux_errno(14); // EFAULT
    }

    sched::with_scheduler(|s| {
        let process = s.current_process_mut();
        if let Some(state) = process.linux_state_mut() {
            state.tid_address = tidptr;
        }
        process.pid as u64
    })
}

fn sys_linux_set_robust_list(frame: &mut SyscallFrame) -> u64 {
    let head = frame.rdi;
    let len = frame.rsi;
    if head != 0 && crate::memory::user::UserRange::new(head, 24).is_err() {
        return linux_errno(14); // EFAULT
    }
    if len != 24 {
        return linux_errno(22); // EINVAL
    }
    sched::with_scheduler(|s| {
        let process = s.current_process_mut();
        if let Some(state) = process.linux_state_mut() {
            state.robust_list_head = head;
            state.robust_list_len = len;
            0
        } else {
            linux_errno(38)
        }
    })
}

fn sys_linux_rseq(_frame: &mut SyscallFrame) -> u64 {
    linux_errno(38) // ENOSYS: libc should continue with rseq disabled.
}

fn sys_linux_getrandom(frame: &mut SyscallFrame) -> u64 {
    let len = frame.rsi as usize;
    let flags = frame.rdx;
    if flags & !sunlight_compat_linux::abi::GRND_NONBLOCK != 0 {
        return linux_errno(22); // EINVAL: GRND_RANDOM/INSECURE not implemented
    }

    if len == 0 {
        return 0;
    }
    if frame.rdi == 0 || len > isize::MAX as usize {
        return linux_errno(14); // EFAULT
    }

    // Linux-compatible callers must receive the same conditioned secure stream
    // as native callers. Do not substitute timing jitter when entropy is absent.
    let mut written = 0usize;
    while written < len {
        let mut chunk = [0u8; 32];
        let n = (len - written).min(chunk.len());
        if !crate::entropy::fill(&mut chunk[..n]) {
            return linux_errno(11); // EAGAIN: secure entropy not ready
        }
        let Some(dst) = frame.rdi.checked_add(written as u64) else {
            return linux_errno(14);
        };
        if crate::memory::user::copy_to_current(dst, &chunk[..n]).is_err() {
            return linux_errno(14);
        }
        written += n;
    }

    len as u64
}

/// Native poll uses the C LP64 pollfd layout (i32, i16, i16). Readiness
/// checking and wait registration share the producer scheduler lock. Retain
/// the absolute deadline across syscall replay, including unrelated wakes.
fn sys_native_pipe_poll(frame: &mut SyscallFrame) -> u64 {
    let count = frame.rsi as usize;
    let timeout = frame.rdx as i32;
    if count > 256 {
        return ERR_EINVAL;
    }
    let mut storage = [0u8; 256 * 8];
    let fds = &mut storage[..count * 8];
    if count != 0
        && (crate::memory::user::copy_from_current(frame.rdi, fds).is_err()
            || crate::memory::user::copy_to_current(frame.rdi, fds).is_err())
    {
        return u64::MAX;
    }
    let (ready, blocked) = {
        let mut sched = crate::sched::SCHEDULER.lock();
        if sched.current_process().foreground.cancel != 0 {
            sched.current_process_mut().native_poll_deadline = None;
            return u64::MAX;
        }
        let mut tty_tab = None;
        let mut ready = 0;
        for record in fds.chunks_exact_mut(8) {
            let fd = i32::from_ne_bytes(record[..4].try_into().unwrap());
            let events = i16::from_ne_bytes(record[4..6].try_into().unwrap());
            let revents = if fd < 0 {
                0
            } else if let Some(entry) = sched.current_shared_process().fd_table.get(fd) {
                let h = entry.handle;
                if h.is_tty_stdin() {
                    tty_tab = Some(h.tty_tab() as usize);
                }
                let readiness =
                    crate::process::epoll::descriptor_events(fd, h, sched.current_shared_process());
                (readiness
                    & events
                    & (crate::process::epoll::POLLIN
                        | crate::process::epoll::POLLPRI
                        | crate::process::epoll::POLLOUT))
                    | (readiness
                        & (crate::process::epoll::POLLERR | crate::process::epoll::POLLHUP))
            } else {
                crate::process::epoll::POLLNVAL
            };
            record[6..8].copy_from_slice(&revents.to_ne_bytes());
            ready += u64::from(revents != 0);
        }
        let now = sched.global_tick;
        let deadline = if timeout > 0 {
            let saved = sched.current_process().native_poll_deadline;
            Some(saved.unwrap_or_else(|| now.saturating_add(native_poll_timeout_ticks(timeout))))
        } else {
            None
        };
        let blocked = ready == 0 && timeout != 0 && deadline.is_none_or(|end| now < end);
        sched.current_process_mut().native_poll_deadline = if blocked { deadline } else { None };
        if blocked {
            sched.block_current_native_poll(tty_tab, deadline.map_or(u64::MAX, |end| end - now));
        }
        (ready, blocked)
    };
    if count != 0 && crate::memory::user::copy_to_current(frame.rdi, fds).is_err() {
        return u64::MAX;
    }
    if blocked {
        frame.rcx = frame.rcx.saturating_sub(2);
        crate::sched::request_reschedule_after_sysret();
        return frame.rax;
    }
    ready
}

fn native_poll_timeout_ticks(timeout_ms: i32) -> u64 {
    if timeout_ms < 0 {
        u64::MAX
    } else {
        (timeout_ms as u64)
            .saturating_mul(crate::timekeeping::TICK_HZ)
            .saturating_add(999)
            / 1000
    }
}

#[cfg(test)]
mod native_poll_tests {
    use super::native_poll_timeout_ticks;

    #[test]
    fn timeout_conversion_rounds_up_without_catch_up_zero() {
        assert_eq!(native_poll_timeout_ticks(-1), u64::MAX);
        assert_eq!(native_poll_timeout_ticks(0), 0);
        assert_eq!(native_poll_timeout_ticks(1), 1);
        assert_eq!(native_poll_timeout_ticks(10), 1);
        assert_eq!(native_poll_timeout_ticks(1000), 100);
    }
}

fn sys_linux_poll(frame: &mut SyscallFrame, user_rsp: u64) -> u64 {
    let ms = frame.rdx as i32;
    let (deadline, _) = resume_linux_poll(frame, user_rsp);
    sys_linux_poll_with_timeout(frame, user_rsp, deadline, (ms >= 0).then(|| ms as u64 * 1_000_000), None)
}

/// x86-64 pselect6 takes three arrays of 64-bit bitmaps and a pointer
/// to { sigset_t *, size_t } in r9.
fn sys_linux_pselect6(frame: &mut SyscallFrame, user_rsp: u64) -> u64 {
    use super::linux_signal::{masked_wait_supported, MaskedWait};
    use crate::memory::user::{copy_from_current, copy_to_current, validate_current_write};
    use crate::process::epoll::{
        descriptor_events, POLLERR, POLLHUP, POLLIN, POLLOUT, POLLPRI,
    };

    let (resumed_deadline, resumed_wait) = {
        let mut sched = sched::SCHEDULER.lock();
        let task = sched.current_process_mut();
        let deadline = task.linux_state_mut().and_then(|state| {
            state.poll_wake_tick = None;
            state.pselect_deadline_ns.take()
        });
        let wait = task.linux_signal.wait.take();
        if let Some(wait) = wait {
            // A signal that won while parked is handled before retrying fd
            // or user-memory validation. The return RIP is past SYSCALL.
            let outcome = pselect_signal_context(&mut sched, frame, user_rsp, wait.original);
            sched = finish_pselect_signal(sched, outcome);
            sched.current_process_mut().signal_state.set_blocked_mask(wait.original);
        }
        (deadline, wait)
    };
    let nfds = frame.rdi as i32;
    if !(0..=1024).contains(&nfds) {
        return linux_errno(22);
    }
    let nfds = nfds as usize;
    let bytes = nfds.div_ceil(64) * 8;
    let pointers = [frame.rsi, frame.rdx, frame.r10];
    let mut requested = [[0u8; 128]; 3];
    let mut result = [[0u8; 128]; 3];

    let timeout = frame.r8;
    let duration_ns = if timeout == 0 {
        None
    } else {
        let mut wire = [0u8; 16];
        if copy_from_current(timeout, &mut wire).is_err() {
            return linux_errno(14);
        }
        let sec = i64::from_le_bytes(wire[..8].try_into().unwrap());
        let ns = i64::from_le_bytes(wire[8..].try_into().unwrap());
        if sec < 0 || !(0..1_000_000_000).contains(&ns) {
            return linux_errno(22);
        }
        Some((sec as u64).saturating_mul(1_000_000_000).saturating_add(ns as u64))
    };
    let mut temporary = resumed_wait.map(|wait| wait.temporary);
    if resumed_wait.is_none() && frame.r9 != 0 {
        let mut arg = [0u8; 16];
        if copy_from_current(frame.r9, &mut arg).is_err() {
            return linux_errno(14);
        }
        let mask = u64::from_le_bytes(arg[..8].try_into().unwrap());
        let size = u64::from_le_bytes(arg[8..].try_into().unwrap());
        if mask != 0 {
            if size != 8 {
                return linux_errno(22);
            }
            let mut wire = [0; 8];
            if copy_from_current(mask, &mut wire).is_err() {
                return linux_errno(14);
            }
            temporary = Some(u64::from_le_bytes(wire));
        }
    }

    for (i, ptr) in pointers.into_iter().enumerate() {
        if ptr != 0 && bytes != 0
            && (copy_from_current(ptr, &mut requested[i][..bytes]).is_err()
                || validate_current_write(ptr, bytes).is_err())
        {
            return linux_errno(14);
        }
    }

    let deadline = resumed_deadline.or_else(|| {
        duration_ns.map(|ns| crate::timekeeping::monotonic_ns().saturating_add(ns))
    });
    let mut count = 0;
    {
        let mut sched = sched::SCHEDULER.lock();
        let process = sched.current_shared_process();
        let masks = [POLLIN | POLLHUP | POLLERR, POLLOUT | POLLERR, POLLPRI];
        for fd in 0..nfds {
            let byte = fd / 8;
            let bit = 1 << (fd % 8);
            if !requested.iter().any(|set| set[byte] & bit != 0) {
                continue;
            }
            let Some(entry) = process.fd_table.get(fd as i32) else {
                return linux_errno(9);
            };
            let events = descriptor_events(fd as i32, entry.handle, process);
            for i in 0..3 {
                if requested[i][byte] & bit != 0 && events & masks[i] != 0 {
                    result[i][byte] |= bit;
                    count += 1;
                }
            }
        }

        let wait = if let Some(temporary) = temporary {
            let task = sched.current_process_mut();
            if !masked_wait_supported(task) {
                return linux_errno(95);
            }
            let original = task.signal_state.get_blocked_mask();
            task.signal_state.set_blocked_mask(temporary);
            let outcome = pselect_signal_context(&mut sched, frame, user_rsp, original);
            sched = finish_pselect_signal(sched, outcome);
            Some(MaskedWait { original, temporary })
        } else {
            None
        };

        let now = crate::timekeeping::monotonic_ns();
        if count == 0 && deadline.is_none_or(|end| end > now) {
            let ticks = deadline.map_or(u64::MAX, |end| {
                let remaining = end - now;
                remaining.div_ceil(1_000_000_000 / crate::timekeeping::TICK_HZ)
            });
            if let Some(state) = sched.current_process_mut().linux_state_mut() {
                state.pselect_deadline_ns = deadline;
            }
            // Readiness and wait registration share the producer's lock.
            // Retry on every wake, without publishing empty sets or extending
            // the original deadline after an unrelated wake.
            sched.current_process_mut().linux_signal.wait = wait;
            sched.block_current_linux_poll(ticks);
            if wait.is_some() && option_env!("SUNLIGHT_BTOP06_WAIT_TRACE") == Some("1") {
                crate::serial_println!("[PSELECT] park tid={} cpu={} nfds={}", sched.current_process().pid,
                    sched::current_cpu_id(), nfds);
            }
            frame.rcx = frame.rcx.saturating_sub(2);
            crate::sched::request_park_after_sysret();
            return frame.rax;
        }
        if let Some(wait) = wait {
            sched.current_process_mut().signal_state.set_blocked_mask(wait.original);
        }
    }
    for (i, ptr) in pointers.into_iter().enumerate() {
        if ptr != 0 && bytes != 0 && copy_to_current(ptr, &result[i][..bytes]).is_err() {
            return linux_errno(14);
        }
    }
    if let Some(end) = deadline {
        let ns = end.saturating_sub(crate::timekeeping::monotonic_ns());
        let mut wire = [0; 16];
        wire[..8].copy_from_slice(&(ns / 1_000_000_000).to_le_bytes());
        wire[8..].copy_from_slice(&(ns % 1_000_000_000).to_le_bytes());
        // Linux preserves the successful result if timeout writeback fails.
        let _ = copy_to_current(timeout, &wire);
    }
    count
}

/// SYSCALL already clobbered RCX and R11. Reconstruct the context the
/// caller would see after SYSRET, with EINTR in RAX, before building the
/// handler frame. The ordinary syscall entry/exit sequence is untouched.
fn pselect_signal_context(
    sched: &mut sched::Scheduler, f: &SyscallFrame, rsp: u64, original: u64,
) -> Result<Option<[u64; 20]>, i32> {
    let mut regs = [
        f.r15, f.r14, f.r13, f.r12, f.rbp, f.rbx, f.r11, f.r10, f.r9, f.r8,
        f.rdi, f.rsi, f.rdx, f.rcx, linux_errno(4),
        f.rcx, super::userspace::USER_CS, f.r11 | 0x200, rsp, super::userspace::USER_SS,
    ];
    let idx = sched.current_process_index().expect("pselect current task");
    super::linux_signal::deliver_pending(sched, idx, &mut regs, Some(original))
        .map(|delivered| delivered.then_some(regs))
}

fn finish_pselect_signal<G>(guard: G, outcome: Result<Option<[u64; 20]>, i32>) -> G {
    match outcome {
        Ok(None) => guard,
        Ok(Some(regs)) => {
            drop(guard);
            // The validated frame is on the current supervisor stack and
            // interrupts are still masked, as on the SIG-01 return path.
            unsafe { sched::context::iretq_to_context(regs.as_ptr() as u64) }
        }
        Err(code) => {
            drop(guard);
            process_exit(code);
        }
    }
}

fn sys_linux_ppoll(frame: &mut SyscallFrame, user_rsp: u64) -> u64 {
    let (deadline, saved_mask) = resume_linux_poll(frame, user_rsp);
    let duration = if frame.rdx == 0 {
        None
    } else {
        let mut wire = [0; 16];
        if crate::memory::user::copy_from_current(frame.rdx, &mut wire).is_err() {
            return linux_errno(14);
        }
        let seconds = i64::from_ne_bytes(wire[..8].try_into().unwrap());
        let nanos = i64::from_ne_bytes(wire[8..].try_into().unwrap());
        if seconds < 0 || !(0..1_000_000_000).contains(&nanos) {
            return linux_errno(22);
        }
        Some((seconds as u64).saturating_mul(1_000_000_000).saturating_add(nanos as u64))
    };
    let mut mask = saved_mask;
    if mask.is_none() && frame.r10 != 0 {
        if frame.r8 != 8 {
            return linux_errno(22);
        }
        let mut bytes = [0; 8];
        if crate::memory::user::copy_from_current(frame.r10, &mut bytes).is_err() {
            return linux_errno(14);
        }
        mask = Some(u64::from_ne_bytes(bytes));
    }
    sys_linux_poll_with_timeout(frame, user_rsp, deadline, duration, mask)
}

fn resume_linux_poll(frame: &SyscallFrame, user_rsp: u64) -> (Option<u64>, Option<u64>) {
    let mut sched = sched::SCHEDULER.lock();
    let task = sched.current_process_mut();
    let saved = task.linux_state_mut().and_then(|state| state.poll_deadline_ns.take());
    if let Some(wait) = task.linux_signal.wait.take() {
        let outcome = pselect_signal_context(&mut sched, frame, user_rsp, wait.original);
        sched = finish_pselect_signal(sched, outcome);
        sched.current_process_mut().signal_state.set_blocked_mask(wait.original);
        return (saved, Some(wait.temporary));
    }
    (saved, None)
}

fn sys_linux_poll_with_timeout(
    frame: &mut SyscallFrame, user_rsp: u64, saved: Option<u64>, duration: Option<u64>, temporary: Option<u64>,
) -> u64 {
    use crate::memory::user::{copy_from_current, copy_to_current, validate_current_write};
    use crate::process::epoll::{descriptor_events, POLLIN, POLLPRI, POLLOUT, POLLERR, POLLHUP, POLLNVAL};
    use super::linux_signal::{masked_wait_supported, MaskedWait};
    if frame.rsi > 1024 {
        return linux_errno(22);
    }
    let bytes = frame.rsi as usize * 8;
    let mut records = alloc::vec![0; bytes];
    if bytes != 0 && (copy_from_current(frame.rdi, &mut records).is_err()
        || validate_current_write(frame.rdi, bytes).is_err()) {
        return linux_errno(14);
    }

    let mut sched = sched::SCHEDULER.lock();
    let task = sched.current_process_mut();
    if task.name[..4].eq_ignore_ascii_case(b"note") {
        if let Some(state) = task.linux_state_mut() {
            if !state.note_ready_logged {
                state.note_ready_logged = true;
                crate::serial_println!("[HELIOS-NOTE] interactive-ready");
            }
        }
    }
    let process = sched.current_shared_process();
    let mut count = 0;
    for record in records.chunks_exact_mut(8) {
        let fd = i32::from_ne_bytes(record[..4].try_into().unwrap());
        let requested = i16::from_ne_bytes(record[4..6].try_into().unwrap());
        let events = if fd < 0 {
            0
        } else if let Some(entry) = process.fd_table.get(fd) {
            descriptor_events(fd, entry.handle, process)
                & ((requested & (POLLIN | POLLPRI | POLLOUT)) | POLLERR | POLLHUP | POLLNVAL)
        } else {
            POLLNVAL
        };
        record[6..].copy_from_slice(&events.to_ne_bytes());
        count += u64::from(events != 0);
    }

    let now = crate::timekeeping::monotonic_ns();
    let deadline = saved.or_else(|| duration.map(|ns| now.saturating_add(ns)));
    if count == 0 && deadline.is_none_or(|end| now < end) {
        let task = sched.current_process_mut();
        if masked_wait_supported(task) {
            let original = task.signal_state.get_blocked_mask();
            let temporary = temporary.unwrap_or(original);
            task.signal_state.set_blocked_mask(temporary);
            let outcome = pselect_signal_context(&mut sched, frame, user_rsp, original);
            sched = finish_pselect_signal(sched, outcome);
            sched.current_process_mut().linux_signal.wait = Some(MaskedWait { original, temporary });
        } else if temporary.is_some() {
            return linux_errno(95);
        }
        let ticks = deadline.map_or(u64::MAX, |end| {
            (end - now).div_ceil(1_000_000_000 / crate::timekeeping::TICK_HZ)
        });
        sched.current_process_mut().linux_state_mut().unwrap().poll_deadline_ns = deadline;
        sched.block_current_linux_poll(ticks);
        frame.rcx = frame.rcx.saturating_sub(2);
        crate::sched::request_park_after_sysret();
        return frame.rax;
    }
    drop(sched);
    if bytes != 0 && copy_to_current(frame.rdi, &records).is_err() {
        return linux_errno(14);
    }
    if frame.rax == 271 && frame.rdx != 0 {
        let ns = deadline.unwrap().saturating_sub(crate::timekeeping::monotonic_ns());
        let mut wire = [0; 16];
        wire[..8].copy_from_slice(&(ns / 1_000_000_000).to_ne_bytes());
        wire[8..].copy_from_slice(&(ns % 1_000_000_000).to_ne_bytes());
        let _ = copy_to_current(frame.rdx, &wire);
    }
    count
}

fn linux_poll_timeout_ticks(timeout_ms: i32) -> u64 {
    if timeout_ms < 0 {
        u64::MAX
    } else {
        (timeout_ms as u64)
            .saturating_mul(crate::timekeeping::TICK_HZ)
            .saturating_add(999)
            / 1000
    }
}

fn sys_linux_clock_gettime(frame: &mut SyscallFrame) -> u64 {
    let clock_id = frame.rdi as i32;
    let tp_ptr = frame.rsi;

    if tp_ptr == 0 || crate::memory::user::UserRange::new(tp_ptr, 16).is_err() {
        return linux_errno(14); // EFAULT
    }

    let (sec, nsec) = match clock_id {
        sunlight_compat_linux::abi::CLOCK_REALTIME => {
            let Some([sec, nanos]) = crate::arch::x86_64::rtc::unix_timespec() else {
                return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
            };
            let Ok(sec) = i64::try_from(sec) else {
                return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
            };
            (sec, nanos as i64)
        }
        sunlight_compat_linux::abi::CLOCK_MONOTONIC => {
            let ns = crate::timekeeping::monotonic_ns();
            ((ns / 1_000_000_000) as i64, (ns % 1_000_000_000) as i64)
        }
        _ => return linux_errno(sunlight_compat_linux::abi::EINVAL as u64),
    };

    let mut buf = [0u8; 16];
    buf[0..8].copy_from_slice(&sec.to_ne_bytes());
    buf[8..16].copy_from_slice(&nsec.to_ne_bytes());

    if crate::memory::user::copy_to_current(tp_ptr, &buf).is_err() {
        return linux_errno(14);
    }

    0
}

/// Linux `epoll_create` / `epoll_create1`.
/// For create1, `rdi` holds flags (`EPOLL_CLOEXEC`); for legacy create, flags
/// were cleared to 0 by the translate path.
fn sys_linux_epoll_create(frame: &mut SyscallFrame) -> u64 {
    epoll_create_impl(frame, true)
}

fn sys_native_epoll_create(frame: &mut SyscallFrame) -> u64 {
    epoll_create_impl(frame, false)
}

fn epoll_create_impl(frame: &mut SyscallFrame, linux: bool) -> u64 {
    let flags = frame.rdi as u32;
    // Linux EPOLL_CLOEXEC == O_CLOEXEC == 0x80000
    const EPOLL_CLOEXEC: u32 = 0x0008_0000;
    if flags & !EPOLL_CLOEXEC != 0 {
        return epoll_errno(linux, 22);
    }
    let cloexec = flags & EPOLL_CLOEXEC != 0;
    let mut sched = crate::sched::SCHEDULER.lock();
    match crate::process::epoll::create_epoll_fd(&mut *sched, cloexec) {
        Ok(fd) => fd as u64,
        Err(e) => epoll_error(linux, e),
    }
}

/// Linux `epoll_ctl(epfd, op, fd, event)`.
fn sys_linux_epoll_ctl(frame: &mut SyscallFrame) -> u64 {
    epoll_ctl_impl(frame, true)
}

fn sys_native_epoll_ctl(frame: &mut SyscallFrame) -> u64 {
    epoll_ctl_impl(frame, false)
}

fn epoll_ctl_impl(frame: &mut SyscallFrame, linux: bool) -> u64 {
    epoll_ctl_impl_external(frame, linux, None, linux)
}

fn epoll_ctl_impl_external(
    frame: &mut SyscallFrame,
    linux: bool,
    external: Option<u64>,
    error_linux: bool,
) -> u64 {
    use crate::process::epoll::{EPOLL_CTL_ADD, EPOLL_CTL_DEL, EPOLL_CTL_MOD, EPOLL_EVENT_SIZE};

    let epfd = frame.rdi as i32;
    let op = frame.rsi as i32;
    let target_fd = frame.rdx as i32;
    let event_ptr = frame.r10;
    if !matches!(op, EPOLL_CTL_ADD | EPOLL_CTL_MOD | EPOLL_CTL_DEL) || epfd == target_fd {
        return epoll_errno(error_linux, 22);
    }

    let epoll_idx = {
        let sched = crate::sched::SCHEDULER.lock();
        let Some(ep_entry) = sched.current_shared_process().fd_table.get(epfd).copied() else {
            return epoll_errno(error_linux, 9);
        };
        if !ep_entry.handle.is_epoll() {
            return epoll_errno(error_linux, 9);
        }

        // Target must exist for ADD/MOD (except we allow ADD only for open fds).
        if op == EPOLL_CTL_ADD || op == EPOLL_CTL_MOD {
            if sched
                .current_shared_process()
                .fd_table
                .get(target_fd)
                .is_none()
            {
                return epoll_errno(error_linux, 9);
            }
        }

        ep_entry.handle.epoll_index()
    };

    // DEL may pass a null event pointer.
    // Do not hold SCHEDULER across copy_from_current: that helper resolves the
    // current address space through the scheduler and would recursively lock it.
    let (events, data) = if op == EPOLL_CTL_DEL {
        (0u32, [0u8; 8])
    } else {
        if event_ptr == 0 {
            return epoll_errno(error_linux, 14);
        }
        let mut wire = [0u8; 16];
        let size = if linux { EPOLL_EVENT_SIZE } else { 16 };
        if crate::memory::user::copy_from_current(event_ptr, &mut wire[..size]).is_err() {
            return epoll_errno(error_linux, 14);
        }
        let events = u32::from_ne_bytes(wire[0..4].try_into().unwrap());
        let mut data = [0u8; 8];
        let offset = if linux { 4 } else { 8 };
        data.copy_from_slice(&wire[offset..offset + 8]);
        (events, data)
    };

    // Revalidate under the same scheduler lock as registration mutation/close.
    let sched = crate::sched::SCHEDULER.lock();
    let process = sched.current_shared_process();
    if !process
        .fd_table
        .get(epfd)
        .is_some_and(|e| e.handle.is_epoll() && e.handle.epoll_index() == epoll_idx)
    {
        return epoll_errno(error_linux, 9);
    }
    if op != EPOLL_CTL_DEL {
        let Some(target) = process.fd_table.get(target_fd) else {
            return epoll_errno(error_linux, 9);
        };
        if external.is_some() {
            if !target.handle.is_inet_socket() {
                return epoll_errno(error_linux, 22);
            }
            if crate::process::inet_socket::generation(target.handle.inet_socket_index())
                != frame.r9 >> 8
            {
                return epoll_errno(error_linux, 9);
            }
        }
        if target.handle.is_inet_socket()
            && events & (crate::process::epoll::EPOLLET | crate::process::epoll::EPOLLONESHOT) != 0
        {
            return epoll_errno(error_linux, 22);
        }
    }
    match crate::process::epoll::ctl_external(epoll_idx, op, target_fd, events, data, external) {
        Ok(()) => 0,
        Err(e) => epoll_error(error_linux, e),
    }
}

/// Linux `epoll_wait` / `epoll_pwait` (signal mask ignored for pwait).
/// `rdi=epfd, rsi=events, rdx=maxevents, r10=timeout_ms` (r8=sigset for pwait).
///
/// Syscall entry runs with interrupts disabled (`cli`), so the task records a
/// scheduler deadline instead of waiting in-place. The next timer interrupt
/// deschedules it; either TTY input or the deadline makes it runnable again.
fn sys_linux_epoll_wait(frame: &mut SyscallFrame) -> u64 {
    epoll_wait_impl(frame, true)
}

/// Native-only bridge. No user pointer is used while holding SCHEDULER.
/// mode 0 snapshots all external interests; mode 1 merges observations with
/// local readiness; mode 2 installs an external identity through ordinary ctl.
fn sys_native_epoll_bridge(frame: &mut SyscallFrame) -> u64 {
    use crate::process::epoll::{self, ExternalObservation};
    let mode = frame.r9 & 0xff;
    if mode > 3 || (mode != 2 && frame.r9 != mode) {
        return linux_errno(22);
    }
    if mode == 3 {
        let sched = crate::sched::SCHEDULER.lock();
        let Some(entry) = sched
            .current_shared_process()
            .fd_table
            .get(frame.rdi as i32)
        else {
            return linux_errno(9);
        };
        return if entry.handle.is_inet_socket() {
            crate::process::inet_socket::generation(entry.handle.inet_socket_index())
        } else {
            0
        };
    }
    if mode == 2 {
        return epoll_ctl_impl_external(
            frame,
            false,
            (frame.r8 != u64::MAX).then_some(frame.r8),
            true,
        );
    }
    let count = frame.rdx as usize;
    if count > 64 || (mode == 0 && count != 64) || (mode == 1 && (frame.r8 == 0 || frame.r8 > 128))
    {
        return linux_errno(22);
    }
    let mut observations = alloc::vec![ExternalObservation::default(); count];
    if mode == 1 && count != 0 {
        let bytes = unsafe {
            core::slice::from_raw_parts_mut(observations.as_mut_ptr() as *mut u8, count * 32)
        };
        if crate::memory::user::copy_from_current(frame.rsi, bytes).is_err() {
            return linux_errno(14);
        }
        if observations
            .iter()
            .any(|o| o.reserved != 0 || o.ready & !0x1d != 0)
        {
            return linux_errno(22);
        }
    }
    let sched = crate::sched::SCHEDULER.lock();
    let Some(entry) = sched
        .current_shared_process()
        .fd_table
        .get(frame.rdi as i32)
    else {
        return linux_errno(9);
    };
    if !entry.handle.is_epoll() {
        return linux_errno(9);
    }
    let idx = entry.handle.epoll_index();
    if mode == 0 {
        let snapshot = match epoll::external_snapshot(idx, sched.current_shared_process()) {
            Ok(s) => s,
            Err(e) => return linux_errno(e.to_linux_errno()),
        };
        drop(sched);
        let bytes = unsafe {
            core::slice::from_raw_parts(snapshot.as_ptr() as *const u8, snapshot.len() * 32)
        };
        if !bytes.is_empty() && crate::memory::user::copy_to_current(frame.rsi, bytes).is_err() {
            return linux_errno(14);
        }
        return snapshot.len() as u64;
    }
    let ready = match epoll::collect_ready_external(idx, frame.r8 as usize, &sched, &observations) {
        Ok(r) => r,
        Err(e) => return linux_errno(e.to_linux_errno()),
    };
    drop(sched);
    let mut bytes = alloc::vec![0u8; ready.len() * 16];
    for (i, event) in ready.iter().enumerate() {
        bytes[i * 16..i * 16 + 4].copy_from_slice(&event.events.to_ne_bytes());
        bytes[i * 16 + 8..i * 16 + 16].copy_from_slice(&event.data);
    }
    if !bytes.is_empty() && crate::memory::user::copy_to_current(frame.r10, &bytes).is_err() {
        return linux_errno(14);
    }
    ready.len() as u64
}
fn sys_native_epoll_wait(frame: &mut SyscallFrame) -> u64 {
    epoll_wait_impl(frame, false)
}

fn epoll_wait_impl(frame: &mut SyscallFrame, linux: bool) -> u64 {
    use crate::process::epoll::EPOLL_EVENT_SIZE;

    let epfd = frame.rdi as i32;
    let events_ptr = frame.rsi;
    let maxevents = frame.rdx as i32;
    let timeout_ms = frame.r10 as i32;

    if maxevents <= 0 {
        return epoll_errno(linux, 22);
    }
    let maxevents = (maxevents as usize).min(128);
    let event_size = if linux { EPOLL_EVENT_SIZE } else { 16 };

    let bytes = maxevents
        .checked_mul(event_size)
        .filter(|&b| b > 0)
        .unwrap_or(0);
    if events_ptr == 0 || crate::memory::user::UserRange::new(events_ptr, bytes).is_err() {
        return epoll_errno(linux, 14);
    }

    let epoll_idx = {
        let sched = crate::sched::SCHEDULER.lock();
        let Some(ep_entry) = sched.current_shared_process().fd_table.get(epfd) else {
            return epoll_errno(linux, 9);
        };
        if !ep_entry.handle.is_epoll() {
            return epoll_errno(linux, 9);
        }
        ep_entry.handle.epoll_index()
    };

    let (ready, blocked) = {
        let mut sched = crate::sched::SCHEDULER.lock();
        let ready = match crate::process::epoll::collect_ready(epoll_idx, maxevents, &*sched) {
            Ok(r) => r,
            Err(e) => {
                if !linux {
                    sched.current_process_mut().native_poll_deadline = None;
                }
                return epoll_error(linux, e);
            }
        };
        // The producer also takes SCHEDULER before publishing an event and
        // waking pollers. Register the wait under that same lock so a write
        // cannot land after the empty check but before we sleep.
        let blocked = if linux {
            let blocked = ready.is_empty() && timeout_ms != 0;
            if blocked {
                sched.block_current_linux_poll(linux_poll_timeout_ticks(timeout_ms));
            }
            blocked
        } else {
            let now = sched.global_tick;
            let deadline =
                if timeout_ms > 0 {
                    let saved = sched.current_process().native_poll_deadline;
                    Some(saved.unwrap_or_else(|| {
                        now.saturating_add(native_poll_timeout_ticks(timeout_ms))
                    }))
                } else {
                    None
                };
            let blocked =
                ready.is_empty() && timeout_ms != 0 && deadline.is_none_or(|end| now < end);
            sched.current_process_mut().native_poll_deadline =
                if blocked { deadline } else { None };
            if blocked {
                sched.block_current_native_poll(None, deadline.map_or(u64::MAX, |end| end - now));
            }
            blocked
        };
        (ready, blocked)
    };

    if !ready.is_empty() {
        let mut wire = alloc::vec![0u8; ready.len() * event_size];
        for (i, ev) in ready.iter().enumerate() {
            let base = i * event_size;
            wire[base..base + 4].copy_from_slice(&ev.events.to_ne_bytes());
            let offset = base + if linux { 4 } else { 8 };
            wire[offset..offset + 8].copy_from_slice(&ev.data);
        }
        if crate::memory::user::copy_to_current(events_ptr, &wire).is_err() {
            return epoll_errno(linux, 14);
        }
        return ready.len() as u64;
    }

    if blocked {
        if !linux || timeout_ms < 0 {
            frame.rcx = frame.rcx.saturating_sub(2);
        }
        crate::sched::request_reschedule_after_sysret();
        if !linux || timeout_ms < 0 {
            return frame.rax;
        }
    }

    0
}

fn epoll_error(linux: bool, error: crate::process::epoll::EpollError) -> u64 {
    if linux {
        linux_errno(error.to_linux_errno())
    } else {
        error.to_native_result()
    }
}

fn epoll_errno(linux: bool, errno: u64) -> u64 {
    if linux {
        linux_errno(errno)
    } else {
        match errno {
            9 => ERR_EBADF,
            14 => ERR_EIO,
            22 => ERR_EINVAL,
            _ => u64::MAX,
        }
    }
}

/// Linux `pipe2(pipefd, flags)`.
/// `rdi` = int[2]*, `rsi` = flags (`O_CLOEXEC` / `O_NONBLOCK`).
fn sys_linux_pipe2(frame: &mut SyscallFrame) -> u64 {
    const O_CLOEXEC: u32 = 0x0008_0000;
    const O_NONBLOCK: u32 = 0x0000_0800;
    let flags = frame.rsi as u32;
    if flags & !(O_CLOEXEC | O_NONBLOCK) != 0 {
        return linux_errno(22);
    }
    if crate::memory::user::validate_current_write(frame.rdi, 8).is_err() {
        return linux_errno(14);
    }

    let mut sched = crate::sched::SCHEDULER.lock();
    let mut pmm = crate::PMM.lock();

    match crate::process::pipe::create_pipe(&mut pmm, &mut sched) {
        Ok((read_fd, write_fd)) => {
            if flags & O_CLOEXEC != 0 {
                // Apply CLOEXEC on both ends if the open path did not.
                for fd in [read_fd, write_fd] {
                    if let Some(entry) = sched.current_shared_process_mut().fd_table.get_mut(fd) {
                        entry.flags |= O_CLOEXEC;
                    }
                }
            }
            if flags & O_NONBLOCK != 0 {
                for fd in [read_fd, write_fd] {
                    let table = &sched.current_shared_process().fd_table;
                    let status = table.status_flags(fd).unwrap_or(0);
                    let _ = table.set_status_flags(fd, status | O_NONBLOCK);
                }
            }
            let mut output = [0u8; 8];
            output[..4].copy_from_slice(&read_fd.to_ne_bytes());
            output[4..].copy_from_slice(&write_fd.to_ne_bytes());
            let process = sched.current_process();
            let hhdm = VirtAddr::new(crate::HHDM_REQ.response().expect("no hhdm").offset);
            if crate::memory::user::copy_to_process_bytes(process, hhdm, frame.rdi, &output)
                .is_err()
            {
                abandon_process_fds(&mut sched, [read_fd, write_fd]);
                return linux_errno(14);
            }
            0
        }
        Err(_) => linux_errno(24), // EMFILE
    }
}

// AF_UNIX stream constants shared by `socket`, `bind`, `listen`, `connect`,
// `accept*`, and `socketpair`.
const AF_UNIX: i32 = 1;
const SOCK_STREAM_TYPE: u32 = 1;
const SOCK_NONBLOCK: u32 = 0x0000_0800;
const SOCK_CLOEXEC: u32 = 0x0008_0000;
const SOCKADDR_UN_MAX: usize = 110;

/// Bounded trace for the AF_UNIX stream lifecycle, active only under the
/// existing `yazi-phase1` instrumentation.
fn unix_trace_budget() -> bool {
    use core::sync::atomic::{AtomicUsize, Ordering};
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    option_env!("SUNLIGHT_INJECT_PHASE") == Some("yazi-phase1")
        && COUNT.fetch_add(1, Ordering::Relaxed) < 64
}

/// Read a Linux `sockaddr_un` from user memory and return its pathname bytes.
/// Abstract-namespace addresses (leading NUL) are rejected as unsupported.
fn read_unix_sockaddr(ptr: u64, len: u64) -> Result<alloc::vec::Vec<u8>, u64> {
    let len = len as usize;
    if ptr == 0 || len < 2 || len > SOCKADDR_UN_MAX {
        return Err(sunlight_compat_linux::abi::EINVAL as u64);
    }
    let mut wire = [0u8; SOCKADDR_UN_MAX];
    if crate::memory::user::copy_from_current(ptr, &mut wire[..len]).is_err() {
        return Err(sunlight_compat_linux::abi::EFAULT as u64);
    }
    if u16::from_ne_bytes([wire[0], wire[1]]) != AF_UNIX as u16 {
        return Err(sunlight_compat_linux::abi::EAFNOSUPPORT as u64);
    }
    let raw = &wire[2..len];
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    if end == 0 {
        // Unnamed or abstract address: autobind is not implemented.
        return Err(sunlight_compat_linux::abi::EINVAL as u64);
    }
    Ok(raw[..end].to_vec())
}

/// Write a Linux `sockaddr_un` and its length back to user memory. A null
/// `addr` or `addrlen` is a no-op, matching Linux.
fn write_unix_sockaddr(ptr: u64, len_ptr: u64, path: Option<&[u8]>) -> Result<(), u64> {
    if ptr == 0 || len_ptr == 0 {
        return Ok(());
    }
    let mut len_wire = [0u8; 4];
    if crate::memory::user::copy_from_current(len_ptr, &mut len_wire).is_err() {
        return Err(sunlight_compat_linux::abi::EFAULT as u64);
    }
    let given = u32::from_ne_bytes(len_wire) as usize;

    let mut wire = [0u8; SOCKADDR_UN_MAX];
    wire[0..2].copy_from_slice(&(AF_UNIX as u16).to_ne_bytes());
    let mut actual = 2usize;
    if let Some(path) = path {
        let n = path.len().min(SOCKADDR_UN_MAX - 3);
        wire[2..2 + n].copy_from_slice(&path[..n]);
        actual = 2 + n + 1; // NUL terminator
    }

    let to_write = given.min(actual);
    if to_write != 0 {
        if crate::memory::user::validate_current_write(ptr, to_write).is_err() {
            return Err(sunlight_compat_linux::abi::EFAULT as u64);
        }
        if crate::memory::user::copy_to_current(ptr, &wire[..to_write]).is_err() {
            return Err(sunlight_compat_linux::abi::EFAULT as u64);
        }
    }
    if crate::memory::user::copy_to_current(len_ptr, &(actual as u32).to_ne_bytes()).is_err() {
        return Err(sunlight_compat_linux::abi::EFAULT as u64);
    }
    Ok(())
}

fn linux_socket_flags(socket_type: u32) -> Result<u32, u64> {
    let flags = socket_type & !0xf;
    if flags & !(SOCK_NONBLOCK | SOCK_CLOEXEC) != 0 {
        return Err(sunlight_compat_linux::abi::EINVAL as u64);
    }
    Ok(flags)
}

/// Linux socket creation for local streams and route discovery.
fn sys_linux_socket(frame: &mut SyscallFrame) -> u64 {
    use crate::process::fd_table::{CapRights, FileHandle};

    let domain = frame.rdi as i32;
    let socket_type = frame.rsi as u32;
    let protocol = frame.rdx as i32;
    let base_type = socket_type & 0xf;

    if protocol != 0 {
        return linux_errno(sunlight_compat_linux::abi::EPROTONOSUPPORT as u64);
    }
    if domain == 16 { // AF_NETLINK, NETLINK_ROUTE (protocol zero)
        return crate::process::route_netlink::socket(socket_type);
    }
    if domain != AF_UNIX {
        return linux_errno(sunlight_compat_linux::abi::EAFNOSUPPORT as u64);
    }
    if base_type != SOCK_STREAM_TYPE {
        return linux_errno(sunlight_compat_linux::abi::ESOCKTNOSUPPORT as u64);
    }
    let flags = match linux_socket_flags(socket_type) {
        Ok(flags) => flags,
        Err(errno) => return linux_errno(errno),
    };

    let index = crate::process::unix_socket::create();
    let rights =
        CapRights::new(CapRights::READ | CapRights::WRITE | CapRights::CONNECT | CapRights::ACCEPT);
    let mut sched = crate::sched::SCHEDULER.lock();
    match sched.current_shared_process_mut().fd_table.open(
        FileHandle::unix_socket(index),
        rights,
        flags | 2,
    ) {
        Ok(fd) => {
            if unix_trace_budget() {
                crate::serial_println!(
                    "[HELIOS-UNIX] socket fd={} idx={} type={:#x}",
                    fd,
                    index,
                    socket_type
                );
            }
            fd as u64
        }
        Err(_) => {
            crate::process::unix_socket::release(index);
            linux_errno(sunlight_compat_linux::abi::EMFILE as u64)
        }
    }
}

fn sys_native_unix_listen(frame: &SyscallFrame) -> u64 {
    use crate::process::{fd_table::{CapRights, FileHandle}, unix_socket};
    use sunlight_compat_linux::abi;

    if frame.rsi > 107 || frame.rdx > u32::MAX as u64 {
        return linux_errno(abi::EINVAL as u64);
    }
    let mut path = [0; 107];
    let name = &mut path[..frame.rsi as usize];
    if crate::memory::user::copy_from_current(frame.rdi, name).is_err() {
        return linux_errno(abi::EFAULT as u64);
    }
    let mut sched = crate::sched::SCHEDULER.lock();
    let caller = sched.current_shared_process();
    let (uid, session) = if name.starts_with(b"/run/user/") {
        let Some(reference) = caller.account_membership else { return linux_errno(abi::EACCES as u64); };
        if caller.service_identity != ::sunlight_ipc::service_identity::WAYLAND ||
            !crate::capability::CAP_BROKER.lock().session_allocation_live(reference, crate::timekeeping::global_ticks()) {
            return linux_errno(abi::EACCES as u64);
        }
        (caller.uid, Some(reference))
    } else if caller.uid == 0 {
        (frame.rdx as u32, None)
    } else { return linux_errno(abi::EACCES as u64); };
    let index = match unix_socket::register_native(name.to_vec(), uid, session) {
        Ok(index) => index,
        Err(errno) => return linux_errno(errno as u64),
    };
    match sched.current_shared_process_mut().fd_table.open(
        FileHandle::unix_socket(index),
        CapRights::new(CapRights::ACCEPT),
        SOCK_NONBLOCK | SOCK_CLOEXEC | 2,
    ) {
        Ok(fd) => fd as u64,
        Err(_) => {
            unix_socket::release(index);
            linux_errno(abi::EMFILE as u64)
        }
    }
}

// The authenticated ring-3 compositor uses the existing anonymous file
// mechanism to back protocol keymaps sent to its session clients.
fn current_is_wayland() -> bool {
    let sched = crate::sched::SCHEDULER.lock();
    let process = sched.current_process();
    process.service_identity == ::sunlight_ipc::service_identity::WAYLAND
        && !process.is_exiting()
        && process.account_membership.is_some_and(|reference| {
            crate::capability::CAP_BROKER
                .lock()
                .session_allocation_live(reference, crate::timekeeping::global_ticks())
        })
}

fn sys_linux_memfd_create(frame: &SyscallFrame) -> u64 {
    use sunlight_compat_linux::abi;
    const MFD_CLOEXEC: u64 = 1;
    const MFD_ALLOW_SEALING: u64 = 2;
    if frame.rsi & !(MFD_CLOEXEC | MFD_ALLOW_SEALING) != 0 {
        return linux_errno(abi::EINVAL as u64);
    }
    use crate::memory::user::UserMemoryError;
    if let Err(error) = read_user_cstr(frame.rdi, 250) {
        return linux_errno(match error {
            UserMemoryError::StringTooLong => abi::EINVAL,
            UserMemoryError::AllocationFailed => abi::ENOMEM,
            _ => abi::EFAULT,
        } as u64);
    }
    let flags = 2 | if frame.rsi & MFD_CLOEXEC != 0 { 0x80000 } else { 0 };
    let mut sched = crate::sched::SCHEDULER.lock();
    crate::process::fd_table::drain_memfd_frames(&mut crate::PMM.lock());
    match sched.current_shared_process_mut().fd_table.open_memfd(flags, frame.rsi & MFD_ALLOW_SEALING != 0) {
        Ok(fd) => fd as u64,
        Err(error) => linux_errno(error as u64),
    }
}

fn sys_linux_ftruncate_memfd(frame: &SyscallFrame) -> u64 {
    use sunlight_compat_linux::abi;
    let sched = crate::sched::SCHEDULER.lock();
    let Some(descriptor) = sched.current_shared_process().fd_table.get(frame.rdi as i32) else {
        return linux_errno(abi::EBADF as u64);
    };
    let hhdm = VirtAddr::new(crate::HHDM_REQ.response().unwrap().offset);
    let mut pmm = crate::PMM.lock();
    crate::process::fd_table::drain_memfd_frames(&mut pmm);
    match descriptor.size_memfd(frame.rsi, &mut pmm, hhdm) {
        Ok(()) => 0,
        Err(error) => linux_errno(error as u64),
    }
}

fn sys_linux_sendmsg(frame: &mut SyscallFrame) -> u64 {
    use crate::process::{fd_table::CapRights, pipe};
    use sunlight_compat_linux::abi;

    let unsupported = linux_errno(abi::EOPNOTSUPP as u64);
    if frame.rdx as u32 & !(0x40 | 0x4000) != 0 {
        return unsupported;
    }
    let mut header = [0; 56];
    if let Err(error) = copy_from_user(frame.rsi, &mut header) {
        return error;
    }
    let field = |offset| u64::from_le_bytes(header[offset..offset + 8].try_into().unwrap());
    if field(0) != 0 || u32::from_le_bytes(header[8..12].try_into().unwrap()) != 0
        || !(1..=2).contains(&field(24))
    {
        return unsupported;
    }
    // A wrapped userspace ring supplies two vectors. A stream send may
    // consume just the first nonempty vector. The caller retries the suffix,
    // and SCM_RIGHTS travels only with the first successfully sent byte.
    let mut iov = [0; 16];
    if let Err(error) = copy_from_user(field(16), &mut iov) {
        return error;
    }
    if field(24) == 2 && iov[8..] == [0; 8] {
        let Some(second) = field(16).checked_add(16) else {
            return linux_errno(abi::EFAULT as u64);
        };
        if let Err(error) = copy_from_user(second, &mut iov) {
            return error;
        }
    }
    let control = field(32);
    let control_len = field(40);
    if control_len == 0 {
        {
            let sched = crate::sched::SCHEDULER.lock();
            let Some(stream) = sched.current_shared_process().fd_table.get(frame.rdi as i32) else {
                return linux_errno(abi::EBADF as u64);
            };
            let handle = stream.handle;
            if !handle.is_socket()
                || handle.socket_endpoint() != 0
                || pipe::rights_stream(handle.socket_index(), handle.socket_endpoint(), true).is_none()
            {
                return unsupported;
            }
            if !stream.rights.contains(CapRights::new(CapRights::WRITE)) {
                return linux_errno(abi::EACCES as u64);
            }
        }
        let (message, flags) = (frame.rsi, frame.rdx);
        frame.rsi = u64::from_le_bytes(iov[..8].try_into().unwrap());
        frame.rdx = u64::from_le_bytes(iov[8..].try_into().unwrap());
        let result = sys_write_with_nonblocking(frame, flags & MSG_DONTWAIT != 0);
        (frame.rsi, frame.rdx) = (message, flags);
        return result;
    }
    if control_len > 24 {
        return unsupported;
    }
    if (control_len != 20 && control_len != 24) || control % 8 != 0 {
        return linux_errno(abi::EINVAL as u64);
    }
    let mut ancillary = [0; 24];
    if let Err(error) = copy_from_user(control, &mut ancillary[..control_len as usize]) {
        return error;
    }
    if u64::from_le_bytes(ancillary[..8].try_into().unwrap()) != 20 {
        return linux_errno(abi::EINVAL as u64);
    }
    if ancillary[8..16] != [1, 0, 0, 0, 1, 0, 0, 0] {
        return unsupported;
    }
    let fd = i32::from_le_bytes(ancillary[16..20].try_into().unwrap());
    let length = u64::from_le_bytes(iov[8..].try_into().unwrap());
    if length == 0 {
        return 0;
    }
    let staged = length.min(pipe::PIPE_BUFFER_SIZE as u64) as usize;
    let mut payload = alloc::vec::Vec::new();
    if payload.try_reserve_exact(staged).is_err() {
        return linux_errno(abi::ENOMEM as u64);
    }
    payload.resize(staged, 0);
    let payload = payload.as_mut_slice();
    if let Err(error) = copy_from_user(u64::from_le_bytes(iov[..8].try_into().unwrap()), payload) {
        return error;
    }
    let mut sched = crate::sched::SCHEDULER.lock();
    let process = sched.current_shared_process();
    let Some(stream) = process.fd_table.get(frame.rdi as i32) else {
        return linux_errno(abi::EBADF as u64);
    };
    let handle = stream.handle;
    if !handle.is_socket() || handle.socket_endpoint() != 0 {
        return unsupported;
    }
    if !stream.rights.contains(CapRights::new(CapRights::WRITE)) {
        return linux_errno(abi::EACCES as u64);
    }
    let Some(ring) = pipe::rights_stream(handle.socket_index(), handle.socket_endpoint(), true) else {
        return unsupported;
    };
    let right = match process.fd_table.retain_shared_page(fd) {
        Ok(right) => right,
        Err(error) => return linux_errno(error as u64),
    };
    let sent = match pipe::send_right(ring, handle.socket_index(), payload, right) {
        Ok(sent) => sent,
        Err(error) => return linux_errno(error as u64),
    };
    crate::process::epoll::refresh_after_io(handle, process);
    sched.wake_linux_pipe(ring);
    sent as u64
}

fn sys_linux_recvmsg(frame: &mut SyscallFrame) -> u64 {
    use crate::process::{fd_table::CapRights, pipe};
    use sunlight_compat_linux::abi;

    const MSG_CMSG_CLOEXEC: u64 = 0x40000000;
    let unsupported = linux_errno(abi::EOPNOTSUPP as u64);
    let flags = frame.rdx;
    if flags & !(MSG_DONTWAIT | MSG_CMSG_CLOEXEC) != 0 {
        return unsupported;
    }
    let message = frame.rsi;
    let mut header = [0; 56];
    if let Err(error) = copy_from_user(message, &mut header) {
        return error;
    }
    let field = |offset| u64::from_le_bytes(header[offset..offset + 8].try_into().unwrap());
    if field(0) != 0 || !(1..=2).contains(&field(24)) {
        return unsupported;
    }
    let mut iov = [0; 16];
    if let Err(error) = copy_from_user(field(16), &mut iov) {
        return error;
    }
    if field(24) == 2 && iov[8..] == [0; 8] {
        let Some(second) = field(16).checked_add(16) else {
            return linux_errno(abi::EFAULT as u64);
        };
        if let Err(error) = copy_from_user(second, &mut iov) {
            return error;
        }
    }
    {
        let sched = crate::sched::SCHEDULER.lock();
        let Some(stream) = sched.current_shared_process().fd_table.get(frame.rdi as i32) else {
            return linux_errno(abi::EBADF as u64);
        };
        let handle = stream.handle;
        if !handle.is_socket()
            || handle.socket_endpoint() != 0
            || pipe::rights_stream(handle.socket_index(), handle.socket_endpoint(), false).is_none()
        {
            return unsupported;
        }
        if !stream.rights.contains(CapRights::new(CapRights::READ)) {
            return linux_errno(abi::EACCES as u64);
        }
    }
    let restart_ip = frame.rcx;
    frame.rsi = u64::from_le_bytes(iov[..8].try_into().unwrap());
    frame.rdx = u64::from_le_bytes(iov[8..].try_into().unwrap());
    let result = sys_read_with_nonblocking(frame, flags & MSG_DONTWAIT != 0);
    (frame.rsi, frame.rdx) = (message, flags);
    if frame.rcx == restart_ip && result == unsupported {
        return recv_linux_wayland_right(frame.rdi as i32, message, header, &iov);
    }
    if frame.rcx == restart_ip && (result as i64) >= 0 {
        header[8..12].fill(0);
        header[40..52].fill(0);
        if let Err(error) = copy_to_user(message, &header) {
            return error;
        }
    }
    result
}

// Native Wayland keymaps carry one shared descriptor on a stream byte. The
// preceding plain read stops at that byte; subsequent reads consume the rest
// of the Wayland event without receiving the descriptor a second time.
fn recv_linux_wayland_right(fd: i32, message: u64, mut header: [u8; 56], iov: &[u8; 16]) -> u64 {
    use crate::process::{fd_table::CapRights, pipe};
    use sunlight_compat_linux::abi;

    let control = u64::from_le_bytes(header[32..40].try_into().unwrap());
    let control_len = u64::from_le_bytes(header[40..48].try_into().unwrap());
    let data = u64::from_le_bytes(iov[..8].try_into().unwrap());
    let mut sched = crate::sched::SCHEDULER.lock();
    let process = sched.current_shared_process_mut();
    let Some(stream) = process.fd_table.get(fd) else {
        return linux_errno(abi::EBADF as u64);
    };
    let handle = stream.handle;
    if !handle.is_socket() || handle.socket_endpoint() != 0
        || !stream.rights.contains(CapRights::new(CapRights::READ))
    {
        return linux_errno(abi::EOPNOTSUPP as u64);
    }
    let Some(ring) = pipe::rights_stream(handle.socket_index(), 0, false) else {
        return linux_errno(abi::EOPNOTSUPP as u64);
    };
    let (received, byte) = match pipe::recv_right(ring, handle.socket_index(), &mut process.fd_table) {
        Ok(value) => value,
        Err(errno) => return linux_errno(errno as u64),
    };
    crate::process::epoll::refresh_after_io(handle, process);
    sched.wake_linux_pipe(ring);

    let hhdm = VirtAddr::new(crate::HHDM_REQ.response().unwrap().offset);
    let deliver = control != 0 && control_len >= 20;
    let copy = |address, bytes: &[u8]| {
        crate::memory::user::copy_to_process_bytes(sched.current_process(), hhdm, address, bytes)
    };
    header[8..12].fill(0);
    header[40..52].fill(0);
    let publish = (|| {
        copy(data, &[byte])?;
        if deliver {
            let mut ancillary = [0; 24];
            ancillary[..8].copy_from_slice(&20u64.to_le_bytes());
            ancillary[8..12].copy_from_slice(&1i32.to_le_bytes()); // SOL_SOCKET
            ancillary[12..16].copy_from_slice(&1i32.to_le_bytes()); // SCM_RIGHTS
            ancillary[16..20].copy_from_slice(&received.to_le_bytes());
            let used = control_len.min(ancillary.len() as u64);
            copy(control, &ancillary[..used as usize])?;
            header[40..48].copy_from_slice(&used.to_le_bytes());
        } else {
            header[48..52].copy_from_slice(&8u32.to_le_bytes()); // MSG_CTRUNC
        }
        copy(message, &header)
    })();
    if !deliver || publish.is_err() {
        let _ = sched.current_shared_process_mut().fd_table.close(received);
    }
    publish.map_or_else(|error| user_memory_failure_for(true, error), |()| 1)
}

fn sys_native_unix_recv_fd(fd: i32) -> u64 {
    use crate::process::{fd_table::CapRights, pipe};
    use sunlight_compat_linux::abi;

    let mut sched = crate::sched::SCHEDULER.lock();
    let process = sched.current_shared_process_mut();
    let Some(stream) = process.fd_table.get(fd) else {
        return linux_errno(abi::EBADF as u64);
    };
    let handle = stream.handle;
    if !handle.is_socket() || handle.socket_endpoint() != 1 {
        return linux_errno(abi::EOPNOTSUPP as u64);
    }
    if !stream.rights.contains(CapRights::new(CapRights::READ)) {
        return linux_errno(abi::EACCES as u64);
    }
    let Some(ring) = pipe::rights_stream(handle.socket_index(), handle.socket_endpoint(), false) else {
        return linux_errno(abi::EOPNOTSUPP as u64);
    };
    match pipe::recv_right(ring, handle.socket_index(), &mut process.fd_table) {
        Ok((received, byte)) => {
            crate::process::epoll::refresh_after_io(handle, process);
            sched.wake_linux_pipe(ring);
            ((byte as u64) << 32) | received as u64
        }
        Err(error) => linux_errno(error as u64),
    }
}

/// Send one shared-page descriptor with a bounded payload on an accepted
/// native stream. The descriptor is attached to the first payload byte, which
/// matches the existing `NativeUnixRecvFd` consumption contract and the Linux
/// `SCM_RIGHTS` batching used by libwayland clients.
fn sys_native_unix_send_fd(frame: &mut SyscallFrame) -> u64 {
    use crate::process::{fd_table::CapRights, pipe};
    use sunlight_compat_linux::abi;

    if !current_is_wayland() {
        return linux_errno(abi::EACCES as u64);
    }
    let stream_fd = frame.rdi as i32;
    let send_fd = frame.rsi as i32;
    let length = frame.r10 as usize;
    if length == 0 || length > pipe::PIPE_BUFFER_SIZE {
        return linux_errno(abi::EINVAL as u64);
    }
    let mut payload = alloc::vec::Vec::new();
    if payload.try_reserve_exact(length).is_err() {
        return linux_errno(abi::ENOMEM as u64);
    }
    payload.resize(length, 0);
    if let Err(error) = copy_from_user(frame.rdx, payload.as_mut_slice()) {
        return error;
    }
    let mut sched = crate::sched::SCHEDULER.lock();
    let process = sched.current_shared_process();
    let Some(stream) = process.fd_table.get(stream_fd) else {
        return linux_errno(abi::EBADF as u64);
    };
    let handle = stream.handle;
    if !handle.is_socket() || handle.socket_endpoint() != 1 {
        return linux_errno(abi::EOPNOTSUPP as u64);
    }
    if !stream.rights.contains(CapRights::new(CapRights::WRITE)) {
        return linux_errno(abi::EACCES as u64);
    }
    let Some(ring) = pipe::rights_stream(handle.socket_index(), handle.socket_endpoint(), true) else {
        return linux_errno(abi::EOPNOTSUPP as u64);
    };
    let right = match process.fd_table.retain_shared_page(send_fd) {
        Ok(right) => right,
        Err(error) => return linux_errno(error as u64),
    };
    let sent = match pipe::send_right(ring, handle.socket_index(), &payload, right) {
        Ok(sent) => sent,
        Err(error) => return linux_errno(error as u64),
    };
    crate::process::epoll::refresh_after_io(handle, process);
    sched.wake_linux_pipe(ring);
    sent as u64
}

fn sys_native_unix_accept(fd: i32) -> u64 {
    use crate::process::{fd_table::{CapRights, FileHandle}, unix_socket};
    use sunlight_compat_linux::abi;

    let mut sched = crate::sched::SCHEDULER.lock();
    let Some(entry) = sched.current_shared_process().fd_table.get(fd) else {
        return linux_errno(abi::EBADF as u64);
    };
    let handle = entry.handle;
    if !handle.is_unix_socket() || !unix_socket::is_native_listener(handle.unix_socket_index()) {
        return linux_errno(abi::EINVAL as u64);
    }
    if !entry.rights.contains(CapRights::new(CapRights::ACCEPT)) {
        return linux_errno(abi::EACCES as u64);
    }
    let Some(pair) = unix_socket::dequeue(handle.unix_socket_index()) else {
        return linux_errno(abi::EAGAIN as u64);
    };
    crate::process::epoll::refresh_after_io(handle, sched.current_shared_process());
    match sched.current_shared_process_mut().fd_table.open(
        FileHandle::socket(pair, 1),
        CapRights::new(CapRights::READ | CapRights::WRITE),
        SOCK_CLOEXEC | 2,
    ) {
        Ok(fd) => fd as u64,
        Err(_) => {
            crate::process::pipe::socket_close(pair, 1);
            linux_errno(abi::EMFILE as u64)
        }
    }
}

fn sys_linux_bind(frame: &mut SyscallFrame) -> u64 {
    let fd = frame.rdi as i32;
    let path = match read_unix_sockaddr(frame.rsi, frame.rdx) {
        Ok(path) => path,
        Err(errno) => return linux_errno(errno),
    };
    let index = {
        let sched = crate::sched::SCHEDULER.lock();
        match sched.current_shared_process().fd_table.get(fd) {
            Some(entry) if entry.handle.is_unix_socket() => entry.handle.unix_socket_index(),
            Some(_) => return linux_errno(sunlight_compat_linux::abi::EINVAL as u64),
            None => return linux_errno(sunlight_compat_linux::abi::EBADF as u64),
        }
    };
    match crate::process::unix_socket::bind(index, path) {
        Ok(()) => {
            if unix_trace_budget() {
                crate::serial_println!("[HELIOS-UNIX] bind fd={} idx={}", fd, index);
            }
            0
        }
        Err(errno) => linux_errno(errno as u64),
    }
}

fn sys_linux_listen(frame: &mut SyscallFrame) -> u64 {
    let fd = frame.rdi as i32;
    let backlog = frame.rsi as i32;
    let index = {
        let sched = crate::sched::SCHEDULER.lock();
        match sched.current_shared_process().fd_table.get(fd) {
            Some(entry) if entry.handle.is_unix_socket() => entry.handle.unix_socket_index(),
            Some(_) => return linux_errno(sunlight_compat_linux::abi::EINVAL as u64),
            None => return linux_errno(sunlight_compat_linux::abi::EBADF as u64),
        }
    };
    match crate::process::unix_socket::listen(index, backlog) {
        Ok(()) => {
            if unix_trace_budget() {
                crate::serial_println!(
                    "[HELIOS-UNIX] listen fd={} idx={} backlog={}",
                    fd,
                    index,
                    backlog
                );
            }
            0
        }
        Err(errno) => linux_errno(errno as u64),
    }
}

fn sys_linux_connect(frame: &mut SyscallFrame) -> u64 {
    use crate::process::fd_table::{CapRights, FileHandle};

    let fd = frame.rdi as i32;
    let path = match read_unix_sockaddr(frame.rsi, frame.rdx) {
        Ok(path) => path,
        Err(errno) => return linux_errno(errno),
    };

    let mut sched = crate::sched::SCHEDULER.lock();
    let handle = match sched.current_shared_process().fd_table.get(fd) {
        Some(entry) => entry.handle,
        None => return linux_errno(sunlight_compat_linux::abi::EBADF as u64),
    };
    if !handle.is_unix_socket() {
        // Already-connected or non-Unix descriptors are not connectable here.
        return linux_errno(if handle.is_socket() {
            sunlight_compat_linux::abi::EISCONN as u64
        } else {
            sunlight_compat_linux::abi::ENOTSOCK as u64
        });
    }
    let index = handle.unix_socket_index();
    // Linux `connect(2)` on a socket in LISTEN state fails with EINVAL and
    // leaves the listener, its pathname and its pending queue untouched.
    // Reject before any endpoint allocation or destructive handle swap.
    if crate::process::unix_socket::is_listening(index) {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }
    let caller = sched.current_shared_process();
    let session = caller.account_membership.filter(|reference| path.starts_with(b"/run/user/") &&
        crate::capability::CAP_BROKER.lock().session_allocation_live(*reference, crate::timekeeping::global_ticks()));
    let (listener, pair) = match crate::process::unix_socket::connect(
        &path, caller.uid, session,
    ) {
        Ok(connection) => connection,
        Err(errno) => return linux_errno(errno as u64),
    };

    let rights =
        CapRights::new(CapRights::READ | CapRights::WRITE | CapRights::CONNECT | CapRights::ACCEPT);
    if sched
        .current_shared_process_mut()
        .fd_table
        .replace_handle(fd, FileHandle::socket(pair, 0), rights)
        .is_err()
    {
        if crate::process::unix_socket::withdraw(listener, pair) {
            crate::process::pipe::socket_close(pair, 1);
        }
        crate::process::pipe::socket_close(pair, 0);
        crate::process::unix_socket::release(index);
        return linux_errno(sunlight_compat_linux::abi::EBADF as u64);
    }
    sched.wake_linux_unix_socket(listener);
    if unix_trace_budget() {
        crate::serial_println!(
            "[HELIOS-UNIX] connect fd={} listener={} pair={}",
            fd,
            listener,
            pair
        );
    }
    0
}

fn sys_linux_accept(frame: &mut SyscallFrame, flags: u32) -> u64 {
    use crate::process::fd_table::{CapRights, FileHandle};

    let fd = frame.rdi as i32;
    let addr_ptr = frame.rsi;
    let len_ptr = frame.rdx;
    if flags & !(SOCK_NONBLOCK | SOCK_CLOEXEC) != 0 {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }
    let flags = flags & (SOCK_NONBLOCK | SOCK_CLOEXEC);

    let (index, listener_handle) = {
        let sched = crate::sched::SCHEDULER.lock();
        match sched.current_shared_process().fd_table.get(fd) {
            Some(entry) if entry.handle.is_unix_socket() => {
                (entry.handle.unix_socket_index(), entry.handle)
            }
            Some(_) => return linux_errno(sunlight_compat_linux::abi::EINVAL as u64),
            None => return linux_errno(sunlight_compat_linux::abi::EBADF as u64),
        }
    };
    if !crate::process::unix_socket::is_listening(index) {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }
    let Some(pair) = crate::process::unix_socket::dequeue(index) else {
        return linux_errno(sunlight_compat_linux::abi::EAGAIN as u64);
    };

    // Accepted clients in this compatibility layer are unnamed.
    if let Err(errno) = write_unix_sockaddr(addr_ptr, len_ptr, None) {
        crate::process::pipe::socket_close(pair, 1);
        return linux_errno(errno);
    }

    let rights =
        CapRights::new(CapRights::READ | CapRights::WRITE | CapRights::CONNECT | CapRights::ACCEPT);
    let mut sched = crate::sched::SCHEDULER.lock();
    // Draining the accept queue may clear an edge-triggered readiness edge;
    // refresh so the next queued connection is reported.
    crate::process::epoll::refresh_after_io(listener_handle, sched.current_shared_process());
    let new_fd = match sched.current_shared_process_mut().fd_table.open(
        FileHandle::socket(pair, 1),
        rights,
        flags | 2,
    ) {
        Ok(fd) => fd,
        Err(_) => {
            crate::process::pipe::socket_close(pair, 1);
            return linux_errno(sunlight_compat_linux::abi::EMFILE as u64);
        }
    };
    if unix_trace_budget() {
        crate::serial_println!("[HELIOS-UNIX] accept listener={} fd={}", fd, new_fd);
    }
    new_fd as u64
}

fn sys_linux_getsockname(frame: &mut SyscallFrame, peer: bool) -> u64 {
    let fd = frame.rdi as i32;
    let addr_ptr = frame.rsi;
    let len_ptr = frame.rdx;
    let path = {
        let sched = crate::sched::SCHEDULER.lock();
        match sched.current_shared_process().fd_table.get(fd) {
            Some(entry) if entry.handle.is_unix_socket() => {
                if peer {
                    None
                } else {
                    crate::process::unix_socket::path(entry.handle.unix_socket_index())
                }
            }
            Some(entry) if entry.handle.is_socket() => None,
            Some(_) => return linux_errno(sunlight_compat_linux::abi::ENOTSOCK as u64),
            None => return linux_errno(sunlight_compat_linux::abi::EBADF as u64),
        }
    };
    match write_unix_sockaddr(addr_ptr, len_ptr, path.as_deref()) {
        Ok(()) => 0,
        Err(errno) => linux_errno(errno),
    }
}

fn sys_linux_shutdown(frame: &mut SyscallFrame) -> u64 {
    const SHUT_RD: u64 = 0;
    const SHUT_WR: u64 = 1;
    const SHUT_RDWR: u64 = 2;

    let fd = frame.rdi as i32;
    let how = frame.rsi;
    if how > SHUT_RDWR {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }
    let handle = {
        let sched = crate::sched::SCHEDULER.lock();
        match sched.current_shared_process().fd_table.get(fd) {
            Some(entry) => entry.handle,
            None => return linux_errno(sunlight_compat_linux::abi::EBADF as u64),
        }
    };
    if !handle.is_socket() {
        return linux_errno(sunlight_compat_linux::abi::ENOTCONN as u64);
    }
    let Some((read, write)) =
        crate::process::pipe::socket_stream(handle.socket_index(), handle.socket_endpoint())
    else {
        return linux_errno(sunlight_compat_linux::abi::ENOTCONN as u64);
    };
    if how == SHUT_RD || how == SHUT_RDWR {
        crate::process::pipe::pipe_close_end(read, false);
    }
    if how == SHUT_WR || how == SHUT_RDWR {
        crate::process::pipe::pipe_close_end(write, true);
    }
    0
}

/// Linux `socketpair(AF_UNIX, SOCK_STREAM | flags, 0, sv)` compatibility.
///
/// Use two pipe rings for the full-duplex Unix stream pair. Socket identity
/// remains distinct from pipe identity for recvfrom/ENOTSOCK validation.
fn sys_linux_socketpair(frame: &mut SyscallFrame) -> u64 {
    create_socketpair_impl(frame, true)
}

fn sys_native_socketpair(frame: &mut SyscallFrame) -> u64 {
    create_socketpair_impl(frame, false)
}

fn create_socketpair_impl(frame: &mut SyscallFrame, linux: bool) -> u64 {
    const SOCK_STREAM: u32 = SOCK_STREAM_TYPE;

    let domain = frame.rdi as i32;
    let socket_type = frame.rsi as u32;
    let protocol = frame.rdx as i32;
    let pair_ptr = frame.r10;
    let base_type = socket_type & 0xf;
    let flags = socket_type & !0xf;

    if domain != AF_UNIX || base_type != SOCK_STREAM || protocol != 0 {
        return if linux {
            linux_errno(97) // EAFNOSUPPORT
        } else {
            ERR_EINVAL
        };
    }
    if flags & !(SOCK_NONBLOCK | SOCK_CLOEXEC) != 0 {
        return if linux { linux_errno(22) } else { ERR_EINVAL };
    }
    if crate::memory::user::validate_current_write(pair_ptr, 8).is_err() {
        return if linux { linux_errno(14) } else { ERR_EIO };
    }

    let mut sched = crate::sched::SCHEDULER.lock();
    match crate::process::pipe::create_socketpair(&mut sched, flags & SOCK_NONBLOCK) {
        Ok((read_fd, write_fd)) => {
            if flags & SOCK_CLOEXEC != 0 {
                for fd in [read_fd, write_fd] {
                    if let Some(entry) = sched.current_shared_process_mut().fd_table.get_mut(fd) {
                        entry.flags |= SOCK_CLOEXEC;
                    }
                }
            }

            let mut output = [0u8; 8];
            output[..4].copy_from_slice(&read_fd.to_ne_bytes());
            output[4..].copy_from_slice(&write_fd.to_ne_bytes());
            let process = sched.current_process();
            let hhdm = VirtAddr::new(crate::HHDM_REQ.response().expect("no hhdm").offset);
            if crate::memory::user::copy_to_process_bytes(process, hhdm, pair_ptr, &output).is_err()
            {
                abandon_process_fds(&mut sched, [read_fd, write_fd]);
                return if linux { linux_errno(14) } else { ERR_EIO };
            }
            0
        }
        Err(_) => {
            if linux {
                linux_errno(24) // EMFILE
            } else {
                u64::MAX
            }
        }
    }
}

/// Native terminal identity/configuration boundary. No userspace pointer is
/// dereferenced: the broker has no native attribute protocol yet. In particular
/// Linux per-process termios is not authoritative for these terminal objects.
fn sys_native_terminal(frame: &mut SyscallFrame) -> u64 {
    let sched = crate::sched::SCHEDULER.lock();
    if sched.current_process().is_linux_compat() {
        return linux_errno(38);
    }
    let Some(entry) = sched
        .current_shared_process()
        .fd_table
        .get(frame.rdi as i32)
    else {
        return linux_errno(9);
    };
    if !entry.handle.is_tty_stdin() && !entry.handle.is_tty_stdout() {
        return linux_errno(25);
    }
    match frame.rsi {
        0 => 0,                   // Identity only: does not claim configurable termios support.
        1..=6 => linux_errno(95), // EOPNOTSUPP, no attribute/queue/break bridge.
        _ => linux_errno(22),
    }
}

/// Native socket creation (175), fd or negative errno; no Linux ABI dispatch.
fn sys_native_socket(frame: &mut SyscallFrame) -> u64 {
    use crate::process::fd_table::{CapRights, FileHandle};
    if crate::sched::SCHEDULER
        .lock()
        .current_process()
        .is_linux_compat()
    {
        return linux_errno(38);
    }
    if frame.rdi as i32 != 2 {
        return linux_errno(97); // EAFNOSUPPORT
    }
    let kind = frame.rsi as u32;
    if kind & 0xf != 1 {
        return linux_errno(94); // ESOCKTNOSUPPORT
    }
    if kind & !(0xf | 0x800 | 0x80000) != 0 {
        return linux_errno(22);
    }
    if !matches!(frame.rdx as i32, 0 | 6) {
        return linux_errno(93); // EPROTONOSUPPORT
    }
    let Some(index) = crate::process::inet_socket::create() else {
        return linux_errno(105); // ENOBUFS
    };
    let result = crate::sched::SCHEDULER
        .lock()
        .current_shared_process_mut()
        .fd_table
        .open(
            FileHandle::inet_socket(index),
            CapRights::new(CapRights::READ | CapRights::WRITE),
            (kind & !0xf) | 2,
        );
    match result {
        Ok(fd) => fd as u64,
        Err(_) => {
            crate::process::inet_socket::release(index);
            linux_errno(24) // EMFILE
        }
    }
}

fn sys_native_send(frame: &mut SyscallFrame) -> u64 {
    let fd = frame.rdi as i32;
    let handle = {
        let sched = crate::sched::SCHEDULER.lock();
        match sched.current_shared_process().fd_table.get(fd) {
            Some(entry) if entry.handle.is_socket() || entry.handle.is_inet_socket() => {
                entry.handle
            }
            Some(_) => return ERR_EBADF,
            None => return ERR_EBADF,
        }
    };
    if frame.r10 & !(MSG_OOB | MSG_DONTWAIT) != 0 {
        return ERR_EINVAL;
    }
    if handle.is_inet_socket() {
        return ERR_ENOTCONN;
    }
    if frame.r10 & MSG_OOB != 0 {
        socket_send_oob(frame, handle, false)
    } else {
        sys_write_with_nonblocking(frame, frame.r10 & MSG_DONTWAIT != 0)
    }
}

fn sys_native_recv(frame: &mut SyscallFrame) -> u64 {
    let fd = frame.rdi as i32;
    let handle = {
        let sched = crate::sched::SCHEDULER.lock();
        match sched.current_shared_process().fd_table.get(fd) {
            Some(entry) if entry.handle.is_socket() || entry.handle.is_inet_socket() => {
                entry.handle
            }
            Some(_) => return ERR_EBADF,
            None => return ERR_EBADF,
        }
    };
    if frame.r10 & !(MSG_OOB | MSG_DONTWAIT) != 0 {
        return ERR_EINVAL;
    }
    if handle.is_inet_socket() {
        return ERR_ENOTCONN;
    }
    if frame.r10 & MSG_OOB != 0 {
        socket_recv_oob(frame, handle, false)
    } else {
        sys_read_with_nonblocking(frame, frame.r10 & MSG_DONTWAIT != 0)
    }
}

fn sys_linux_renameat(frame: &mut SyscallFrame) -> u64 {
    #[cfg(feature = "vfs_c2e_candidate")]
    if let Some(result) = downloads_at_mutation(
        frame, ::sunlight_ipc::vfs_rpc::file_transport::RENAME, 0, (frame.rdi as i32, frame.rsi), Some((frame.rdx as i32, frame.r10)),
    ) {
        return result;
    }
    #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
    if namespace_mutation_routed((frame.rdi as i32, frame.rsi), Some((frame.rdx as i32, frame.r10))) {
        return service_namespace_mutation(frame, ::sunlight_ipc::vfs_rpc::file_transport::RENAME,
            0, (frame.rdi as i32, frame.rsi), Some((frame.rdx as i32, frame.r10)));
    }
    let old = match linux_resolve_at(frame.rdi as i32, frame.rsi) {
        Ok(path) => path,
        Err(error) => return error,
    };
    let new = match linux_resolve_at(frame.rdx as i32, frame.r10) {
        Ok(path) => path,
        Err(error) => return error,
    };
    #[cfg(feature = "vfs_c2e_candidate")]
    if let Some(result) = downloads_mutation(frame, ::sunlight_ipc::vfs_rpc::file_transport::RENAME,
        0, &old, Some(&new)) {
        return result;
    }
    if procfs::owns(&old) || procfs::owns(&new) {
        return linux_errno(30);
    }
    linux_errno(5)
}

fn sys_linux_unlinkat(frame: &mut SyscallFrame) -> u64 {
    let flags = frame.rdx;
    if flags != 0 {
        return linux_errno(sunlight_compat_linux::abi::ENOSYS as u64);
    }
    #[cfg(feature = "vfs_c2e_candidate")]
    if let Some(result) = downloads_at_mutation(
        frame, ::sunlight_ipc::vfs_rpc::file_transport::UNLINK, 0, (frame.rdi as i32, frame.rsi), None,
    ) {
        return result;
    }
    #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
    if namespace_mutation_routed((frame.rdi as i32, frame.rsi), None) {
        return service_namespace_mutation(frame, ::sunlight_ipc::vfs_rpc::file_transport::UNLINK,
            0, (frame.rdi as i32, frame.rsi), None);
    }
    let path = match linux_resolve_at(frame.rdi as i32, frame.rsi) {
        Ok(path) => path,
        Err(error) => return error,
    };
    #[cfg(feature = "vfs_c2e_candidate")]
    if let Some(result) = downloads_mutation(frame, ::sunlight_ipc::vfs_rpc::file_transport::UNLINK,
        0, &path, None) {
        return result;
    }
    if procfs::owns(&path) {
        return linux_errno(30);
    }
    linux_errno(5)
}

/// Linux newfstatat(2): the Rust standard library uses this for
/// `Path::exists`, so returning the native 24-byte StatPath layout is not
/// sufficient. Populate the Linux x86_64 144-byte `struct stat` directly.
fn sys_linux_newfstatat(frame: &mut SyscallFrame) -> u64 {
    let dirfd = frame.rdi as i32;
    let stat_ptr = frame.rdx;
    const AT_NO_AUTOMOUNT: u64 = 0x800;
    let flags = frame.r10 & !AT_NO_AUTOMOUNT;
    if option_env!("SUNLIGHT_HELIOS_QT11_TRACE") == Some("1") && frame.r10 == 0x1800 {
        crate::serial_println!("[QT11] newfstatat fd={} pathp={:#x} statp={:#x} flags={:#x} description={:?}",
            dirfd, frame.rsi, stat_ptr, frame.r10, service_fd(dirfd).map(|(token, authority, _)| (token, authority)));
    }

    if flags == 0x1000
        && crate::memory::user::read_value::<1>(frame.rsi).is_ok_and(|first| first == [0])
    {
        if is_null_device_fd(dirfd) {
            return linux_null_stat(stat_ptr);
        }
        #[cfg(feature = "vfs_c2e_candidate")]
        if service_fd(dirfd).is_some() {
            let (fd, buffer) = (frame.rdi, frame.rsi);
            frame.rdi = dirfd as u64;
            frame.rsi = stat_ptr;
            let result = sys_fstat(frame);
            frame.rdi = fd;
            frame.rsi = buffer;
            return result;
        }
        if let Some(result) = procfs::fstat(dirfd, stat_ptr) {
            return result;
        }
    }

    if flags & !sunlight_compat_linux::abi::AT_SYMLINK_NOFOLLOW != 0 {
        return linux_errno(sunlight_compat_linux::abi::EINVAL as u64);
    }

    #[cfg(feature = "vfs_c2e_candidate")]
    if let Some((token, authority, rights)) = service_fd(dirfd) {
        let bytes = match read_user_cstr(frame.rsi, USER_PATH_MAX) {
            Ok(bytes) => bytes,
            Err(error) => return user_memory_failure(error),
        };
        if !bytes.starts_with(b"/") {
            let path = match core::str::from_utf8(&bytes) {
                Ok("") => return linux_errno(2),
                Ok(path) => path,
                Err(_) => return linux_errno(22),
            };
            if !rights.contains(crate::process::fd_table::CapRights::new(
                crate::process::fd_table::CapRights::FSTAT,
            )) {
                return linux_errno(13);
            }
            return service_file(frame, crate::ipc::FileOperation::StatAt { token, path },
                Some(authority), None, |_, completion| {
                    if completion.errno != 0 {
                        return linux_errno(completion.errno);
                    }
                    let Ok(native) = completion.payload.as_slice().try_into() else {
                        return linux_errno(5);
                    };
                    let record = fill_linux_stat_from_native(native, synthetic_ino(path));
                    copy_to_user(stat_ptr, &record).err().unwrap_or(0)
                });
        }
    }

    if downloads_cwd() && dirfd == sunlight_compat_linux::abi::AT_FDCWD {
        let bytes = match read_user_cstr(frame.rsi, USER_PATH_MAX) {
            Ok(bytes) => bytes,
            Err(error) => return user_memory_failure(error),
        };
        if !bytes.starts_with(b"/") {
            return match core::str::from_utf8(&bytes) {
                Ok("") => linux_errno(2),
                Ok(path) => sys_service_stat(frame, path, true),
                Err(_) => linux_errno(22),
            };
        }
    }

    // Resolve virtual paths before choosing the native metadata route. Its
    // grants and fail-closed behavior still apply to all native paths.
    let resolved = linux_resolve_at(dirfd, frame.rsi);
    if let Ok(path) = &resolved {
        if path == "/dev/null" {
            return linux_null_stat(stat_ptr);
        }
        if procfs::owns(path) {
            return procfs::stat(path, stat_ptr, flags != 0);
        }
        #[cfg(feature = "vfs_c2e_candidate")]
        if downloads_route(path) {
            if !downloads_route_valid(path) {
                return linux_errno(22);
            }
            return sys_service_stat(frame, path, true);
        }
    }

    if !downloads_cwd() && crate::sched::SCHEDULER
        .lock()
        .current_process()
        .vfs_stat_routed
    {
        let bytes = match read_user_cstr(frame.rsi, USER_PATH_MAX) {
            Ok(bytes) => bytes,
            Err(_) => return linux_errno(14),
        };
        let path = match core::str::from_utf8(&bytes) {
            Ok(path) => path,
            Err(_) => return linux_errno(22),
        };
        if path.is_empty() {
            return linux_errno(2);
        }
        // Service directory references cannot be synthesized from kernel FDs.
        if !path.starts_with('/') && dirfd != sunlight_compat_linux::abi::AT_FDCWD {
            return linux_errno(95);
        }
        return sys_service_stat(frame, path, true);
    }

    resolved.err().unwrap_or_else(|| linux_errno(5))
}

/// Relative CLOCK_REALTIME/CLOCK_MONOTONIC sleeps share the existing blocking
/// nanosleep implementation. Absolute deadlines are explicitly unsupported.
fn sys_linux_clock_nanosleep(frame: &mut SyscallFrame) -> u64 {
    if !matches!(frame.rdi, 0 | 1) || frame.rsi & !1 != 0 {
        return linux_errno(22);
    }
    if frame.rsi == 1 {
        return linux_errno(95);
    }
    let clock = frame.rdi;
    let flags = frame.rsi;
    frame.rdi = frame.rdx;
    frame.rsi = frame.r10;
    let result = sys_linux_nanosleep(frame);
    frame.rdi = clock;
    frame.rsi = flags;
    result
}

fn sys_linux_nanosleep(frame: &mut SyscallFrame) -> u64 {
    let req_ptr = frame.rdi;
    let rem_ptr = frame.rsi;

    if req_ptr == 0 || crate::memory::user::UserRange::new(req_ptr, 16).is_err() {
        return linux_errno(14); // EFAULT
    }

    let mut buf = [0u8; 16];
    if crate::memory::user::copy_from_current(req_ptr, &mut buf).is_err() {
        return linux_errno(14);
    }
    let sec = i64::from_ne_bytes(buf[0..8].try_into().unwrap());
    let nsec = i64::from_ne_bytes(buf[8..16].try_into().unwrap());

    if sec < 0 || nsec < 0 || nsec >= 1_000_000_000 {
        return linux_errno(22); // EINVAL
    }

    if rem_ptr != 0 && crate::memory::user::UserRange::new(rem_ptr, 16).is_err() {
        return linux_errno(14);
    }

    if sec == 0 && nsec == 0 {
        if rem_ptr != 0 {
            let _ = crate::memory::user::copy_to_current(rem_ptr, &[0u8; 16]);
        }
        return 0;
    }

    let hz = crate::timekeeping::TICK_HZ as u128;
    let ticks = (sec as u128)
        .checked_mul(hz)
        .and_then(|whole| {
            let fractional =
                (nsec as u128).checked_mul(hz)?.checked_add(999_999_999)? / 1_000_000_000;
            whole.checked_add(fractional)
        })
        .and_then(|ticks| u64::try_from(ticks).ok())
        .filter(|&ticks| ticks > 0)
        .ok_or(());
    let Ok(ticks) = ticks else {
        return linux_errno(22);
    };

    if rem_ptr != 0 {
        // Signal interruption is not implemented in this tier; a completed
        // sleep therefore has a coherent zero remainder.
        if crate::memory::user::copy_to_current(rem_ptr, &[0u8; 16]).is_err() {
            return linux_errno(14);
        }
    }
    crate::sched::with_scheduler(|sched| sched.block_current_linux_poll(ticks));
    crate::sched::request_reschedule();
    0
}

fn sys_linux_rt_sigaction(frame: &mut SyscallFrame) -> u64 {
    let sig = frame.rdi as u32;
    let act = frame.rsi;
    let oldact = frame.rdx;
    let sigset_size = frame.r10;

    if sig == 0 || sig > 32 {
        return linux_errno(22); // EINVAL
    }
    if sigset_size != 8 {
        return linux_errno(22); // EINVAL
    }
    let Some(signal) = crate::process::signal::Signal::try_from_u32(sig) else {
        return linux_errno(22);
    };
    if oldact != 0 {
        let action = crate::sched::with_scheduler(|sched| {
            let state = &sched.current_shared_process().signal_state;
            let restorer = super::linux_signal::slot(signal).map_or(0, |slot| state.linux_restorers[slot]);
            (state.get_handler(signal), restorer)
        });
        let (action, restorer) = action;
        let handler = match action.handler {
            crate::process::signal::SigHandler::Default => 0,
            crate::process::signal::SigHandler::Ignore => 1,
            crate::process::signal::SigHandler::UserHandler(ptr) => ptr,
        };
        let mut wire = [0u8; 32];
        wire[0..8].copy_from_slice(&handler.to_ne_bytes());
        wire[8..16].copy_from_slice(&(action.flags as u64).to_ne_bytes());
        wire[16..24].copy_from_slice(&restorer.to_ne_bytes());
        wire[24..32].copy_from_slice(&action.mask.to_ne_bytes());
        if crate::memory::user::copy_to_current(oldact, &wire).is_err() {
            return linux_errno(14);
        }
    }

    if act != 0 {
        if crate::memory::user::UserRange::new(act, 32).is_err() {
            return linux_errno(14);
        }
        let mut wire = [0u8; 32];
        if crate::memory::user::copy_from_current(act, &mut wire).is_err() {
            return linux_errno(14);
        }
        let handler = u64::from_ne_bytes(wire[0..8].try_into().unwrap());
        let flags = u64::from_ne_bytes(wire[8..16].try_into().unwrap());
        let restorer = u64::from_ne_bytes(wire[16..24].try_into().unwrap());
        let mask = u64::from_ne_bytes(wire[24..32].try_into().unwrap());
        let catch_slot = super::linux_signal::slot(signal);
        if catch_slot.is_some() && handler > 1 && super::linux_signal::supported_action(flags as u32, restorer)
            && (flags > u32::MAX as u64
                || crate::memory::user::validate_current_execute(handler).is_err()
                || crate::memory::user::validate_current_execute(restorer).is_err())
        {
            return linux_errno(14);
        }
        let handler = match handler {
            0 => crate::process::signal::SigHandler::Default,
            1 => crate::process::signal::SigHandler::Ignore,
            ptr => crate::process::signal::SigHandler::UserHandler(ptr),
        };
        let action = crate::process::signal::SigAction {
            handler,
            mask,
            flags: flags as u32,
        };
        let result = crate::sched::with_scheduler(|sched| {
            let state = &mut sched.current_shared_process_mut().signal_state;
            state.set_handler(signal, action)?;
            if let Some(slot) = catch_slot {
                state.linux_restorers[slot] = restorer;
            }
            Ok::<(), crate::process::signal::SignalError>(())
        });
        if result.is_err() {
            return linux_errno(22);
        }
    }
    0
}

fn sys_linux_rt_sigprocmask(frame: &mut SyscallFrame) -> u64 {
    let how = frame.rdi;
    let set = frame.rsi;
    let oldset = frame.rdx;
    let sigset_size = frame.r10;

    if how > 2 {
        return linux_errno(22); // EINVAL
    }
    if sigset_size != 8 {
        return linux_errno(22); // EINVAL
    }
    if set != 0 && crate::memory::user::UserRange::new(set, 8).is_err() {
        return linux_errno(14); // EFAULT
    }
    if oldset != 0 {
        let mask = crate::sched::with_scheduler(|sched| {
            sched.current_process().signal_state.get_blocked_mask()
        });
        if crate::memory::user::copy_to_current(oldset, &mask.to_ne_bytes()).is_err() {
            return linux_errno(14);
        }
    }

    if set != 0 {
        let mut wire = [0u8; 8];
        if crate::memory::user::copy_from_current(set, &mut wire).is_err() {
            return linux_errno(14);
        }
        let incoming = u64::from_ne_bytes(wire);
        crate::sched::with_scheduler(|sched| {
            let state = &mut sched.current_process_mut().signal_state;
            match how {
                0 => state.set_blocked_mask(state.get_blocked_mask() | incoming),
                1 => state.set_blocked_mask(state.get_blocked_mask() & !incoming),
                2 => state.set_blocked_mask(incoming),
                _ => {}
            }
        });
    }
    0
}

fn sys_linux_tkill(frame: &mut SyscallFrame) -> u64 {
    let tid = frame.rdi as usize;
    let sig = frame.rsi as i32;
    let current_pid = sched::with_scheduler(|s| s.current_process().pid);

    let caught_signal = super::linux_signal::CATCHABLE.iter().any(|&signal| sig == signal as i32);
    if (!caught_signal && tid != current_pid) || !(0..=64).contains(&sig) {
        return linux_errno(22); // EINVAL
    }
    if sig == 0 {
        return 0;
    }
    let Some(signal) = crate::process::signal::Signal::try_from_u32(sig as u32) else {
        return linux_errno(22);
    };
    match send_signal_generation(tid, signal, None, caught_signal) {
        Ok(()) => 0,
        Err(()) => linux_errno(22),
    }
}

fn sys_linux_mmap(frame: &mut SyscallFrame) -> u64 {
    let linux_flags = frame.r10;
    let Some(native_flags) = sunlight_compat_linux::translate_mmap_flags(linux_flags) else {
        crate::serial_println!(
            "[HELIOS] mmap rejected flags={:#x} addr={:#x} len={:#x}",
            linux_flags,
            frame.rdi,
            frame.rsi
        );
        return linux_errno(22);
    };
    use crate::process::mmap::{MAP_ANONYMOUS, MAP_FIXED, MAP_FIXED_NOREPLACE, MAP_PRIVATE};
    #[cfg(feature = "vfs_c2j3a_candidate")]
    if native_flags == crate::process::mmap::MAP_SHARED {
        use crate::process::fd_table::CapRights;
        let pending = crate::sched::with_scheduler(|sched| {
            let caller = crate::ipc::vfs_process_identity(sched.current_process());
            crate::ipc::vfs_registration::pending_backing_descriptor(caller)
                .map(|(token, epoch)| (token, (caller, epoch)))
        });
        let description = pending.map(Ok).or_else(|| {
            service_fd(frame.r8 as i32).map(|(token, authority, rights)| {
                rights.contains(CapRights::new(CapRights::READ))
                    .then_some((token, authority)).ok_or(13)
            })
        });
        if let Some(description) = description {
            let (token, authority) = match description {
                Ok(value) => value,
                Err(errno) => return linux_errno(errno),
            };
            let length = frame.rsi;
            let offset = frame.r9;
            if offset > i64::MAX as u64 || offset % 4096 != 0 || length == 0
                || offset.checked_add(length).is_none() {
                return linux_errno(22);
            }
            if frame.rdx & 2 != 0 { return linux_errno(13); }
            if frame.rdi != 0 || frame.rdx != 1
                || ::sunlight_ipc::vfs_rpc::file_transport::backing_page_count(offset, length).is_none() {
                return linux_errno(95);
            }
            if option_env!("SUNLIGHT_QT32_TRACE") == Some("1") && pending.is_none() {
                crate::serial_println!("[QT33-MMAP] addr={} len={} prot={} flags={:#x} fd={} offset={} token={}", frame.rdi, length, frame.rdx, frame.r10, frame.r8, offset, token);
            }
            return service_file(frame, crate::ipc::FileOperation::AcquireBacking { token, offset, length },
                Some(authority), None, |_, reply| {
                    if reply.errno != 0 { return linux_errno(reply.errno); }
                    crate::sched::with_scheduler(|sched| {
                        let caps = crate::capability::CAP_BROKER.lock();
                        static FAIL_FIRST: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(true);
                        let inject = option_env!("SUNLIGHT_QT27_CASE") == Some("linux-cycle")
                            && FAIL_FIRST.swap(false, core::sync::atomic::Ordering::Relaxed);
                        let mapped = crate::ipc::vfs_registration::map_backing(
                            sched, &caps, reply.result0, inject);
                        if mapped.is_none() {
                            crate::ipc::vfs_registration::release_caller_backing(sched, &caps, reply.result0);
                        }
                        mapped.unwrap_or(linux_errno(12))
                    })
                });
        }
    }
    let file_hint = native_flags & (MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED | MAP_FIXED_NOREPLACE)
        == MAP_PRIVATE;
    if frame.rdi == 0 || file_hint {
        crate::sched::with_scheduler(|sched| {
            let process = sched.current_shared_process_mut();
            if process.is_linux_compat() && process.mmap_next == 0 {
                let brk_end = process
                    .linux_state()
                    .map(|state| state.brk_current)
                    .unwrap_or(crate::process::layout::USER_HEAP_START);
                process.mmap_next = brk_end
                    .saturating_add(0x1000)
                    .max(crate::process::layout::USER_HEAP_START + 0x10_0000);
            }
        });
    }
    mmap_with_flags(frame, native_flags)
}

fn sys_linux_sigaltstack(frame: &mut SyscallFrame) -> u64 {
    let new_ss = frame.rdi;
    let old_ss = frame.rsi;

    if old_ss != 0 {
        let mut old = [0u8; 24];
        let Some(stack) = crate::sched::with_scheduler(|sched| {
            sched
                .current_process()
                .linux_state()
                .map(|state| state.altstack)
        }) else {
            return linux_errno(38);
        };
        old[0..8].copy_from_slice(&stack[0].to_ne_bytes());
        old[8..16].copy_from_slice(&stack[1].to_ne_bytes());
        old[16..24].copy_from_slice(&stack[2].to_ne_bytes());
        if crate::memory::user::copy_to_current(old_ss, &old).is_err() {
            return linux_errno(14); // EFAULT
        }
    }

    if new_ss != 0 {
        if crate::memory::user::UserRange::new(new_ss, 24).is_err() {
            return linux_errno(14);
        }
        let mut wire = [0u8; 24];
        if crate::memory::user::copy_from_current(new_ss, &mut wire).is_err() {
            return linux_errno(14);
        }
        let sp = u64::from_ne_bytes(wire[0..8].try_into().unwrap());
        let flags = u64::from_ne_bytes(wire[8..16].try_into().unwrap());
        let size = u64::from_ne_bytes(wire[16..24].try_into().unwrap());
        const SS_DISABLE: u64 = 2;
        if flags & !SS_DISABLE != 0 || (flags == 0 && (sp == 0 || size < 2048)) {
            return linux_errno(22);
        }
        let updated = crate::sched::with_scheduler(|sched| {
            if let Some(state) = sched.current_process_mut().linux_state_mut() {
                state.altstack = [sp, flags, size];
                true
            } else {
                false
            }
        });
        if !updated {
            return linux_errno(38);
        }
    }
    0
}

// ── Linux terminal ioctl constants ──────────────────────────────────────────
const TCGETS: u64 = 0x5401;
// _IOR('T', 0x2a, struct termios2), whose x86-64 wire size is 44 bytes.
const TCGETS2: u64 = 0x802c_542a;
const TCSETS2: u64 = 0x402c_542b;
const TCSETSW2: u64 = 0x402c_542c;
const TCSETSF2: u64 = 0x402c_542d;
const TCSETS: u64 = 0x5402;
const TCSETSW: u64 = 0x5403;
const TCSETSF: u64 = 0x5404;
const TIOCGWINSZ: u64 = 0x5413;
const TIOCSWINSZ: u64 = 0x5414;

pub const ICANON: u32 = 0x00000002;
pub const ECHO: u32 = 0x00000008;
const VTIME: usize = 5;
const VMIN: usize = 6;

/// Linux `struct termios` (x86-64 ABI).
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct LinuxTermios {
    pub c_iflag: u32,
    pub c_oflag: u32,
    pub c_cflag: u32,
    pub c_lflag: u32,
    pub c_line: u8,
    pub c_cc: [u8; 32],
    pub c_ispeed: u32,
    pub c_ospeed: u32,
}

const _: () =
    assert!(core::mem::size_of::<LinuxTermios>() == sunlight_compat_linux::abi::TERMIOS_SIZE);

impl LinuxTermios {
    /// Sensible cooked-mode defaults (canonical + echo, 38400 baud).
    pub const fn default_cooked() -> Self {
        let mut cc = [0u8; 32];
        cc[4] = 4; // VEOF  = ^D
        cc[VMIN] = 1;
        cc[7] = 0; // VSTART
        cc[8] = 0; // VSTOP
        cc[10] = 0; // VEOL
        Self {
            c_iflag: 0x0500,                 // ICRNL | IXON
            c_oflag: 0x0005,                 // OPOST | ONLCR
            c_cflag: 0x00BF,                 // CS8 | CREAD | CLOCAL (B38400)
            c_lflag: ICANON | ECHO | 0x8000, // ICANON | ECHO | ISIG
            c_line: 0,
            c_cc: cc,
            c_ispeed: 15, // B38400
            c_ospeed: 15,
        }
    }
}

fn sys_linux_ioctl(frame: &mut SyscallFrame) -> u64 {
    let fd = frame.rdi as i32;
    let request = frame.rsi;
    let argp = frame.rdx;

    if request == 0x5421 {
        // FIONBIO applies to the open description, including pipes.
        {
            let sched = crate::sched::SCHEDULER.lock();
            if sched.current_shared_process().fd_table.get(fd).is_none() {
                return linux_errno(9);
            }
        }
        let mut value = [0u8; 4];
        if crate::memory::user::copy_from_current(argp, &mut value).is_err() {
            return linux_errno(14);
        }
        let mut sched = crate::sched::SCHEDULER.lock();
        let table = &mut sched.current_shared_process_mut().fd_table;
        let status = table.status_flags(fd).ok_or(());
        let Ok(status) = status else {
            return linux_errno(9);
        };
        let nonblock = sunlight_compat_linux::abi::O_NONBLOCK as u32;
        let before = status;
        let status = if i32::from_ne_bytes(value) != 0 {
            status | nonblock
        } else {
            status & !nonblock
        };
        if option_env!("SUNLIGHT_INJECT_PHASE") == Some("yazi-phase1") {
            crate::serial_println!(
                "[HELIOS-FD-TRACE] FIONBIO fd={} value={} status_before={:#x} status_after={:#x}",
                fd,
                i32::from_ne_bytes(value),
                before,
                status
            );
        }
        return if table.set_status_flags(fd, status).is_ok() {
            0
        } else {
            linux_errno(9)
        };
    }

    match request {
        TCGETS2 | TCSETS2 | TCSETSW2 | TCSETSF2 => {
            let termios = {
                let sched = crate::sched::SCHEDULER.lock();
                let Some(entry) = sched.current_shared_process().fd_table.get(fd) else {
                    return linux_errno(9); // EBADF
                };
                if !entry.handle.is_tty_stdin() && !entry.handle.is_tty_stdout() {
                    return linux_errno(25); // ENOTTY
                }
                let Some(termios) = sched.current_process().linux_state().map(|s| s.termios) else {
                    return linux_errno(38);
                };
                termios
            };
            if request != TCGETS2 {
                let mut wire = [0u8; 44];
                if crate::memory::user::copy_from_current(argp, &mut wire).is_err() {
                    return linux_errno(14);
                }
                let mut new_termios = termios;
                new_termios.c_iflag = u32::from_ne_bytes(wire[0..4].try_into().unwrap());
                new_termios.c_oflag = u32::from_ne_bytes(wire[4..8].try_into().unwrap());
                new_termios.c_cflag = u32::from_ne_bytes(wire[8..12].try_into().unwrap());
                new_termios.c_lflag = u32::from_ne_bytes(wire[12..16].try_into().unwrap());
                new_termios.c_line = wire[16];
                new_termios.c_cc[..19].copy_from_slice(&wire[17..36]);
                new_termios.c_ispeed = u32::from_ne_bytes(wire[36..40].try_into().unwrap());
                new_termios.c_ospeed = u32::from_ne_bytes(wire[40..44].try_into().unwrap());
                let mut sched = crate::sched::SCHEDULER.lock();
                let process = sched.current_process_mut();
                let Some(state) = process.linux_state_mut() else {
                    return linux_errno(38);
                };
                let was_raw = state.termios.c_lflag & ICANON == 0;
                let is_raw = new_termios.c_lflag & ICANON == 0;
                state.termios = new_termios;
                if was_raw != is_raw {
                    crate::serial_println!(
                        "[HELIOS] TTY mode → {} (pid={})",
                        if is_raw { "raw" } else { "cooked" },
                        process.pid
                    );
                }
                return 0;
            }
            // The kernel UAPI termios2 has NCCS=19, unlike the 32 control
            // characters in the x86-64 userspace termios layout.
            let mut wire = [0u8; 44];
            wire[0..4].copy_from_slice(&termios.c_iflag.to_ne_bytes());
            wire[4..8].copy_from_slice(&termios.c_oflag.to_ne_bytes());
            wire[8..12].copy_from_slice(&termios.c_cflag.to_ne_bytes());
            wire[12..16].copy_from_slice(&termios.c_lflag.to_ne_bytes());
            wire[16] = termios.c_line;
            wire[17..36].copy_from_slice(&termios.c_cc[..19]);
            // termios2 reports a numeric baud rate, while the existing
            // default termios stores the B38400 speed selector.
            let ispeed = if termios.c_ispeed == 15 {
                38_400
            } else {
                termios.c_ispeed
            };
            let ospeed = if termios.c_ospeed == 15 {
                38_400
            } else {
                termios.c_ospeed
            };
            wire[36..40].copy_from_slice(&ispeed.to_ne_bytes());
            wire[40..44].copy_from_slice(&ospeed.to_ne_bytes());
            if crate::memory::user::copy_to_current(argp, &wire).is_err() {
                return linux_errno(14);
            }
            0
        }
        TCGETS | TCSETS | TCSETSW | TCSETSF => {
            // Only honour on stdin/stdout/stderr; any other fd is not a tty.
            if fd != 0 && fd != 1 && fd != 2 {
                return linux_errno(25); // ENOTTY
            }
            if request == TCGETS {
                let sched = crate::sched::SCHEDULER.lock();
                let Some(termios) = sched.current_process().linux_state().map(|s| s.termios) else {
                    return linux_errno(38);
                };
                drop(sched);
                let mut wire = [0u8; 60];
                wire[0..4].copy_from_slice(&termios.c_iflag.to_ne_bytes());
                wire[4..8].copy_from_slice(&termios.c_oflag.to_ne_bytes());
                wire[8..12].copy_from_slice(&termios.c_cflag.to_ne_bytes());
                wire[12..16].copy_from_slice(&termios.c_lflag.to_ne_bytes());
                wire[16] = termios.c_line;
                wire[17..49].copy_from_slice(&termios.c_cc);
                wire[52..56].copy_from_slice(&termios.c_ispeed.to_ne_bytes());
                wire[56..60].copy_from_slice(&termios.c_ospeed.to_ne_bytes());
                if crate::memory::user::copy_to_current(argp, &wire).is_err() {
                    return linux_errno(14);
                }
            } else {
                let mut wire = [0u8; 60];
                if crate::memory::user::copy_from_current(argp, &mut wire).is_err() {
                    return linux_errno(14);
                }
                let mut new_termios = LinuxTermios::default_cooked();
                new_termios.c_iflag = u32::from_ne_bytes(wire[0..4].try_into().unwrap());
                new_termios.c_oflag = u32::from_ne_bytes(wire[4..8].try_into().unwrap());
                new_termios.c_cflag = u32::from_ne_bytes(wire[8..12].try_into().unwrap());
                new_termios.c_lflag = u32::from_ne_bytes(wire[12..16].try_into().unwrap());
                new_termios.c_line = wire[16];
                new_termios.c_cc.copy_from_slice(&wire[17..49]);
                new_termios.c_ispeed = u32::from_ne_bytes(wire[52..56].try_into().unwrap());
                new_termios.c_ospeed = u32::from_ne_bytes(wire[56..60].try_into().unwrap());
                let mut sched = crate::sched::SCHEDULER.lock();
                let process = sched.current_process_mut();
                let Some(state) = process.linux_state_mut() else {
                    return linux_errno(38);
                };
                let was_raw = (state.termios.c_lflag & ICANON) == 0;
                let is_raw = (new_termios.c_lflag & ICANON) == 0;
                state.termios = new_termios;
                if was_raw != is_raw {
                    crate::serial_println!(
                        "[HELIOS] TTY mode → {} (pid={})",
                        if is_raw { "raw" } else { "cooked" },
                        process.pid
                    );
                }
            }
            0
        }
        TIOCGWINSZ => {
            let size = {
                let sched = crate::sched::SCHEDULER.lock();
                let process = sched.current_process();
                let Some(entry) = sched.current_shared_process().fd_table.get(fd).copied() else {
                    return linux_errno(9); // EBADF
                };
                if !entry.handle.is_tty_stdin() && !entry.handle.is_tty_stdout() {
                    return linux_errno(25); // ENOTTY
                }
                let Some(size) = process_winsize(process) else {
                    return linux_errno(25); // detached/stale terminal identity
                };
                size
            };
            let wire = sunlight_compat_linux::abi::LinuxWinsize::new(
                size.rows,
                size.columns,
                size.pixel_width,
                size.pixel_height,
            )
            .to_ne_bytes();
            if crate::memory::user::copy_to_current(argp, &wire).is_err() {
                return linux_errno(14);
            }
            let mut sched = crate::sched::SCHEDULER.lock();
            let process = sched.current_process_mut();
            if process.is_linux_compat() && process.name[..4].eq_ignore_ascii_case(b"note") {
                crate::serial_println!(
                    "[HELIOS-NOTE] geometry rows={} cols={}",
                    size.rows,
                    size.columns
                );
                crate::serial_println!("[HELIOS-NOTE] terminal initialized");
            }
            0
        }
        TIOCSWINSZ => {
            let sched = crate::sched::SCHEDULER.lock();
            let Some(entry) = sched.current_shared_process().fd_table.get(fd) else {
                return linux_errno(9); // EBADF
            };
            if !entry.handle.is_tty_stdin() && !entry.handle.is_tty_stdout() {
                return linux_errno(25); // ENOTTY
            }
            // The graphical frontend owns physical and logical geometry.
            // Arbitrary slave applications cannot resize that frontend, and
            // SunlightOS does not yet expose an independent nested-PTY logical
            // resize operation. Fail explicitly instead of pretending success.
            linux_errno(1) // EPERM
        }
        _ => {
            crate::serial_println!("[HELIOS] Unhandled ioctl fd={} req={:#x}", fd, request);
            linux_errno(22) // EINVAL
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct LinuxIovec {
    iov_base: u64,
    iov_len: u64,
}

const _: () = assert!(core::mem::size_of::<LinuxIovec>() == sunlight_compat_linux::abi::IOVEC_SIZE);

fn sys_linux_writev(frame: &mut SyscallFrame) -> u64 {
    use crate::ipc::FileOperation;
    use crate::process::fd_table::CapRights;
    use sunlight_compat_linux::abi::{EBADF, EFAULT, EINVAL};
    use ::sunlight_ipc::vfs_rpc::file_transport::IO_BYTES;

    let fd = frame.rdi as i32;
    // A parked WRITE belongs to the table that holds the descriptor. Any
    // legitimate participant of a shared table resumes that owner's original
    // publication, including its token; a private table names its exact task.
    let Some(caller) = crate::sched::with_scheduler(|s| crate::ipc::shared_descriptor_caller(s)) else {
        return u64::MAX;
    };
    let finish = |_frame: &mut SyscallFrame, reply: crate::ipc::FileCompletion| {
        if reply.errno == 0 { reply.result0 } else { linux_errno(reply.errno) }
    };
    if let Some((token, epoch)) = crate::ipc::descriptor_continuation(caller, ::sunlight_ipc::vfs_rpc::file_transport::WRITE, Some(fd)) {
        return service_file(frame, FileOperation::Writev { fd, token, append: false, payload: &[] },
            Some((caller, epoch)), None, finish);
    }
    if frame.rdx > 1024 {
        return linux_errno(EINVAL.into());
    }
    if let Some((token, authority, rights, flags)) = service_fd_with_status(fd) {
        if crate::sched::with_scheduler(|sched| sched.current_process().foreground.cancel != 0) {
            return linux_errno(1);
        }
        if !rights.contains(CapRights::new(CapRights::WRITE)) {
            return linux_errno(EBADF.into());
        }

        let count = frame.rdx as usize;
        let address = frame.rsi;
        if count != 0 && crate::memory::user::UserRange::for_elements(address, count, 16).is_err() {
            return linux_errno(EFAULT.into());
        }
        let mut payload = [0; IO_BYTES];
        let gathered = sunlight_compat_linux::iovec::gather(count, &mut payload, |index| {
            let wire = crate::memory::user::read_value::<16>(address + (index * 16) as u64).map_err(|_| EFAULT)?;
            Ok((u64::from_ne_bytes(wire[..8].try_into().unwrap()),
                usize::from_ne_bytes(wire[8..].try_into().unwrap())))
        }, |base, length, chunk| {
            crate::memory::user::UserRange::new(base, length).map_err(|_| EFAULT)?;
            if !chunk.is_empty() {
                crate::memory::user::copy_from_current(base, chunk).map_err(|_| EFAULT)?;
            }
            Ok(())
        });
        let length = match gathered {
            Ok(0) => return 0,
            Ok(length) => length,
            Err(errno) => return linux_errno(errno.into()),
        };
        return service_file(frame, FileOperation::Writev {
            fd, token, append: flags & O_APPEND as u32 != 0, payload: &payload[..length],
        }, Some(authority), None, finish);
    }
    if !crate::sched::with_scheduler(|s| s.current_shared_process().fd_table.get(fd).is_some()) {
        return linux_errno(EBADF.into());
    }
    sys_linux_iov(frame, false)
}

fn sys_linux_readv(frame: &mut SyscallFrame) -> u64 {
    sys_linux_iov(frame, true)
}

fn sys_linux_iov(frame: &mut SyscallFrame, read: bool) -> u64 {
    let fd = frame.rdi as i32;
    let iov_ptr = frame.rsi;
    let iovcnt = frame.rdx as usize;

    if iovcnt == 0 {
        return 0;
    }
    if iovcnt > 1024 || crate::memory::user::UserRange::for_elements(iov_ptr, iovcnt, 16).is_err() {
        return linux_errno(14);
    }

    let mut total_written = 0u64;

    for idx in 0..iovcnt {
        let mut wire = [0u8; 16];
        if crate::memory::user::copy_from_current(iov_ptr + (idx * 16) as u64, &mut wire).is_err() {
            return if total_written == 0 {
                linux_errno(14)
            } else {
                total_written
            };
        }
        let iov = LinuxIovec {
            iov_base: u64::from_ne_bytes(wire[..8].try_into().unwrap()),
            iov_len: u64::from_ne_bytes(wire[8..].try_into().unwrap()),
        };
        if iov.iov_len == 0 {
            continue;
        }

        let mut remaining = iov.iov_len;
        let mut offset = 0u64;

        while remaining > 0 {
            let chunk = remaining.min(4096);
            let base = match iov.iov_base.checked_add(offset) {
                Some(addr) => addr,
                None => {
                    return if total_written == 0 {
                        linux_errno(14)
                    } else {
                        total_written
                    }
                }
            };
            if crate::memory::user::UserRange::new(base, chunk as usize).is_err() {
                return if total_written == 0 {
                    linux_errno(14)
                } else {
                    total_written
                };
            }

            let mut temp_frame = SyscallFrame {
                rax: 43,
                rbx: frame.rbx,
                rcx: frame.rcx,
                rdx: chunk,
                rsi: base,
                rdi: fd as u64,
                rbp: frame.rbp,
                r8: frame.r8,
                r9: frame.r9,
                r10: frame.r10,
                r11: frame.r11,
                r12: frame.r12,
                r13: frame.r13,
                r14: frame.r14,
                r15: frame.r15,
            };

            let res = if read {
                sys_read_with_nonblocking(&mut temp_frame, total_written > 0)
            } else {
                sys_write(&mut temp_frame)
            };
            let linux_result = sunlight_compat_linux::abi::from_native_result(res);
            if (linux_result as i64) < 0 {
                return if total_written == 0 {
                    linux_result
                } else {
                    total_written
                };
            }
            if res == 0 {
                return total_written;
            }
            if res > chunk {
                return if total_written == 0 {
                    linux_errno(5)
                } else {
                    total_written
                };
            }

            total_written = total_written.saturating_add(res);
            if res < chunk {
                return total_written;
            }

            offset = match offset.checked_add(res) {
                Some(next) => next,
                None => return total_written,
            };
            remaining -= res;
        }
    }

    total_written
}

/// Syscall: ReadDir (60), or ReadDirFrom (148) with an entry offset in r10.
/// rdi = pathname (user-space pointer)
/// rsi = output buffer (array of 80-byte records)
/// rdx = buffer length in bytes
/// Record layout (repr(C), 80 bytes): name[64], name_len u8, file_type u8
/// (1=file, 2=dir), pad[6], size u64. Returns the number of records written.
fn sys_readdir(frame: &mut SyscallFrame, _offset: usize) -> u64 {
    const RECORD: usize = 80;

    let path_bytes = match read_user_cstr(frame.rdi, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return user_memory_failure(error),
    };
    let _path = match core::str::from_utf8(&path_bytes) {
        Ok(s) => s,
        Err(_) => return u64::MAX,
    };

    let max_entries = ((frame.rdx as usize) / RECORD).min(64);
    if max_entries == 0
        || crate::memory::user::validate_current_write(frame.rsi, max_entries * RECORD).is_err()
    {
        return u64::MAX;
    }

    #[cfg(feature = "vfs_c2e_candidate")]
    if file_open_routed() || (downloads_cwd() && !_path.starts_with('/')) {
        use ::sunlight_ipc::vfs_rpc::file_transport as api;
        let count = max_entries.min(api::IO_BYTES / RECORD);
        return service_file(
            frame, crate::ipc::FileOperation::ReadDirectory { path: _path, offset: _offset, count },
            None, None, |frame, reply| {
                if reply.errno != 0 {
                    return service_errno_raw(reply.errno, false);
                }
                if reply.result0 > count as u64 {
                    return ERR_EIO;
                }
                copy_to_user(frame.rsi, &reply.payload).map_or_else(|error| error, |_| reply.result0)
            },
        );
    }

    u64::MAX
}

/// Syscall: StatPath (61)
/// rdi = pathname (user-space pointer)
/// rsi = output buffer (24 bytes, repr(C)): size u64, uid u32, gid u32,
///       mode u16, file_type u8 (1=file, 2=dir), pad u8, nlinks u32.
fn sys_stat_path(frame: &mut SyscallFrame, timestamps: bool) -> u64 {

    let path_bytes = match read_user_cstr(frame.rdi, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return user_memory_failure(error),
    };
    let path = match core::str::from_utf8(&path_bytes) {
        Ok(s) => s,
        Err(_) => return ERR_EINVAL,
    };

    {
        let absolute = resolve_current_path(path);
        if private_secret_child(&absolute) {
            if !has_host_key_admin() || !downloads_route_valid(&absolute) {
                return ERR_EACCES;
            }
            return sys_service_stat_with_times(frame, &absolute, false, timestamps);
        }
    }

    // The route is sticky across profile withdrawal and exec. A selected
    // caller must never recover kernel traversal when service admission fails.
    let retained = if downloads_cwd() {
        !path.starts_with('/')
    } else {
        crate::sched::with_scheduler(|s| s.current_process().vfs_stat_routed)
    };
    if retained {
        if path.is_empty() {
            return ERR_EINVAL;
        }
        return sys_service_stat_with_times(frame, path, false, timestamps);
    }

    #[cfg(feature = "vfs_c2e_candidate")]
    {
        let absolute = resolve_current_path(path);
        if downloads_route(&absolute) {
            if !downloads_route_valid(&absolute) {
                return ERR_EINVAL;
            }
            return sys_service_stat_with_times(frame, &absolute, false, timestamps);
        }
    }

    u64::MAX
}

fn sys_service_stat(frame: &mut SyscallFrame, path: &str, linux: bool) -> u64 {
    sys_service_stat_with_times(frame, path, linux, false)
}

fn sys_service_stat_with_times(
    frame: &mut SyscallFrame, path: &str, linux: bool, timestamps: bool,
) -> u64 {
    let result = {
        let mut sched = crate::sched::SCHEDULER.lock();
        let caps = crate::capability::CAP_BROKER.lock();
        let pid = sched.current_pid();
        let result = crate::ipc::stat_path_call(pid, path, &mut sched, &caps);
        if matches!(result, Ok(crate::ipc::StatCall::Pending)) {
            sched.account_and_apply_churn_penalty();
            let tick = sched.global_tick;
            if let Some(idx) = sched.current_process_index() {
                sched.processes[idx].block_start_tick = tick;
                sched.remove_from_ready_queues(idx);
            }
        }
        result
    };
    match result {
        Ok(crate::ipc::StatCall::Pending) => {
            frame.rcx = frame.rcx.saturating_sub(2);
            crate::sched::request_reschedule();
            frame.rax
        }
        Ok(crate::ipc::StatCall::Complete(mut completion)) => {
            let caller = completion.caller();
            let mut record = [0; 144];
            let encoded = if linux {
                completion.linux_bytes().map(|bytes| {
                    record = bytes;
                    144
                })
            } else if timestamps {
                completion.native_timed_bytes().map(|bytes| {
                    record[..40].copy_from_slice(&bytes);
                    40
                })
            } else {
                completion.native_bytes().map(|bytes| {
                    record[..24].copy_from_slice(&bytes);
                    24
                })
            };
            let output = if linux { frame.rdx } else { frame.rsi };
            let result = match encoded {
                Ok(length) => {
                    crate::memory::user::copy_to_current_checked(output, &record[..length], |p| {
                        !p.is_exiting()
                            && p.vfs_root_metadata
                            && crate::ipc::vfs_process_identity(p) == caller
                    })
                    .map(|_| 0)
                    .unwrap_or_else(|error| {
                        if linux {
                            linux_errno(14)
                        } else {
                            user_memory_failure(error)
                        }
                    })
                }
                Err(error) => error,
            };
            drop(completion);
            crate::ipc::reconcile_vfs_namespaces();
            #[cfg(all(debug_assertions, feature = "vfs_l1c_2_test"))]
            if result == 0 {
                crate::ipc::vfs_registration::spawn::fixture::observe_metadata(caller);
            }
            result
        }
        Err(crate::ipc::StatError::Identity) | Err(crate::ipc::StatError::Prepare) => {
            if linux {
                linux_errno(11)
            } else {
                u64::MAX - 1
            }
        }
        Err(crate::ipc::StatError::Capacity) => {
            if linux {
                linux_errno(12)
            } else {
                ERR_ENOMEM
            }
        }
        Err(_) => {
            if linux {
                linux_errno(5)
            } else {
                ERR_EIO
            }
        }
    }
}

/// Syscall: Mkdir (62)
/// rdi = pathname (user-space pointer)
/// rsi = mode bits
fn sys_mkdir(frame: &mut SyscallFrame) -> u64 {
    #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
    if namespace_mutation_routed((-100, frame.rdi), None) {
        return service_namespace_mutation(frame, ::sunlight_ipc::vfs_rpc::file_transport::MKDIR,
            frame.rsi & 0o777, (-100, frame.rdi), None);
    }
    let path_bytes = match read_user_cstr(frame.rdi, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return user_memory_failure(error),
    };
    let _path = match core::str::from_utf8(&path_bytes) {
        Ok(s) => s,
        Err(_) => return ERR_EINVAL,
    };
    #[cfg(feature = "vfs_c2e_candidate")]
    if let Some(result) = downloads_mutation(frame, ::sunlight_ipc::vfs_rpc::file_transport::MKDIR,
        frame.rsi & 0o777, &resolve_current_path(_path), None) {
        return result;
    }

    ERR_EIO
}

/// Syscall: unlink (65) — remove a file.
/// rdi = NUL-terminated path
fn sys_unlink(frame: &mut SyscallFrame) -> u64 {
    #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
    if namespace_mutation_routed((-100, frame.rdi), None) {
        return service_namespace_mutation(frame, ::sunlight_ipc::vfs_rpc::file_transport::UNLINK,
            0, (-100, frame.rdi), None);
    }
    let path_bytes = match read_user_cstr(frame.rdi, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return user_memory_failure(error),
    };
    let raw_path = match core::str::from_utf8(&path_bytes) {
        Ok(s) => s,
        Err(_) => return u64::MAX,
    };
    let path_buf = resolve_current_path(raw_path);
    let _path = path_buf.as_str();
    #[cfg(feature = "vfs_c2e_candidate")]
    if let Some(result) = downloads_mutation(frame, ::sunlight_ipc::vfs_rpc::file_transport::UNLINK,
        0, _path, None) {
        return result;
    }

    u64::MAX
}

/// Syscall: rename (66), or RenameNoReplace (149) for atomic collision checking.
/// rdi = NUL-terminated old path, rsi = NUL-terminated new path
fn sys_rename(frame: &mut SyscallFrame, _no_replace: bool) -> u64 {
    #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
    if namespace_mutation_routed((-100, frame.rdi), Some((-100, frame.rsi))) {
        return service_namespace_mutation(frame, ::sunlight_ipc::vfs_rpc::file_transport::RENAME,
            u64::from(_no_replace), (-100, frame.rdi), Some((-100, frame.rsi)));
    }
    let old_bytes = match read_user_cstr(frame.rdi, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return user_memory_failure(error),
    };
    let new_bytes = match read_user_cstr(frame.rsi, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return user_memory_failure(error),
    };
    let old_raw = match core::str::from_utf8(&old_bytes) {
        Ok(s) => s,
        Err(_) => return u64::MAX,
    };
    let new_raw = match core::str::from_utf8(&new_bytes) {
        Ok(s) => s,
        Err(_) => return u64::MAX,
    };
    let old_path_buf = resolve_current_path(old_raw);
    let new_path_buf = resolve_current_path(new_raw);
    let _old_path = old_path_buf.as_str();
    let _new_path = new_path_buf.as_str();
    #[cfg(feature = "vfs_c2e_candidate")]
    if let Some(result) = downloads_mutation(frame, ::sunlight_ipc::vfs_rpc::file_transport::RENAME,
        u64::from(_no_replace), _old_path, Some(_new_path)) {
        return result;
    }

    u64::MAX
}

/// Syscall: FileReserve (150) — reserve backing storage for an open file.
/// rdi = fd, rsi = expected final size. The visible file length is unchanged.
fn sys_file_reserve(_frame: &mut SyscallFrame) -> u64 {
    ERR_EBADF
}

/// Syscall: FileSync (153) — force an open VFS file to stable media.
fn sys_file_sync(frame: &mut SyscallFrame) -> u64 {
    sync_service_file(frame, false)
}

fn sync_service_file(frame: &mut SyscallFrame, linux: bool) -> u64 {
    // A parked SYNC belongs to the table that holds the descriptor, exactly
    // like the WRITE continuation above: a shared table names its owner, a
    // private table names its exact task.
    let Some(caller) = crate::sched::with_scheduler(|s| crate::ipc::shared_descriptor_caller(s)) else {
        return u64::MAX;
    };
    if let Some((token, epoch)) = crate::ipc::descriptor_continuation(
        caller, ::sunlight_ipc::vfs_rpc::file_transport::SYNC, None,
    ) {
        return service_file(frame, crate::ipc::FileOperation::Sync { token },
            Some((caller, epoch)), None, move |_, completion| match completion.errno {
                0 => 0,
                errno => service_errno_raw(errno, linux),
            });
    }
    let fd = frame.rdi as i32;
    if let Some((token, authority, rights)) = service_fd(fd) {
        use crate::process::fd_table::CapRights;

        if !rights.contains(CapRights::new(CapRights::WRITE)) {
            return service_errno_raw(9, linux);
        }
        return service_file(
            frame,
            crate::ipc::FileOperation::Sync { token },
            Some(authority),
            None,
            move |_, completion| match completion.errno {
                0 => 0,
                errno => service_errno_raw(errno, linux),
            },
        );
    }
    service_errno_raw(9, linux)
}

/// Syscall: DirSync (154) — force directory namespace changes to stable media.
fn sys_dir_sync(frame: &mut SyscallFrame) -> u64 {
    let path_bytes = match read_user_cstr(frame.rdi, USER_PATH_MAX) {
        Ok(bytes) => bytes,
        Err(error) => return user_memory_failure(error),
    };
    if core::str::from_utf8(&path_bytes).is_err() {
        return ERR_EINVAL;
    }
    ERR_EIO
}

fn sys_linux_fchmod(frame: &mut SyscallFrame) -> u64 {
    let sched = crate::sched::SCHEDULER.lock();
    if sched.current_shared_process().fd_table.get(frame.rdi as i32).is_some() {
        linux_errno(22)
    } else {
        linux_errno(9)
    }
}

/// Syscall: chmod (67) — change file mode.
/// rdi = NUL-terminated path, rsi = mode (u16)
fn sys_chmod(frame: &mut SyscallFrame) -> u64 {
    #[cfg(any(feature = "vfs_c1e2_test", feature = "vfs_c2d_candidate", feature = "vfs_c2e_candidate"))]
    {
        let path = (sunlight_compat_linux::abi::AT_FDCWD, frame.rdi);
        if namespace_mutation_routed(path, None) {
            return service_namespace_mutation(frame, ::sunlight_ipc::vfs_rpc::file_transport::CHMOD,
                frame.rsi & 0o7777, path, None);
        }
    }
    match read_user_cstr(frame.rdi, USER_PATH_MAX) {
        Ok(_) if current_is_linux() => linux_errno(95),
        Ok(_) => u64::MAX,
        Err(error) => user_memory_failure(error),
    }
}

/// Syscall: chown (68) — change file owner/group.
/// rdi = NUL-terminated path, rsi = uid, rdx = gid
fn sys_chown(frame: &mut SyscallFrame) -> u64 {
    match read_user_cstr(frame.rdi, USER_PATH_MAX) {
        Ok(_) => u64::MAX,
        Err(error) => user_memory_failure(error),
    }
}

/// Syscall: close (41)
/// rdi = fd
fn sys_close(frame: &mut SyscallFrame) -> u64 {
    let fd = frame.rdi as i32;

    // Remove first.  Close is a consuming operation: even if backend cleanup
    // reports an error, libc must not retry this fd and accidentally close a
    // newly reused slot.  The current backend calls are synchronous, so there
    // is no ambiguous IPC completion to reconcile here.
    let (handle, service, caller) = {
        let mut sched = crate::sched::SCHEDULER.lock();
        crate::process::epoll::detach_fd(fd, sched.current_shared_process());
        // Capture the opaque token while the descriptor is still installed;
        // `take` releases the kernel row, so the token is otherwise lost.
        let service = match sched.current_shared_process().fd_table.get(fd) {
            Some(entry) if entry.handle.is_service() => {
                crate::process::fd_table::service_description(entry.handle.service_index())
            }
            _ => None,
        };
        // Authenticate the closing task, never the table owner.
        let Some(caller) = crate::ipc::shared_descriptor_caller(&sched) else {
            return ERR_EBADF;
        };
        // If a WRITE or SYNC is still parked on this token, the service has
        // not acknowledged it yet: the close must name the exact accepted
        // owner so the operation and its teardown meet in one row. Otherwise
        // the descriptor row was opened by a sibling in the same shared table,
        // and the exact owner cannot be recovered from a reused fd number, so
        // the service relates the authenticated issuer to the row instead.

        match sched.current_shared_process_mut().fd_table.take(fd) {
            Ok(entry) => {
                if !entry.release_backend {
                    return 0;
                }
                (entry.handle, service, caller)
            }
            Err(_) => return ERR_EBADF,
        }
    };

    if handle.is_service() {
        // The final kernel reference owns the service close. Earlier releases
        // only dropped the kernel refcount and returned 0 above. The fd is
        // already consumed, so this must not park the caller: a re-executed
        // close(2) would find the descriptor gone. Publish the exact token and
        // let the service own the teardown.
        let Some((token, epoch)) = service else {
            return 0;
        };
        let mut sched = crate::sched::SCHEDULER.lock();
        if qt19_trace_file(&sched) {
            crate::serial_println!("[QT19-FD] final close owner={caller:?} fd={fd} token={token} epoch={epoch}");
        }
        #[cfg(feature = "vfs_c2j3a_candidate")]
        if option_env!("SUNLIGHT_QT18_CENSUS") == Some("1") && sched.supervision.is_bootstrap(
            crate::sched::Scheduler::supervision_identity(sched.current_process()),
        ) {
            let (rows, refs) = crate::process::fd_table::FdTable::service_description_counts();
            crate::serial_println!("[RUNTIME-CENSUS] close token={} descriptions={} refs={}", token, rows, refs);
        }
        let caps = crate::capability::CAP_BROKER.lock();
        crate::ipc::close_vfs_service_descriptor(caller, token, epoch, &mut sched, &caps);
        return 0;
    } else if handle.is_pipe() {
        close_file_handle(handle);
        crate::sched::with_scheduler(|s| s.wake_linux_pipe(handle.pipe_index()));
        0
    } else if handle.is_socket() {
        let rings =
            crate::process::pipe::socket_stream(handle.socket_index(), handle.socket_endpoint());
        close_file_handle(handle);
        if let Some((read, write)) = rings {
            crate::sched::with_scheduler(|s| {
                s.wake_linux_pipe(read);
                s.wake_linux_pipe(write);
            });
        }
        0
    } else if handle.is_eventfd() {
        // FdTable::take already dropped this descriptor's eventfd reference.
        0
    } else if handle.is_unix_socket() || handle.is_inet_socket() || handle.is_route_netlink() {
        close_file_handle(handle);
        0
    } else if handle.is_epoll() {
        close_file_handle(handle);
        0
    } else {
        0
    }
}

/// Syscall: read (42)
/// rdi = fd
/// rsi = buf (user-space pointer)
/// rdx = count
fn sys_read(frame: &mut SyscallFrame) -> u64 {
    sys_read_with_nonblocking(frame, false)
}

fn sys_read_with_nonblocking(frame: &mut SyscallFrame, dontwait: bool) -> u64 {
    if crate::sched::SCHEDULER
        .lock()
        .current_process()
        .foreground
        .cancel
        != 0
    {
        return u64::MAX;
    }
    const EAGAIN: u64 = u64::MAX - 1;

    let fd = frame.rdi as i32;
    if frame.rdx > isize::MAX as u64 {
        return ERR_EINVAL;
    }
    let count = frame.rdx as usize;
    if count == 0 {
        return 0;
    }

    if let Some((token, authority, rights)) = service_fd(fd) {
        use ::sunlight_ipc::vfs_rpc::file_transport as api;
        if !rights.contains(crate::process::fd_table::CapRights::new(
            crate::process::fd_table::CapRights::READ,
        )) {
            return ERR_EACCES;
        }
        let length = count.min(api::IO_BYTES);
        let is_linux = current_is_linux();
        return service_file(
            frame,
            crate::ipc::FileOperation::Read { token, length },
            Some(authority),
            None,
            move |frame, completion| {
                if completion.errno != 0 {
                    return service_errno_raw(completion.errno, is_linux);
                }
                match copy_to_user(frame.rsi, &completion.payload) {
                    Ok(()) => completion.result0,
                    Err(error) => error,
                }
            },
        );
    }

    let mut sched = crate::sched::SCHEDULER.lock();
    if let Some(result) = procfs::read(&mut sched, fd, frame.rsi, count, None) {
        return procfs::native_result(result);
    }
    let hhdm = VirtAddr::new(crate::HHDM_REQ.response().expect("no hhdm").offset);

    // Distinguish an absent descriptor from a valid descriptor without READ
    // capability; libc exposes these as EBADF and EACCES respectively.
    if sched.current_shared_process().fd_table.get(fd).is_none() {
        return ERR_EBADF;
    }
    match sched.current_shared_process().fd_table.check_rights(
        fd,
        crate::process::fd_table::CapRights::new(crate::process::fd_table::CapRights::READ),
    ) {
        Ok(()) => {
            if let Some(&fd_entry) = sched.current_shared_process().fd_table.get(fd) {
                if fd_entry.handle == crate::process::fd_table::FileHandle::NULL_DEVICE {
                    return 0;
                }
                if fd_entry.handle.is_inet_socket() {
                    return ERR_ENOTCONN;
                }
                if fd_entry.handle.is_eventfd() {
                    use crate::process::eventfd::{self, EventError, EFD_NONBLOCK};
                    if count < 8 {
                        return linux_errno(22);
                    }
                    let idx = fd_entry.handle.eventfd_index();
                    let nonblock = sched
                        .current_shared_process()
                        .fd_table
                        .status_flags(fd)
                        .unwrap_or(0)
                        & EFD_NONBLOCK
                        != 0;
                    match eventfd::read(idx) {
                        Ok(value) => {
                            trace_yazi_eventfd_io("read", fd, value);
                            let is_linux = sched.current_process().is_linux_compat();
                            // A read frees capacity even when the later user
                            // copy faults; wake capacity waiters immediately.
                            crate::process::epoll::refresh_after_io(
                                fd_entry.handle,
                                sched.current_shared_process(),
                            );
                            sched.wake_linux_eventfd(idx);
                            if let Err(error) = crate::memory::user::copy_to_process_bytes(
                                sched.current_process(),
                                hhdm,
                                frame.rsi,
                                &value.to_ne_bytes(),
                            ) {
                                return user_memory_failure_for(is_linux, error);
                            }
                            8
                        }
                        Err(EventError::WouldBlock) if nonblock => linux_errno(11),
                        Err(EventError::WouldBlock) => {
                            wait_linux_eventfd(frame, &mut sched, idx, 0, false)
                        }
                        Err(EventError::Invalid) => linux_errno(9),
                    }
                } else if fd_entry.handle.is_pipe() || fd_entry.handle.is_socket() {
                    let pipe_idx = if fd_entry.handle.is_socket() {
                        let Some((read, _)) = crate::process::pipe::socket_stream(
                            fd_entry.handle.socket_index(),
                            fd_entry.handle.socket_endpoint(),
                        ) else {
                            return ERR_EBADF;
                        };
                        read
                    } else {
                        if fd_entry.handle.pipe_is_write() {
                            return ERR_EBADF;
                        }
                        fd_entry.handle.pipe_index()
                    };
                    let mut kernel_buf = [0u8; 4096];
                    let read_size = core::cmp::min(count, 4096);

                    match crate::process::pipe::pipe_read(pipe_idx, &mut kernel_buf[..read_size]) {
                        crate::process::pipe::PipeResult::Ok(n) => {
                            crate::process::epoll::refresh_after_io(
                                fd_entry.handle,
                                sched.current_shared_process(),
                            );
                            sched.wake_linux_pipe(pipe_idx);
                            let is_linux = sched.current_process().is_linux_compat();
                            if let Err(error) = crate::memory::user::copy_to_process_bytes(
                                sched.current_process(),
                                hhdm,
                                frame.rsi,
                                &kernel_buf[..n],
                            ) {
                                return user_memory_failure_for(is_linux, error);
                            }
                            n as u64
                        }
                        crate::process::pipe::PipeResult::WouldBlock => {
                            crate::process::epoll::refresh_after_io(
                                fd_entry.handle,
                                sched.current_shared_process(),
                            );
                            let is_linux = sched.current_process().is_linux_compat();
                            let nonblocking = sched
                                .current_shared_process()
                                .fd_table
                                .status_flags(fd)
                                .unwrap_or(0)
                                & 0x800
                                != 0;
                            if dontwait || nonblocking {
                                if is_linux {
                                    linux_errno(11)
                                } else {
                                    EAGAIN
                                }
                            } else {
                                wait_pipe_io(frame, &mut sched, pipe_idx, false)
                            }
                        }
                        crate::process::pipe::PipeResult::Eof => 0,
                        crate::process::pipe::PipeResult::RightsPending => linux_errno(95),
                        crate::process::pipe::PipeResult::BrokenPipe => u64::MAX,
                    }
                } else if fd_entry.handle.is_tty_stdin() {
                    // fd0 wired to a TTY tab's kernel stdin ring. Drain locally —
                    // no IPC to tty_server, so no lock inversion with SCHEDULER.
                    if count == 0 {
                        return 0;
                    }
                    let tab = fd_entry.handle.tty_tab() as usize;
                    let mut kbuf = [0u8; 256];
                    let to_read = count.min(256);
                    let n = crate::process::tty_io::read_stdin(tab, &mut kbuf[..to_read]);
                    if n == 0 {
                        let is_linux = sched.current_process().is_linux_compat();
                        let nonblocking = dontwait
                            || sched
                                .current_shared_process()
                                .fd_table
                                .status_flags(fd)
                                .unwrap_or(0)
                                & sunlight_compat_linux::abi::O_NONBLOCK as u32
                                != 0;
                        if !nonblocking && sched.current_process().linux_state()
                            .is_some_and(|state| {
                                let term = &state.termios;
                                term.c_lflag & ICANON == 0
                                    && term.c_cc[VMIN] == 0 && term.c_cc[VTIME] == 0
                            })
                        {
                            // Immediate noncanonical reads have no minimum
                            // byte count and no timer. An empty drain is EOF
                            // for this read only; the TTY remains open.
                            return 0;
                        }
                        if !nonblocking {
                            // Input producers enqueue before taking SCHEDULER to wake
                            // sleepers. Keep the empty check and sleep registration
                            // under that lock, then retry the read after wakeup.
                            if is_linux {
                                sched.block_current_linux_poll(u64::MAX);
                            } else {
                                sched.block_current_tty_read(tab);
                            }
                            frame.rcx = frame.rcx.saturating_sub(2);
                            crate::sched::request_reschedule();
                            return frame.rax;
                        }
                        return if is_linux { linux_errno(11) } else { EAGAIN };
                    }
                    let is_linux = sched.current_process().is_linux_compat();
                    if let Err(error) = crate::memory::user::copy_to_process_bytes(
                        sched.current_process(),
                        hhdm,
                        frame.rsi,
                        &kbuf[..n],
                    ) {
                        return user_memory_failure_for(is_linux, error);
                    }
                    if is_linux
                        && option_env!("SUNLIGHT_INJECT_PHASE") == Some("yazi-phase1")
                        && sched.current_process().name_str() == "yazi"
                    {
                        use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};
                        static ARROW_STATE: AtomicU8 = AtomicU8::new(0);
                        static ARROW_SEEN: AtomicBool = AtomicBool::new(false);
                        let mut state = ARROW_STATE.load(Ordering::Relaxed);
                        for &byte in &kbuf[..n] {
                            state = match (state, byte) {
                                (_, 0x1b) => 1,
                                (1, b'[') => 2,
                                (2, b'B') => {
                                    if !ARROW_SEEN.swap(true, Ordering::Relaxed) {
                                        crate::serial_println!(
                                            "[HELIOS-YAZI] arrow-down read from tty"
                                        );
                                    }
                                    0
                                }
                                _ => 0,
                            };
                        }
                        ARROW_STATE.store(state, Ordering::Relaxed);
                    }
                    n as u64
                } else {
                    // Placeholder stdio fds (0/1/2): return EAGAIN for stdin, error for stdout/stderr
                    let is_linux = sched.current_process().is_linux_compat();
                    match fd {
                        0 => {
                            if is_linux {
                                linux_errno(11)
                            } else {
                                EAGAIN
                            }
                        }
                        _ => 0, // stdout/stderr: invalid for read, silent
                    }
                }
            } else {
                ERR_EBADF
            }
        }
        Err(error) => {
            crate::serial_println!("[SYSCALL] read fd={} ({:?})", fd, error);
            match error {
                crate::process::fd_table::FdError::InvalidFd => ERR_EBADF,
                _ => ERR_EACCES,
            }
        }
    }
}

/// Syscall: write (43)
/// rdi = fd
/// rsi = buf (user-space pointer)
/// rdx = count
fn sys_write(frame: &mut SyscallFrame) -> u64 {
    sys_write_with_nonblocking(frame, false)
}

fn sys_write_with_nonblocking(frame: &mut SyscallFrame, dontwait: bool) -> u64 {
    let (caller, cancelled, linux) = crate::sched::with_scheduler(|s| {
        let process = s.current_process();
        (crate::ipc::vfs_process_identity(process), process.foreground.cancel != 0, process.is_linux_compat())
    });
    // Do not re-read mutable userspace or turn a cancellation flag into a
    // false failure of an already accepted write.
    if let Some((token, epoch)) = crate::ipc::descriptor_continuation(
        caller, ::sunlight_ipc::vfs_rpc::file_transport::WRITE, None,
    ) {
        return service_file(frame, crate::ipc::FileOperation::Write {
            token, append: false, payload: &[],
        }, Some((caller, epoch)), None, move |_, completion| match completion.errno {
            0 => completion.result0,
            errno => service_errno_raw(errno, linux),
        });
    }
    if cancelled {
        return u64::MAX;
    }
    const EAGAIN: u64 = u64::MAX - 1;

    let fd = frame.rdi as i32;
    if frame.rdx > isize::MAX as u64 {
        return u64::MAX;
    }
    let count = frame.rdx as usize;
    if count == 0 {
        return 0;
    }

    if let Some((token, authority, rights, flags)) = service_fd_with_status(fd) {
        use ::sunlight_ipc::vfs_rpc::file_transport as api;
        if !rights.contains(crate::process::fd_table::CapRights::new(
            crate::process::fd_table::CapRights::WRITE,
        )) {
            return ERR_EACCES;
        }
        let length = count.min(api::IO_BYTES);
        let mut buffer = [0u8; api::IO_BYTES];
        let is_linux = {
            let sched = crate::sched::SCHEDULER.lock();
            let hhdm = VirtAddr::new(crate::HHDM_REQ.response().expect("no hhdm").offset);
            let is_linux = sched.current_process().is_linux_compat();
            if let Err(error) = crate::memory::user::copy_from_process_bytes(
                sched.current_process(),
                hhdm,
                frame.rsi,
                &mut buffer[..length],
            ) {
                return user_memory_failure_for(is_linux, error);
            }
            is_linux
        };
        return service_file(
            frame,
            crate::ipc::FileOperation::Write {
                token,
                append: flags & O_APPEND as u32 != 0,
                payload: &buffer[..length],
            },
            Some(authority),
            None,
            move |_frame, completion| {
                if completion.errno != 0 {
                    return service_errno_raw(completion.errno, is_linux);
                }
                completion.result0
            },
        );
    }

    let mut sched = crate::sched::SCHEDULER.lock();
    let hhdm = VirtAddr::new(crate::HHDM_REQ.response().expect("no hhdm").offset);

    // Check if fd is valid and has WRITE right
    match sched.current_shared_process().fd_table.check_rights(
        fd,
        crate::process::fd_table::CapRights::new(crate::process::fd_table::CapRights::WRITE),
    ) {
        Ok(()) => {
            if let Some(&fd_entry) = sched.current_shared_process().fd_table.get(fd) {
                if fd_entry.handle == crate::process::fd_table::FileHandle::NULL_DEVICE {
                    return count as u64;
                }
                if fd_entry.handle.is_inet_socket() {
                    return ERR_ENOTCONN;
                }
                if fd_entry.handle.is_eventfd() {
                    use crate::process::eventfd::{self, EventError, EFD_NONBLOCK};
                    if count != 8 {
                        return linux_errno(22);
                    }
                    let mut bytes = [0u8; 8];
                    let is_linux = sched.current_process().is_linux_compat();
                    if let Err(error) = crate::memory::user::copy_from_process_bytes(
                        sched.current_process(),
                        hhdm,
                        frame.rsi,
                        &mut bytes,
                    ) {
                        return user_memory_failure_for(is_linux, error);
                    }
                    let value = u64::from_ne_bytes(bytes);
                    let idx = fd_entry.handle.eventfd_index();
                    let nonblock = sched
                        .current_shared_process()
                        .fd_table
                        .status_flags(fd)
                        .unwrap_or(0)
                        & EFD_NONBLOCK
                        != 0;
                    match eventfd::write(idx, value) {
                        Ok(()) => {
                            trace_yazi_eventfd_io("write", fd, value);
                            crate::process::epoll::refresh_after_io(
                                fd_entry.handle,
                                sched.current_shared_process(),
                            );
                            sched.wake_linux_eventfd(idx);
                            8
                        }
                        Err(EventError::WouldBlock) if nonblock => linux_errno(11),
                        Err(EventError::WouldBlock) => {
                            wait_linux_eventfd(frame, &mut sched, idx, value, true)
                        }
                        Err(EventError::Invalid) => linux_errno(22),
                    }
                } else if fd_entry.handle.is_pipe() || fd_entry.handle.is_socket() {
                    let pipe_idx = if fd_entry.handle.is_socket() {
                        let Some((_, write)) = crate::process::pipe::socket_stream(
                            fd_entry.handle.socket_index(),
                            fd_entry.handle.socket_endpoint(),
                        ) else {
                            return ERR_EBADF;
                        };
                        write
                    } else {
                        if !fd_entry.handle.pipe_is_write() {
                            return ERR_EBADF;
                        }
                        fd_entry.handle.pipe_index()
                    };
                    let write_size = core::cmp::min(count, 4096);
                    let mut kernel_buf = [0u8; 4096];
                    let is_linux = sched.current_process().is_linux_compat();
                    if let Err(error) = crate::memory::user::copy_from_process_bytes(
                        sched.current_process(),
                        hhdm,
                        frame.rsi,
                        &mut kernel_buf[..write_size],
                    ) {
                        return user_memory_failure_for(is_linux, error);
                    }

                    match crate::process::pipe::pipe_write(pipe_idx, &kernel_buf[..write_size]) {
                        crate::process::pipe::PipeResult::Ok(n) => {
                            crate::process::epoll::refresh_after_io(
                                fd_entry.handle,
                                sched.current_shared_process(),
                            );
                            sched.wake_linux_pipe(pipe_idx);
                            n as u64
                        }
                        crate::process::pipe::PipeResult::WouldBlock => {
                            crate::process::epoll::refresh_after_io(
                                fd_entry.handle,
                                sched.current_shared_process(),
                            );
                            let nonblocking = sched
                                .current_shared_process()
                                .fd_table
                                .status_flags(fd)
                                .unwrap_or(0)
                                & 0x800
                                != 0;
                            if !dontwait && !nonblocking {
                                wait_pipe_io(frame, &mut sched, pipe_idx, true)
                            } else if sched.current_process().is_linux_compat() {
                                linux_errno(11)
                            } else {
                                EAGAIN
                            }
                        }
                        crate::process::pipe::PipeResult::BrokenPipe => {
                            if sched.current_process().is_linux_compat() {
                                linux_errno(32)
                            } else {
                                ERR_EPIPE
                            }
                        }
                        crate::process::pipe::PipeResult::Eof
                        | crate::process::pipe::PipeResult::RightsPending => u64::MAX,
                    }
                } else if fd_entry.handle.is_tty_stdout() {
                    // fd1 wired to a TTY tab's kernel stdout ring. tty_server
                    // drains it (TtyStdoutPull) and renders. No serial spam.
                    if count == 0 {
                        return 0;
                    }
                    let tab = fd_entry.handle.tty_tab() as usize;
                    let write_size = count.min(4096);
                    let mut kernel_buf = [0u8; 4096];
                    let is_linux = sched.current_process().is_linux_compat();
                    if let Err(error) = crate::memory::user::copy_from_process_bytes(
                        sched.current_process(),
                        hhdm,
                        frame.rsi,
                        &mut kernel_buf[..write_size],
                    ) {
                        return user_memory_failure_for(is_linux, error);
                    }
                    if is_linux
                        && core::str::from_utf8(&kernel_buf[..write_size])
                            .map(|text| text.contains("LINUX-PROBE"))
                            .unwrap_or(false)
                    {
                        if let Ok(text) = core::str::from_utf8(&kernel_buf[..write_size]) {
                            crate::serial_println!("[HELIOS-PROBE] {}", text.trim_end());
                        }
                    }
                    if option_env!("SUNLIGHT_INJECT_PHASE") == Some("yazi-phase1")
                        && YAZI_CONFIG_LOOKUP_SEEN.load(core::sync::atomic::Ordering::Relaxed)
                        && sched.current_process().name_str() == "yazi"
                    {
                        use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
                        static YAZI_TTY_TRACE_COUNT: AtomicUsize = AtomicUsize::new(0);
                        static YAZI_ALT_SCREEN: AtomicBool = AtomicBool::new(false);
                        static YAZI_FIRST_FRAME: AtomicBool = AtomicBool::new(false);
                        if let Ok(text) = core::str::from_utf8(&kernel_buf[..write_size]) {
                            if text.contains("\x1b[?1049h") {
                                YAZI_ALT_SCREEN.store(true, Ordering::Relaxed);
                            }
                            // A clear-screen escape alone is not a render.
                            // A positioned frame with the normal-mode status
                            // bar confirms that the app has rendered content.
                            if YAZI_ALT_SCREEN.load(Ordering::Relaxed)
                                && text.contains("\x1b[1;1H")
                                && text.contains(" NOR ")
                                && !YAZI_FIRST_FRAME.swap(true, Ordering::Relaxed)
                            {
                                crate::serial_println!("[HELIOS-YAZI] first render confirmed");
                            }
                            if YAZI_TTY_TRACE_COUNT.fetch_add(1, Ordering::Relaxed) < 16 {
                                crate::serial_println!(
                                    "[HELIOS-YAZI-TTY] tid={} {:?}",
                                    sched.current_process().pid,
                                    text
                                );
                            }
                        }
                    }
                    let written =
                        crate::process::tty_io::write_stdout(tab, &kernel_buf[..write_size]);
                    if sched.current_process().name_str() == "yazi" {
                        if written < write_size {
                            crate::serial_println!(
                                "[HELIOS-YAZI-OUTPUT] short write tid={} fd={} tab={} requested={} written={}",
                                sched.current_process().pid, fd, tab, write_size, written
                            );
                        }
                        if fd == 2 {
                            if let Ok(text) = core::str::from_utf8(&kernel_buf[..write_size]) {
                                crate::serial_println!("[HELIOS-YAZI-STDERR] {:?}", text);
                            }
                        }
                    }
                    if written == 0 {
                        let nonblocking = sched
                            .current_shared_process()
                            .fd_table
                            .status_flags(fd)
                            .unwrap_or(0)
                            & 0x800
                            != 0;
                        if !dontwait && !nonblocking {
                            sched.block_current_tty_write(tab);
                            frame.rcx = frame.rcx.saturating_sub(2);
                            crate::sched::request_reschedule();
                            // Re-enter the original write, as for native pipes.
                            frame.rax
                        } else if is_linux {
                            linux_errno(11)
                        } else {
                            EAGAIN
                        }
                    } else {
                        written as u64
                    }
                } else {
                    // Handle stdin/stdout/stderr specially
                    match fd {
                        1 | 2 => {
                            // stdout/stderr: write to serial
                            if frame.rsi == 0 {
                                return u64::MAX;
                            }
                            let mut bytes = [0u8; 256];
                            let copy_len = count.min(bytes.len());
                            let is_linux = sched.current_process().is_linux_compat();
                            if let Err(error) = crate::memory::user::copy_from_process_bytes(
                                sched.current_process(),
                                hhdm,
                                frame.rsi,
                                &mut bytes[..copy_len],
                            ) {
                                return user_memory_failure_for(is_linux, error);
                            }
                            if let Ok(s) = core::str::from_utf8(&bytes[..copy_len]) {
                                #[cfg(all(debug_assertions, feature = "thread_admission_test"))]
                                if let Some(result) = crate::sched::t2_fixture::query(s) {
                                    return result;
                                }
                                crate::serial_println!("{}", s);
                            }
                            copy_len as u64
                        }
                        _ => 0,
                    }
                }
            } else {
                u64::MAX
            }
        }
        Err(error) => {
            crate::serial_println!("[SYSCALL] write fd={} ({:?})", fd, error);
            match error {
                crate::process::fd_table::FdError::InvalidFd => ERR_EBADF,
                _ => ERR_EACCES,
            }
        }
    }
}

/// Syscall: lseek (44)
/// rdi = fd, rsi = offset (i64), rdx = whence (0=SET 1=CUR 2=END)
fn sys_lseek(frame: &mut SyscallFrame) -> u64 {

    let fd = frame.rdi as i32;
    let offset = frame.rsi as i64;
    let whence = frame.rdx as i32;

    if let Some((token, authority, _rights)) = service_fd(fd) {
        let is_linux = current_is_linux();
        if !(0..=2).contains(&whence) {
            return if is_linux {
                linux_errno(sunlight_compat_linux::abi::EINVAL as u64)
            } else {
                u64::MAX
            };
        }
        return service_file(
            frame,
            crate::ipc::FileOperation::Seek {
                token,
                whence: whence as u64,
                offset,
            },
            Some(authority),
            None,
            move |_frame, completion| {
                if completion.errno != 0 {
                    return service_errno_raw(completion.errno, is_linux);
                }
                completion.result0
            },
        );
    }

    let mut sched = crate::sched::SCHEDULER.lock();

    if let Some(result) = procfs::seek(&mut sched, fd, offset, whence) {
        return procfs::native_result(result);
    }

    unsupported_descriptor_io(&sched, fd)
}

fn unsupported_descriptor_io(sched: &crate::sched::Scheduler, fd: i32) -> u64 {
    let linux = sched.current_process().is_linux_compat();
    match sched.current_shared_process().fd_table.get(fd) {
        Some(_) if linux => linux_errno(sunlight_compat_linux::abi::ESPIPE as u64),
        Some(_) => u64::MAX,
        None if linux => linux_errno(sunlight_compat_linux::abi::EBADF as u64),
        None => ERR_EBADF,
    }
}

fn sys_dup(frame: &mut SyscallFrame) -> u64 {
    let fd = frame.rdi as i32;
    let mut sched = crate::sched::SCHEDULER.lock();
    match sched.current_shared_process_mut().fd_table.dup(fd) {
        Ok(new_fd) => new_fd as u64,
        Err(_) => ERR_EBADF,
    }
}

fn sys_dup2(frame: &mut SyscallFrame) -> u64 {
    let old_fd = frame.rdi as i32;
    let new_fd = frame.rsi as i32;
    let mut sched = crate::sched::SCHEDULER.lock();
    let process = sched.current_shared_process_mut();
    invalidate_replaced_fd(process, old_fd, new_fd);
    match process.fd_table.dup2(old_fd, new_fd) {
        Ok(result) => {
            // The displaced descriptor belonged to this table, so name its
            // owner exactly as OPEN and close do.
            let caller = crate::ipc::shared_descriptor_caller(&sched);
            drop(sched);
            if let Some(handle) = result.displaced {
                close_file_handle(handle);
            }
            if let (Some((token, epoch)), Some(caller)) = (result.service_close, caller) {
                // The displaced descriptor is already gone; publish the close
                // without parking so a re-executed dup2 cannot resend it.
                let mut sched = crate::sched::SCHEDULER.lock();
                let caps = crate::capability::CAP_BROKER.lock();
                crate::ipc::close_vfs_service_descriptor(caller, token, epoch, &mut sched, &caps);
            }
            result.fd as u64
        }
        Err(_) => ERR_EBADF,
    }
}

/// A registration is keyed by fd number, so it cannot survive a descriptor
/// replacement: it would report the readiness of whatever object the number
/// was rebound to, under the old registration token and `event.data`. With a
/// userspace transport attachment that still names the replaced endpoint, it
/// would even deliver the replaced endpoint's readiness. Descriptor
/// replacement therefore ends the target's registrations, exactly as close
/// does. Validation mirrors `FdTable::dup2`, so an invalid source, an invalid
/// target or `old_fd == new_fd` leaves the target untouched.
fn invalidate_replaced_fd(process: &crate::process::Process, old_fd: i32, new_fd: i32) {
    if old_fd == new_fd || !(0..256).contains(&new_fd) {
        return;
    }
    if process.fd_table.get(old_fd).is_none() {
        return;
    }
    crate::process::epoll::detach_fd(new_fd, process);
}

/// Syscall: pipe (47)
/// rdi = pointer to int[2] array for (read_fd, write_fd)
fn sys_pipe(frame: &mut SyscallFrame) -> u64 {
    if crate::memory::user::validate_current_write(frame.rdi, 8).is_err() {
        return u64::MAX; // EFAULT
    }

    let mut sched = crate::sched::SCHEDULER.lock();
    let mut pmm = crate::PMM.lock();

    match crate::process::pipe::create_pipe(&mut pmm, &mut sched) {
        Ok((read_fd, write_fd)) => {
            let mut output = [0u8; 8];
            output[..4].copy_from_slice(&read_fd.to_ne_bytes());
            output[4..].copy_from_slice(&write_fd.to_ne_bytes());
            let process = sched.current_process();
            let hhdm = VirtAddr::new(crate::HHDM_REQ.response().expect("no hhdm").offset);
            if crate::memory::user::copy_to_process_bytes(process, hhdm, frame.rdi, &output)
                .is_err()
            {
                abandon_process_fds(&mut sched, [read_fd, write_fd]);
                return u64::MAX;
            }
            0 // Success
        }
        Err(_) => u64::MAX,
    }
}

/// Syscall: fstat (48)
/// rdi = fd, rsi = pointer to stat buffer in user space.
///
/// For native SunlightOS processes: 24-byte custom layout
///   [0..8]  size u64, [8..12] uid u32, [12..16] gid u32,
///   [16..18] mode u16, [18] file_type u8, [19] pad, [20..24] nlinks u32.
///
/// For Linux-compat processes: standard Linux x86_64 struct stat (144 bytes)
///   [0..8]   st_dev, [8..16] st_ino, [16..24] st_nlink,
///   [24..28] st_mode, [28..32] st_uid, [32..36] st_gid, [36..40] __pad0,
///   [40..48] st_rdev, [48..56] st_size, [56..64] st_blksize, [64..72] st_blocks,
///   [72..120] timestamps (atim/mtim/ctim), [120..144] __unused
fn is_null_device_fd(fd: i32) -> bool {
    crate::sched::with_scheduler(|sched| {
        sched.current_shared_process().fd_table.get(fd).is_some_and(|entry| {
            entry.handle == crate::process::fd_table::FileHandle::NULL_DEVICE
        })
    })
}

fn linux_null_stat(buf: u64) -> u64 {
    let mut record = [0u8; 144];
    record[8..16].copy_from_slice(&synthetic_ino("/dev/null").to_le_bytes());
    record[16..24].copy_from_slice(&1u64.to_le_bytes());
    record[24..28].copy_from_slice(&0o020666u32.to_le_bytes());
    record[40..48].copy_from_slice(&0x103u64.to_le_bytes());
    record[56..64].copy_from_slice(&4096u64.to_le_bytes());
    copy_to_user(buf, &record).map_or_else(|_| linux_errno(14), |_| 0)
}

fn sys_fstat(frame: &mut SyscallFrame) -> u64 {
    sys_fstat_with_times(frame, false)
}

fn sys_fstat_with_times(frame: &mut SyscallFrame, timestamps: bool) -> u64 {
    let fd = frame.rdi as i32;
    let buf_ptr = frame.rsi;

    if current_is_linux() && is_null_device_fd(fd) {
        return linux_null_stat(buf_ptr);
    }
    if let Some(result) = procfs::fstat(fd, buf_ptr) {
        return procfs::native_result(result);
    }

    if let Some((token, authority, rights)) = service_fd(fd) {
        use ::sunlight_ipc::vfs_rpc::file_transport as api;
        let is_linux = current_is_linux();
        if !rights.contains(crate::process::fd_table::CapRights::new(
            crate::process::fd_table::CapRights::FSTAT,
        )) {
            return service_errno_raw(13, is_linux);
        }
        return service_file(
            frame,
            crate::ipc::FileOperation::Stat { token },
            Some(authority),
            None,
            move |frame, completion| {
                if completion.errno != 0 {
                    return service_errno_raw(completion.errno, is_linux);
                }
                if completion.payload.len() != api::STAT_BYTES {
                    return service_errno_raw(5, is_linux);
                }
                if is_linux {
                    let mut native = [0u8; api::STAT_BYTES];
                    native.copy_from_slice(&completion.payload);
                    let record = fill_linux_stat_from_native(&native, token);
                    match copy_to_user(frame.rsi, &record) {
                        Ok(()) => 0,
                        Err(error) => error,
                    }
                } else {
                    let length = if timestamps { api::STAT_BYTES } else { api::NATIVE_STAT_BYTES };
                    match copy_to_user(frame.rsi, &completion.payload[..length]) {
                        Ok(()) => 0,
                        Err(error) => error,
                    }
                }
            },
        );
    }

    crate::sched::with_scheduler(|sched| unsupported_descriptor_io(sched, fd))
}

/// Syscall: fcntl (49)
/// rdi = fd, rsi = cmd, rdx = arg
///
/// Minimal implementation covering the commands musl/libc issue during
/// startup and stdio setup. Returning -1 for everything (as the old stub
/// did) made `read_to_string` and friends believe the descriptor was
/// broken, so files appeared empty.
fn sys_fcntl(frame: &mut SyscallFrame) -> u64 {
    use sunlight_compat_linux::abi::{
        FD_CLOEXEC, F_DUPFD, F_DUPFD_CLOEXEC, F_GETFD, F_GETFL, F_SETFD, F_SETFL, O_CLOEXEC,
    };

    let fd = frame.rdi as i32;
    let cmd = frame.rsi;
    let arg = frame.rdx;

    let mut sched = crate::sched::SCHEDULER.lock();
    let proc = sched.current_shared_process_mut();

    let open_flags = match proc.fd_table.get(fd) {
        Some(desc) => desc.flags,
        None => return ERR_EBADF,
    };

    match cmd {
        F_GETFD => {
            if open_flags as u64 & O_CLOEXEC != 0 {
                FD_CLOEXEC
            } else {
                0
            }
        }
        F_SETFD => {
            let Some(entry) = proc.fd_table.get_mut(fd) else {
                return ERR_EBADF;
            };
            if arg & FD_CLOEXEC != 0 {
                entry.flags |= O_CLOEXEC as u32;
            } else {
                entry.flags &= !(O_CLOEXEC as u32);
            }
            0
        }
        1033 | 1034 if proc.is_linux_compat() => {
            match proc.fd_table.get(fd).unwrap().memfd_seals((cmd == 1033).then_some(arg as u32)) {
                Ok(value) => value as u64,
                Err(error) => linux_errno(error as u64),
            }
        }
        F_GETFL => proc.fd_table.status_flags(fd).unwrap_or(0) as u64,
        F_SETFL => {
            // Access mode and other creation flags are immutable via F_SETFL.
            const STATUS_MASK: u32 = (sunlight_compat_linux::abi::O_APPEND
                | sunlight_compat_linux::abi::O_NONBLOCK)
                as u32;
            let current = proc.fd_table.status_flags(fd).unwrap_or(0);
            let _ = proc
                .fd_table
                .set_status_flags(fd, (current & !STATUS_MASK) | (arg as u32 & STATUS_MASK));
            0
        }
        F_DUPFD | F_DUPFD_CLOEXEC => {
            let min_fd = arg as i32;
            let cloexec = cmd == F_DUPFD_CLOEXEC;
            match proc.fd_table.dup_from(fd, min_fd, cloexec) {
                Ok(new_fd) => new_fd as u64,
                Err(crate::process::fd_table::FdError::NoSlots) => {
                    if proc.is_linux_compat() {
                        linux_errno(sunlight_compat_linux::abi::EMFILE as u64)
                    } else {
                        u64::MAX
                    }
                }
                Err(_) => ERR_EBADF,
            }
        }
        other => {
            crate::serial_println!("[SYSCALL] fcntl: unsupported cmd={} (fd={})", other, fd);
            ERR_EINVAL
        }
    }
}

// ---------------------------------------------------------------------------
// Phase 4.1: Memory management syscalls
// ---------------------------------------------------------------------------

/// Syscall: mmap (50)
/// rdi = addr (hint, 0 = kernel chooses)
/// rsi = length
/// rdx = prot (PROT_READ | PROT_WRITE | PROT_EXEC)
/// r10 = flags (MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED)
/// r8 = fd (-1 for anonymous)
/// r9 = offset
fn sys_mmap(frame: &mut SyscallFrame) -> u64 {
    mmap_with_flags(frame, frame.r10 as u32)
}

fn mmap_with_flags(frame: &mut SyscallFrame, flags: u32) -> u64 {
    let addr = frame.rdi;
    let length = frame.rsi;
    let prot = frame.rdx as u32;
    let fd = frame.r8 as i32;
    let offset = frame.r9;

    #[cfg(any(feature = "vfs_c2j3a_candidate", all(debug_assertions, feature = "vfs_service_private_mmap")))]
    if flags & crate::process::mmap::MAP_ANONYMOUS == 0 {
        if let Some((linux, result)) = crate::process::mmap::service::step_if_owned([
            addr, length, prot as u64, flags as u64, fd as u64, offset,
        ]) {
            return match result {
                Ok(Some(mapped)) => mapped,
                Ok(None) => {
                    frame.rcx = frame.rcx.saturating_sub(2);
                    crate::sched::request_reschedule_after_sysret();
                    frame.rax
                }
                Err(error) => {
                    crate::serial_println!("[VFS-D2A] mmap rejected {:?}", error);
                    mmap_syscall_error(linux, error)
                }
            };
        }
    }

    let pty_lock_start = if option_env!("SUNLIGHT_PTY_TRACE") == Some("1") {
        now_ns()
    } else {
        0
    };
    let mut sched = crate::sched::SCHEDULER.lock();
    let pty_lock_acquired = if pty_lock_start != 0 { now_ns() } else { 0 };
    let mut pmm = crate::PMM.lock();
    let pty_memory_before = if pty_lock_start != 0 {
        Some((pmm.free_page_count(), crate::memory::swap::diagnostics()))
    } else {
        None
    };

    #[cfg(all(debug_assertions, feature = "helios_runtime_mmap"))]
    let before = mmap_probe_snapshot(&sched, &pmm, sched.current_memory_owner().mmap_next);
    let provider = option_env!("SUNLIGHT_QT18_CENSUS") == Some("1")
        && flags & crate::process::mmap::MAP_NATIVE_THREAD != 0
        && length == 128 * 4096 && sched.current_process().name.starts_with(b"vfs_server\0");
    let owned_before = provider.then(|| pmm.owned_frame_count(sched.current_memory_owner().pid as u32));
    let result = crate::process::mmap::sys_mmap(
        addr,
        length,
        prot,
        flags,
        fd,
        offset,
        &mut *pmm,
        &mut *sched,
    );
    if let (Some(before), Ok(base)) = (owned_before, result.as_ref()) {
        let after = pmm.owned_frame_count(sched.current_memory_owner().pid as u32);
        crate::serial_println!("[RUNTIME-PMM] map base={base:#x} owned_before={before} owned_after={after}");
    }
    #[cfg(all(debug_assertions, feature = "helios_runtime_mmap"))]
    if let Some(before) = before {
        let after = mmap_probe_snapshot(&sched, &pmm, result.as_ref().copied().unwrap_or(addr));
        crate::serial_println!(
            "[ANON-MMAP-VM] pid={} op=map ok={} before={:?} after={:?}",
            sched.current_process().pid, result.is_ok(), before, after.unwrap()
        );
        if let Ok(base) = result {
            let region = sched.current_memory_owner().address_space.lookup_region(base);
            if let Some(region) = region {
                crate::serial_println!(
                    "[ANON-MMAP-SPAN] pid={} requested={} effective={}",
                    sched.current_process().pid, length, region.end - base
                );
            }
        }
    }
    if pty_lock_start != 0 {
        let (free, before) = pty_memory_before.unwrap();
        let after = crate::memory::swap::diagnostics();
        debug_assert!(
            after.pages_reclaimed.saturating_sub(before.pages_reclaimed)
                <= crate::memory::swap::MAX_DIRECT_RECLAIM_PAGES as u64,
            "mmap exceeded its direct-reclaim budget"
        );
        crate::ipc::trace_pty_operation(
            &sched,
            "mmap",
            pty_lock_acquired.saturating_sub(pty_lock_start),
            now_ns().saturating_sub(pty_lock_acquired),
            [
                free as u64,
                pmm.free_page_count() as u64,
                after.candidate_scans.saturating_sub(before.candidate_scans),
                after.pages_reclaimed.saturating_sub(before.pages_reclaimed),
                after
                    .watermark_activations
                    .saturating_sub(before.watermark_activations),
            ],
        );
    }
    match result {
        Ok(mapped_addr) => {
            crate::serial_println!(
                "[SYSCALL] mmap({:#x}, {:#x}) -> {:#x}",
                addr,
                length,
                mapped_addr
            );
            mapped_addr
        }
        Err(error) => {
            let pid = sched.current_process().pid;
            let linux_compat = sched.current_process().is_linux_compat();
            let region_count = sched.current_process().address_space.region_count();
            let free_frames = pmm.free_page_count();
            let heap_free = crate::memory::heap::heap_stats().free;
            crate::serial_println!(
                "[SYSCALL] mmap failed pid={} addr={:#x} len={:#x} prot={:#x} flags={:#x} fd={} offset={:#x} error={:?} regions={} free_frames={} heap_free={}",
                pid,
                addr,
                length,
                prot,
                flags,
                fd,
                offset,
                error,
                region_count,
                free_frames,
                heap_free
            );
            mmap_syscall_error(linux_compat, error)
        }
    }
}

fn mmap_syscall_error(linux_compat: bool, error: crate::process::mmap::MmapError) -> u64 {
    use crate::process::mmap::MmapError;
    if !linux_compat {
        return u64::MAX;
    }
    linux_errno(match error {
        MmapError::BadFd => 9,
        MmapError::FileIo => 5,
        MmapError::Unsupported => 19,
        MmapError::PermissionDenied => 13,
        MmapError::NoMemory => 12,
        MmapError::AlreadyMapped => 17,
        MmapError::Protected => 1,
        _ => 22,
    })
}

/// Syscall: munmap (51)
/// rdi = addr
/// rsi = length
fn sys_munmap(frame: &mut SyscallFrame) -> u64 {
    let addr = frame.rdi;
    let length = frame.rsi;

    #[cfg(feature = "zram_pressure_test")]
    let pressure_started = now_ns();
    let mut sched = crate::sched::SCHEDULER.lock();
    #[cfg(feature = "zram_pressure_test")]
    let pressure_acquired = now_ns();
    let linux_compat = sched.current_process().is_linux_compat();
    let mut pmm = crate::PMM.lock();
    #[cfg(feature = "zram_pressure_test")]
    let pressure_pmm_acquired = now_ns();
    #[cfg(all(debug_assertions, feature = "helios_runtime_mmap"))]
    let before = mmap_probe_snapshot(&sched, &pmm, addr);
    let provider = option_env!("SUNLIGHT_QT18_CENSUS") == Some("1")
        && length == 128 * 4096 && sched.current_process().name.starts_with(b"vfs_server\0");
    let owned_before = provider.then(|| pmm.owned_frame_count(sched.current_memory_owner().pid as u32));
    let result = crate::process::mmap::sys_munmap(addr, length, &mut pmm, &mut sched);
    if let (Some(before), Ok(())) = (owned_before, result.as_ref()) {
        let after = pmm.owned_frame_count(sched.current_memory_owner().pid as u32);
        crate::serial_println!("[RUNTIME-PMM] unmap base={addr:#x} owned_before={before} owned_after={after}");
    }
    #[cfg(all(debug_assertions, feature = "helios_runtime_mmap"))]
    if let Some(before) = before {
        crate::serial_println!(
            "[ANON-MMAP-VM] pid={} op=unmap ok={} before={:?} after={:?}",
            sched.current_process().pid, result.is_ok(), before,
            mmap_probe_snapshot(&sched, &pmm, addr).unwrap()
        );
    }
    #[cfg(feature = "zram_pressure_test")]
    let pressure_released = now_ns();
    drop(pmm);
    drop(sched);

    #[cfg(feature = "zram_pressure_test")]
    if length >= 1024 * 1024 {
        crate::serial_println!(
            "[PRESSURE-UNMAP] bytes={} wait={} hold={} pmm_wait={} pmm_hold={}",
            length,
            pressure_acquired.saturating_sub(pressure_started),
            pressure_released.saturating_sub(pressure_acquired),
            pressure_pmm_acquired.saturating_sub(pressure_acquired),
            pressure_released.saturating_sub(pressure_pmm_acquired),
        );
    }

    match result {
        Ok(()) => 0,
        Err(error) if linux_compat => {
            linux_errno(crate::process::mmap::munmap_linux_errno(error) as u64)
        }
        Err(_) => u64::MAX,
    }
}

/// Syscall: mprotect (52)
/// rdi = addr
/// rsi = length
/// rdx = prot (PROT_READ | PROT_WRITE | PROT_EXEC)
fn sys_mprotect(frame: &mut SyscallFrame) -> u64 {
    let addr = frame.rdi;
    let length = frame.rsi;
    let prot = frame.rdx as u32;

    let mut sched = crate::sched::SCHEDULER.lock();
    let linux_compat = sched.current_process().is_linux_compat();
    let pmm = crate::PMM.lock();
    #[cfg(all(debug_assertions, feature = "helios_runtime_mmap"))]
    let before = mmap_probe_snapshot(&sched, &pmm, addr);
    let result = crate::process::mmap::sys_mprotect(addr, length, prot, &pmm, &mut sched);
    #[cfg(all(debug_assertions, feature = "helios_runtime_mmap"))]
    if let Some(before) = before {
        crate::serial_println!(
            "[ANON-MMAP-VM] pid={} op=protect ok={} before={:?} after={:?}",
            sched.current_process().pid, result.is_ok(), before,
            mmap_probe_snapshot(&sched, &pmm, addr).unwrap()
        );
    }
    drop(pmm);
    drop(sched);

    match result {
        Ok(()) => 0,
        Err(error) if linux_compat => {
            linux_errno(crate::process::mmap::mprotect_linux_errno(error) as u64)
        }
        Err(_) => u64::MAX,
    }
}

#[cfg(all(debug_assertions, feature = "helios_runtime_mmap"))]
fn mmap_probe_snapshot(
    sched: &crate::sched::Scheduler,
    pmm: &crate::memory::pmm::PhysicalMemoryManager,
    addr: u64,
) -> Option<(usize, usize, Option<(bool, bool, bool)>, Option<(bool, bool, bool)>)> {
    use x86_64::structures::paging::{Page, PageTableFlags as Flags, Size4KiB};
    use x86_64::VirtAddr;

    if sched.current_process().name_str() != "mmap-probe" {
        return None;
    }
    let space = &sched.current_memory_owner().address_space;
    let region = space.lookup_region(addr).map(|region| {
        let prot = region.protection;
        (prot.readable(), prot.writable(), prot.executable())
    });
    let hhdm = VirtAddr::new(crate::HHDM_REQ.response().unwrap().offset);
    let leaf = VirtAddr::try_new(addr).ok().and_then(|addr| {
        let page = Page::<Size4KiB>::containing_address(addr);
        unsafe { space.lookup_entry(page, hhdm) }.map(|(_, flags)| {
            (flags.contains(Flags::USER_ACCESSIBLE), flags.contains(Flags::WRITABLE),
             !flags.contains(Flags::NO_EXECUTE))
        })
    });
    Some((pmm.free_page_count(), space.region_count(), region, leaf))
}

/// Syscall: mremap (53)
/// rdi = old_addr
/// rsi = old_size
/// rdx = new_size
/// r10 = flags
fn sys_mremap(frame: &mut SyscallFrame) -> u64 {
    let old_addr = frame.rdi;
    let old_size = frame.rsi;
    let new_size = frame.rdx;
    let flags = frame.r10 as u32;

    match crate::process::mmap::sys_mremap(old_addr, old_size, new_size, flags) {
        Ok(addr) => addr,
        Err(_) => u64::MAX,
    }
}

// ---------------------------------------------------------------------------
// Phase 4.3: Signal handling syscalls
// ---------------------------------------------------------------------------

/// Syscall: sigaction (70)
/// rdi = signal number
/// rsi = pointer to new sigaction
/// rdx = pointer to old sigaction
fn sys_sigaction(_frame: &mut SyscallFrame) -> u64 {
    crate::serial_println!("[SYSCALL] sigaction requested");
    u64::MAX
}

/// Syscall: sigprocmask (71)
/// rdi = how (SIG_BLOCK, SIG_UNBLOCK, SIG_SETMASK)
/// rsi = pointer to new mask
/// rdx = pointer to old mask
fn sys_sigprocmask(_frame: &mut SyscallFrame) -> u64 {
    crate::serial_println!("[SYSCALL] sigprocmask requested");
    u64::MAX
}

/// Syscall: kill (72)
/// rdi = pid
/// rsi = signal number
fn sys_kill(frame: &mut SyscallFrame) -> u64 {
    let pid = frame.rdi as usize;
    let sig = frame.rsi as u32;

    if pid == 0 {
        return u64::MAX;
    }
    if sig == 0 {
        return crate::sched::SCHEDULER.lock().processes.iter().any(|p| {
            p.pid == pid && !matches!(p.state, ProcessState::Finished | ProcessState::Reaped)
        }) as u64;
    }

    let Some(signal) = crate::process::signal::Signal::try_from_u32(sig) else {
        return u64::MAX;
    };
    // Select the extension explicitly: legacy kill(pid, sig) leaves rdx
    // unspecified. Valid legacy signal arguments occupy only the low 32 bits.
    let expected = if frame.rsi & ::sunlight_ipc::demand::KILL_GENERATION_FLAG != 0 {
        if frame.rdx == 0 || !sched::with_scheduler(|s| s.active_manager(s.current_process())) {
            return u64::MAX;
        }
        Some(frame.rdx)
    } else {
        None
    };
    match send_signal_generation(pid, signal, expected, false) {
        Ok(()) => 0,
        Err(()) => u64::MAX,
    }
}

/// Syscall: pause (73)
/// Sleep until a signal is delivered
fn sys_pause() -> u64 {
    crate::serial_println!("[SYSCALL] pause requested");
    u64::MAX
}

/// Syscall: sigreturn (74)
/// Return from signal handler
fn sys_sigreturn(_frame: &mut SyscallFrame) -> u64 {
    crate::serial_println!("[SYSCALL] sigreturn requested");
    u64::MAX
}

/// Syscall: net_tx (90) — Phase 3.4 frame proxy.
/// rdi = user pointer to a raw Ethernet frame, rsi = frame length.
/// Restricted to net_server (gated by process name; pid is no longer fixed
/// since init launches it after timer_server), which holds the network capability.
/// Returns 1 on success, 0 on failure (no device / send error), u64::MAX
/// if the calling process is not authorized or the buffer is invalid.
fn sys_net_tx(frame: &mut SyscallFrame) -> u64 {
    const MAX_FRAME: usize = 1514;

    let len = (frame.rsi as usize).min(MAX_FRAME);

    if crate::sched::SCHEDULER.lock().current_process().name_str() != "net_server" {
        return u64::MAX;
    }
    let mut kernel_buf = [0u8; MAX_FRAME];
    if let Err(error) = copy_from_user(frame.rdi, &mut kernel_buf[..len]) {
        return error;
    }

    let mut dev = crate::ACTIVE_NET_DEVICE.lock();
    let Some(device) = dev.as_mut() else {
        return 0;
    };
    if len < 14 || kernel_buf[6..12] != device.mac() {
        crate::serial_println!("[NET] TX rejected: frame source MAC does not match active backend");
        return 0;
    }
    let before = device.counters();
    let backend_kind = device.kind();
    // SAFETY: ACTIVE_NET_DEVICE holds the sole Layer-2 backend, initialized once at
    // boot with valid ring-0 mapped queues; the mutex serializes access.
    let result = match unsafe { device.send(&kernel_buf[..len]) } {
        Ok(()) => 1,
        Err(_) => 0,
    };
    crate::telemetry::record_net_tx(len as u64);
    let after = device.counters();
    if backend_kind == sunlight_net::NetworkBackendKind::Vmxnet3
        && before.tx_submitted == 0
        && after.tx_submitted != 0
    {
        crate::serial_println!("[VMXNET3] first TX frame submitted");
        if let Some(desc) = device.first_tx_descriptor() {
            crate::serial_println!(
                "[VMXNET3] TX desc index={} dma={:#x} len={} flags={:#x} gen={} producer={}",
                desc.index,
                desc.dma_address,
                desc.length,
                desc.flags,
                desc.generation,
                desc.producer
            );
        }
    }
    match dhcp_message_type(&kernel_buf[..len]) {
        Some(1) => {
            let count = DHCP_DISCOVERS.fetch_add(1, core::sync::atomic::Ordering::Relaxed) + 1;
            crate::serial_println!("[DHCP] discover sent");
            if count <= 3 {
                crate::serial_println!(
                    "[DHCP] tx summary src={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} dst={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x} ethertype=0x0800 udp=68->67 len={}",
                    kernel_buf[6], kernel_buf[7], kernel_buf[8], kernel_buf[9],
                    kernel_buf[10], kernel_buf[11], kernel_buf[0], kernel_buf[1],
                    kernel_buf[2], kernel_buf[3], kernel_buf[4], kernel_buf[5], len
                );
            }
        }
        Some(3) => {
            DHCP_REQUESTS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
            crate::serial_println!("[DHCP] request sent");
        }
        _ => {}
    }
    result
}

/// Syscall: net_rx (91) — Phase 3.4 frame proxy.
/// rdi = user pointer to a buffer, rsi = buffer capacity.
/// Restricted to net_server (gated by process name). Returns the number of bytes copied
/// (0 if no frame is pending or the device is absent), or u64::MAX if the
/// calling process is not authorized or the buffer is invalid.
fn sys_net_rx(frame: &mut SyscallFrame) -> u64 {
    const MAX_FRAME: usize = 1514;

    let cap = (frame.rsi as usize).min(MAX_FRAME);

    if crate::sched::SCHEDULER.lock().current_process().name_str() != "net_server" {
        return u64::MAX;
    }
    if let Err(error) = crate::memory::user::validate_current_write(frame.rdi, cap) {
        return user_memory_failure(error);
    }

    let mut kernel_buf = [0u8; MAX_FRAME];
    let (n, backend_kind, before, after, first_rx) = {
        let mut dev = crate::ACTIVE_NET_DEVICE.lock();
        match dev.as_mut() {
            // SAFETY: see sys_net_tx — single NIC backend, mutex-serialized.
            Some(d) => {
                let before = d.counters();
                let n = unsafe { d.recv(&mut kernel_buf) };
                (n, Some(d.kind()), before, d.counters(), d.first_rx())
            }
            None => (
                0,
                None,
                sunlight_net::NetDeviceCounters::default(),
                sunlight_net::NetDeviceCounters::default(),
                None,
            ),
        }
    };
    if backend_kind == Some(sunlight_net::NetworkBackendKind::Vmxnet3) {
        if before.tx_completed == 0 && after.tx_completed != 0 {
            crate::serial_println!("[VMXNET3] first TX completion");
        }
        if before.rx_completed == 0 && after.rx_completed != 0 {
            crate::serial_println!("[VMXNET3] first RX completion");
        }
        if after.polls != 0
            && after.polls % 1024 == 0
            && !DHCP_ACK_SEEN.load(core::sync::atomic::Ordering::Relaxed)
        {
            crate::serial_println!(
                "[VMXNET3] tx_submitted={} tx_completed={} rx_completed={} rx_delivered={} irq={} polls={}",
                after.tx_submitted, after.tx_completed, after.rx_completed,
                after.rx_delivered, after.interrupts, after.polls
            );
        }
    }
    let n = n.min(cap);
    if n > 0 {
        if let Err(error) = copy_to_user(frame.rdi, &kernel_buf[..n]) {
            return error;
        }
        crate::telemetry::record_net_rx(n as u64);
        if backend_kind == Some(sunlight_net::NetworkBackendKind::Vmxnet3)
            && before.rx_delivered == 0
            && after.rx_delivered != 0
        {
            if let Some((length, ethertype)) = first_rx {
                crate::serial_println!(
                    "[VMXNET3] first RX frame length={} ethertype={:#06x}",
                    length,
                    ethertype
                );
            }
            crate::serial_println!("[NET] first VMXNET3 frame delivered to frame proxy");
        }
        match dhcp_message_type(&kernel_buf[..n]) {
            Some(2) => {
                DHCP_OFFERS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                crate::serial_println!("[DHCP] offer received");
            }
            Some(5) => {
                DHCP_ACKS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
                DHCP_ACK_SEEN.store(true, core::sync::atomic::Ordering::Relaxed);
                crate::serial_println!("[DHCP] ACK received");
            }
            _ => {}
        }
    }
    n as u64
}

fn sys_net_info(frame: &mut SyscallFrame) -> u64 {
    if frame.rdx == ::sunlight_ipc::NET_PUBLISH_DISCOVERY {
        return crate::process::route_netlink::publish(frame);
    }
    const INFO_WORDS: usize = 32;
    let (authorized, may_mark_frame_proxy, may_mark_interface) = {
        let scheduler = crate::sched::SCHEDULER.lock();
        let name = scheduler.current_process().name_str();
        (
            matches!(name, "net_server" | "networkd" | "networkctl"),
            name == "net_server",
            name == "networkd",
        )
    };
    if !authorized {
        return u64::MAX;
    }
    if frame.rsi as usize != INFO_WORDS {
        return u64::MAX;
    }
    let backend = crate::ACTIVE_NET_DEVICE.lock();
    let Some(device) = backend.as_ref() else {
        drop(backend);
        let mut info = [0u64; INFO_WORDS];
        info[4] = crate::NET_BACKEND_STATE.load(core::sync::atomic::Ordering::Acquire);
        info[5] = crate::NET_BACKEND_ERROR.load(core::sync::atomic::Ordering::Acquire);
        info[24] = DHCP_DISCOVERS.load(core::sync::atomic::Ordering::Relaxed);
        info[25] = DHCP_OFFERS.load(core::sync::atomic::Ordering::Relaxed);
        info[26] = DHCP_REQUESTS.load(core::sync::atomic::Ordering::Relaxed);
        info[27] = DHCP_ACKS.load(core::sync::atomic::Ordering::Relaxed);
        info[28] = DHCP_TIMEOUTS.load(core::sync::atomic::Ordering::Relaxed);
        info[29] = DHCP_LEASES_INSTALLED.load(core::sync::atomic::Ordering::Relaxed);
        info[30] = crate::VMXNET3_INIT_STAGE.load(core::sync::atomic::Ordering::Acquire);
        info[31] = crate::VMXNET3_FAILURE_STAGE.load(core::sync::atomic::Ordering::Acquire)
            | (crate::VMXNET3_ERROR_DETAIL.load(core::sync::atomic::Ordering::Acquire) << 8);
        let bytes =
            unsafe { core::slice::from_raw_parts(info.as_ptr() as *const u8, INFO_WORDS * 8) };
        if let Err(error) = copy_to_user(frame.rdi, bytes) {
            return error;
        }
        return 1;
    };
    if device.kind() == sunlight_net::NetworkBackendKind::Vmxnet3 {
        let requested_event = frame.rdx;
        if requested_event == sunlight_ipc::NetBackendEvent::FrameProxyRegistered as u64
            && may_mark_frame_proxy
        {
            crate::vmxnet3_transition(sunlight_ipc::Vmxnet3InitStage::FrameProxyRegistered);
            let mac = device.mac();
            crate::serial_println!(
                "[NET] generic frame backend registered kind=VMXNET3 mac={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                mac[0], mac[1], mac[2], mac[3], mac[4], mac[5]
            );
        } else if requested_event == sunlight_ipc::NetBackendEvent::InterfacePublished as u64
            && may_mark_interface
        {
            crate::vmxnet3_transition(sunlight_ipc::Vmxnet3InitStage::InterfacePublished);
        } else if requested_event == sunlight_ipc::NetBackendEvent::DhcpTimeout as u64
            && may_mark_frame_proxy
        {
            DHCP_TIMEOUTS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        } else if requested_event == sunlight_ipc::NetBackendEvent::DhcpLeaseInstalled as u64
            && may_mark_frame_proxy
        {
            DHCP_LEASES_INSTALLED.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        }
    }
    let counters = device.counters();
    let mac = device.mac();
    let mut packed = [0u8; 8];
    packed[..6].copy_from_slice(&mac);
    let mut info = [0u64; INFO_WORDS];
    info[0] = u64::from_le_bytes(packed);
    info[1] = 1 | ((device.link_up() as u64) << 1);
    info[2] = device.kind() as u64;
    info[3] = device.mtu() as u64;
    info[4] = crate::NET_BACKEND_STATE.load(core::sync::atomic::Ordering::Acquire);
    info[5] = crate::NET_BACKEND_ERROR.load(core::sync::atomic::Ordering::Acquire);
    info[6] = counters.device_resets;
    info[7] = counters.device_activations;
    info[8] = counters.tx_requests;
    info[9] = counters.tx_submitted;
    info[10] = counters.tx_completed;
    info[11] = counters.tx_bytes;
    info[12] = counters.tx_notifications;
    info[13] = counters.tx_errors;
    info[14] = counters.rx_buffers_posted;
    info[15] = counters.rx_completed;
    info[16] = counters.rx_delivered;
    info[17] = counters.rx_bytes;
    info[18] = counters.rx_dropped;
    info[19] = counters.rx_errors;
    info[20] = counters.tx_ring_full;
    info[21] = counters.rx_bad_completion;
    info[22] = counters.interrupts;
    info[23] = counters.polls;
    info[24] = DHCP_DISCOVERS.load(core::sync::atomic::Ordering::Relaxed);
    info[25] = DHCP_OFFERS.load(core::sync::atomic::Ordering::Relaxed);
    info[26] = DHCP_REQUESTS.load(core::sync::atomic::Ordering::Relaxed);
    info[27] = DHCP_ACKS.load(core::sync::atomic::Ordering::Relaxed);
    info[28] = DHCP_TIMEOUTS.load(core::sync::atomic::Ordering::Relaxed);
    info[29] = DHCP_LEASES_INSTALLED.load(core::sync::atomic::Ordering::Relaxed);
    info[30] = crate::VMXNET3_INIT_STAGE.load(core::sync::atomic::Ordering::Acquire);
    info[31] = crate::VMXNET3_FAILURE_STAGE.load(core::sync::atomic::Ordering::Acquire)
        | (crate::VMXNET3_ERROR_DETAIL.load(core::sync::atomic::Ordering::Acquire) << 8);
    // User copy takes SCHEDULER; discovery samples the device under that lock.
    drop(backend);
    let bytes = unsafe { core::slice::from_raw_parts(info.as_ptr() as *const u8, INFO_WORDS * 8) };
    if let Err(error) = copy_to_user(frame.rdi, bytes) {
        return error;
    }
    1
}

fn sys_hardware_inventory(frame: &mut SyscallFrame) -> u64 {
    if crate::sched::SCHEDULER.lock().current_process().name_str() != "deviced" {
        return u64::MAX;
    }
    if frame.rdx as usize != core::mem::size_of::<::sunlight_ipc::HardwareInventoryRecord>() {
        return u64::MAX;
    }
    let Some((record, total)) = crate::hardware_inventory::snapshot(frame.rdi as usize) else {
        return u64::MAX;
    };
    let bytes = unsafe {
        core::slice::from_raw_parts(
            &record as *const ::sunlight_ipc::HardwareInventoryRecord as *const u8,
            core::mem::size_of::<::sunlight_ipc::HardwareInventoryRecord>(),
        )
    };
    if let Err(error) = copy_to_user(frame.rsi, bytes) {
        return error;
    }
    total as u64
}

/// Public system identity (no serial/UUID). Allowed: thermald, deviced, control-panel.
fn sys_system_identity(frame: &mut SyscallFrame) -> u64 {
    let allowed = {
        let sched = crate::sched::SCHEDULER.lock();
        matches!(
            sched.current_process().name_str(),
            "thermald" | "deviced" | "control-panel" | "thermalctl" | "sunlight-hwinfo"
        )
    };
    if !allowed {
        return u64::MAX;
    }
    if frame.rsi as usize != core::mem::size_of::<::sunlight_ipc::SystemIdentityRecord>() {
        return u64::MAX;
    }
    let id = crate::smbios::public_identity();
    let mut rec = ::sunlight_ipc::SystemIdentityRecord::empty();
    copy_str_field(&mut rec.manufacturer, id.manufacturer.as_bytes());
    copy_str_field(&mut rec.product_name, id.product_name.as_bytes());
    copy_str_field(&mut rec.product_version, id.product_version.as_bytes());
    copy_str_field(
        &mut rec.board_manufacturer,
        id.board_manufacturer.as_bytes(),
    );
    copy_str_field(&mut rec.board_product, id.board_product.as_bytes());
    copy_str_field(&mut rec.bios_vendor, id.bios_vendor.as_bytes());
    copy_str_field(&mut rec.bios_version, id.bios_version.as_bytes());
    rec.smbios_major = id.smbios_major;
    rec.smbios_minor = id.smbios_minor;
    rec.identity_confidence = id.identity_confidence as u8;
    rec.ready = crate::smbios::is_ready() as u8;
    let bytes = unsafe {
        core::slice::from_raw_parts(
            &rec as *const _ as *const u8,
            core::mem::size_of::<::sunlight_ipc::SystemIdentityRecord>(),
        )
    };
    if let Err(error) = copy_to_user(frame.rdi, bytes) {
        return error;
    }
    0
}

fn copy_str_field(dst: &mut [u8; 64], src: &[u8]) {
    let n = src.len().min(63);
    dst[..n].copy_from_slice(&src[..n]);
    dst[n] = 0;
}

/// Thermal sensor snapshot. Allowed: thermald, thermalctl, control-panel.
/// rdi = user buffer, rsi = capacity (count of ThermalSensorRecord), rdx = record size.
/// Returns total sensors available (may be > capacity).
fn sys_thermal_sensors(frame: &mut SyscallFrame) -> u64 {
    let allowed = {
        let sched = crate::sched::SCHEDULER.lock();
        matches!(
            sched.current_process().name_str(),
            "thermald" | "thermalctl" | "control-panel" | "deviced"
        )
    };
    if !allowed {
        return u64::MAX;
    }
    let rec_size = core::mem::size_of::<::sunlight_ipc::ThermalSensorRecord>();
    if frame.rdx as usize != rec_size {
        return u64::MAX;
    }
    let cap = frame.rsi as usize;
    if cap > 32 {
        return u64::MAX;
    }
    let now = crate::timekeeping::monotonic_ms();
    let mut export = [crate::thermal_hw::SensorExport::empty(); 32];
    let total = crate::thermal_hw::snapshot_sensors(&mut export, now);
    let write_n = total.min(cap);
    for i in 0..write_n {
        let e = export[i];
        let rec = ::sunlight_ipc::ThermalSensorRecord {
            id: e.id,
            class: e.class,
            label: e.label,
            location: e.location,
            unit: e.unit,
            scope: e.scope,
            source: e.source,
            read_only: e.read_only,
            status: e.status,
            _pad: [0; 3],
            value: e.value,
            mono_ms: e.mono_ms,
        };
        let bytes = unsafe { core::slice::from_raw_parts(&rec as *const _ as *const u8, rec_size) };
        let dest = frame.rdi.saturating_add((i * rec_size) as u64);
        if let Err(error) = copy_to_user(dest, bytes) {
            return error;
        }
    }
    total as u64
}

static DHCP_ACK_SEEN: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
static DHCP_DISCOVERS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static DHCP_OFFERS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static DHCP_REQUESTS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static DHCP_ACKS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static DHCP_TIMEOUTS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static DHCP_LEASES_INSTALLED: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Return DHCP option 53 for an unfragmented Ethernet/IPv4/UDP BOOTP frame.
/// This deliberately inspects protocol headers only and never logs payloads.
fn dhcp_message_type(frame: &[u8]) -> Option<u8> {
    if frame.len() < 14 + 20 + 8 || frame[12..14] != [0x08, 0x00] {
        return None;
    }
    let ip = 14;
    let ihl = ((frame[ip] & 0x0f) as usize) * 4;
    if ihl < 20 || frame.len() < ip + ihl + 8 || frame[ip + 9] != 17 {
        return None;
    }
    let udp = ip + ihl;
    let src = u16::from_be_bytes([frame[udp], frame[udp + 1]]);
    let dst = u16::from_be_bytes([frame[udp + 2], frame[udp + 3]]);
    if !((src == 68 && dst == 67) || (src == 67 && dst == 68)) {
        return None;
    }
    let mut option = udp + 8 + 240;
    while option < frame.len() {
        let code = frame[option];
        option += 1;
        if code == 0 {
            continue;
        }
        if code == 255 || option >= frame.len() {
            return None;
        }
        let len = frame[option] as usize;
        option += 1;
        if option + len > frame.len() {
            return None;
        }
        if code == 53 && len == 1 {
            return Some(frame[option]);
        }
        option += len;
    }
    None
}

const SHM_SUCCESS_LOG_BUDGET: u64 = 8;
static SHM_ALLOC_SUCCESS_LOGS: core::sync::atomic::AtomicU64 =
    core::sync::atomic::AtomicU64::new(SHM_SUCCESS_LOG_BUDGET);
static SHM_MAP_SUCCESS_LOGS: core::sync::atomic::AtomicU64 =
    core::sync::atomic::AtomicU64::new(SHM_SUCCESS_LOG_BUDGET);
static SHM_FREE_SUCCESS_LOGS: core::sync::atomic::AtomicU64 =
    core::sync::atomic::AtomicU64::new(SHM_SUCCESS_LOG_BUDGET);

fn consume_success_log_budget(budget: &core::sync::atomic::AtomicU64) -> bool {
    let mut remaining = budget.load(core::sync::atomic::Ordering::Relaxed);
    while remaining != 0 {
        match budget.compare_exchange_weak(
            remaining,
            remaining - 1,
            core::sync::atomic::Ordering::Relaxed,
            core::sync::atomic::Ordering::Relaxed,
        ) {
            Ok(_) => return true,
            Err(observed) => remaining = observed,
        }
    }
    false
}

fn trace_dialog_shm(process: &crate::process::Process, caps: &crate::capability::CapabilityBroker, event: &str) {
    if option_env!("SUNLIGHT_MEDIA_SETTLEMENT_TRACE") == Some("1") {
        static BUDGET: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(96);
        if process.name_str() == "sunlight-dialogd" && consume_success_log_budget(&BUDGET) {
            crate::serial_println!(
                "[MEDIA-DIALOG] {} pid={} views={} regions={}",
                event, process.pid, process.mapped_shared.len(), caps.shared_region_count(),
            );
        }
    }
}

fn sys_shm_alloc(frame: &mut SyscallFrame) -> u64 {
    let size = frame.rdi as usize; // 0 => 4KiB (compat); >0 for multi-page regions
    let Some(hhdm) = crate::HHDM_REQ.response() else {
        return u64::MAX;
    };
    let hhdm_offset = VirtAddr::new(hhdm.offset);
    let mut sched = crate::sched::SCHEDULER.lock();
    let mut pmm = crate::PMM.lock();
    let mut caps = crate::capability::CAP_BROKER.lock();
    let process = sched.current_process_mut();
    match crate::memory::shared::alloc_shared_region(
        process,
        &mut *pmm,
        &mut *caps,
        hhdm_offset,
        size,
    ) {
        Ok((virt, token)) => {
            trace_dialog_shm(process, &caps, "alloc");
            if consume_success_log_budget(&SHM_ALLOC_SUCCESS_LOGS) {
                // Preserve legacy message for test expectations when using the 1-page path.
                if size == 0 || size == 4096 {
                    crate::serial_println!("[SHM]  alloc_shared_page: OK");
                } else {
                    crate::serial_println!("[SHM]  alloc_shared_region: OK ({} bytes)", size);
                }
            }
            // Return virt in rax, token in rdx + r13 (for direct callers and ipc raw_syscall caps[0])
            frame.rdx = token.0;
            frame.r13 = token.0;
            virt.as_u64()
        }
        Err(_) => u64::MAX,
    }
}

fn sys_shm_map(frame: &mut SyscallFrame) -> u64 {
    let token = crate::capability::CapabilityToken(frame.rdi);
    // rsi may carry prot in future (SHM_READ etc); currently always RW for the mapping
    let Some(hhdm) = crate::HHDM_REQ.response() else {
        return u64::MAX;
    };
    let hhdm_offset = VirtAddr::new(hhdm.offset);
    let mut sched = crate::sched::SCHEDULER.lock();
    let mut pmm = crate::PMM.lock();
    let mut caps = crate::capability::CAP_BROKER.lock();
    let process = sched.current_process_mut();
    match crate::memory::shared::map_shared_page(process, token, &mut *pmm, &mut *caps, hhdm_offset)
    {
        Ok(virt) => {
            if consume_success_log_budget(&SHM_MAP_SUCCESS_LOGS) {
                crate::serial_println!("[SHM]  map_shared_page: OK");
            }
            frame.r8 = caps
                .resolve_shared_region(token)
                .map_or(0, |object| object.size as u64);
            virt.as_u64()
        }
        Err(_) => u64::MAX,
    }
}

fn sys_shm_free(frame: &mut SyscallFrame) -> u64 {
    let token = crate::capability::CapabilityToken(frame.rdi);
    let Some(hhdm) = crate::HHDM_REQ.response() else {
        return u64::MAX;
    };
    let hhdm_offset = VirtAddr::new(hhdm.offset);
    let mut sched = crate::sched::SCHEDULER.lock();
    let mut pmm = crate::PMM.lock();
    let mut caps = crate::capability::CAP_BROKER.lock();
    if caps.restricted_shared(token) {
        return u64::MAX;
    }
    let process = sched.current_process_mut();
    match crate::memory::shared::free_shared_page(
        process,
        token,
        &mut *pmm,
        &mut *caps,
        hhdm_offset,
    ) {
        Ok(()) => {
            trace_dialog_shm(process, &caps, "free");
            if consume_success_log_budget(&SHM_FREE_SUCCESS_LOGS) {
                crate::serial_println!("[SHM]  shm_free: page unmapped OK");
            }
            0
        }
        Err(_) => u64::MAX,
    }
}

/// Map the physical display framebuffer into the current process for the GUI compositor.
///
/// Selector 1 queries immutable Limine metadata without mapping. Selector 2 maps
/// Limine, and selector 3 maps VMware SVGA only when its driver is fully ready.
/// Returns user virtual address of the start of the framebuffer (or 0 on failure).
fn sys_map_framebuffer(frame: &mut SyscallFrame) -> u64 {
    let Some(hhdm) = crate::HHDM_REQ.response() else {
        return u64::MAX;
    };
    let hhdm_offset = VirtAddr::new(hhdm.offset);

    let mut sched = crate::sched::SCHEDULER.lock();
    let caller_pid = sched.current_process().pid;
    {
        let caps = crate::capability::CAP_BROKER.lock();
        if !crate::memory::security::framebuffer_authorized(caller_pid, &caps) {
            crate::memory::security::note_framebuffer_mapping_rejected();
            return u64::MAX;
        }
    }

    let selector = frame.rdi;
    if !matches!(selector, 1..=3) {
        return 0;
    }

    let (
        fb_phys_base,
        fb_pitch,
        fb_height,
        fb_width,
        fb_bpp,
        map_bytes,
        visible_offset,
        pixel_format,
    ) = {
        if selector == 3 {
            let svga = crate::SVGA_DEVICE.lock();
            let Some(dev) = svga.as_ref().filter(|device| device.is_ready()) else {
                return 0;
            };
            let map_bytes = dev.map_bytes();
            let pitch = dev.pitch as u64;
            let height = dev.height as u64;
            let width = dev.width;
            let bpp = dev.bpp;
            let phys = dev.fb_bar.phys;
            let visible_offset = dev.fb_offset as u64;
            let Some(mapped_bytes) = map_bytes.checked_add(visible_offset) else {
                return 0;
            };
            (
                phys,
                pitch,
                height,
                width,
                bpp,
                mapped_bytes,
                visible_offset,
                1 | (8 << 8) | (16 << 16) | (8 << 24) | (8 << 32) | (8 << 40),
            )
        } else {
            let fb_resp = crate::FB_REQ.response();
            let fb = match fb_resp.and_then(|r| r.framebuffers().first()) {
                Some(f) => f,
                None => return 0,
            };
            let fb_addr = fb.address() as u64;
            let hhdm = hhdm_offset.as_u64();
            let phys = if fb_addr >= hhdm {
                fb_addr - hhdm
            } else {
                fb_addr
            };
            let pitch = fb.pitch as u64;
            let height = fb.height as u64;
            let width = fb.width as u32;
            let bpp = fb.bpp as u32;
            let map_bytes = match pitch.checked_mul(height) {
                Some(b) => b,
                None => return 0,
            };
            let pixel_format = (fb.memory_model as u64)
                | ((fb.red_mask_size as u64) << 8)
                | ((fb.red_mask_shift as u64) << 16)
                | ((fb.green_mask_size as u64) << 24)
                | ((fb.green_mask_shift as u64) << 32)
                | ((fb.blue_mask_size as u64) << 40)
                | ((fb.blue_mask_shift as u64) << 48);
            (phys, pitch, height, width, bpp, map_bytes, 0, pixel_format)
        }
    };

    let fb_page_offset = fb_phys_base & 0xfff;
    frame.rsi = pixel_format;
    frame.r8 = (fb_width as u64) | ((fb_height as u64) << 32);
    frame.r9 = fb_pitch;
    frame.r10 = fb_bpp as u64;
    frame.r12 = map_bytes.saturating_sub(visible_offset);
    if selector == 1 {
        return 1;
    }

    let total_bytes = match map_bytes.checked_add(fb_page_offset) {
        Some(bytes) => bytes,
        None => return 0,
    };
    let page_count = match total_bytes.checked_add(4095) {
        Some(rounded) => rounded / 4096,
        None => return 0,
    };

    let mut pmm = crate::PMM.lock();
    let process = sched.current_process_mut();

    const DISPLAY_FB_VADDR: u64 = 0x0000_0004_0000_0000; // dedicated region for device FB

    let protection = crate::process::region::RegionProtection::READ_WRITE;
    let mut flags =
        match crate::process::address_space::AddressSpace::protection_to_pte_flags(protection) {
            Ok(flags) => flags,
            Err(_) => return 0,
        };
    let mut leaf_pat = false;
    if selector == 2 {
        let hhdm_fb = match hhdm_offset.as_u64().checked_add(fb_phys_base) {
            Some(address) => VirtAddr::new(address),
            None => return 0,
        };
        let kernel_as = unsafe { crate::memory::vmm::VirtualMemoryManager::init(hhdm_offset) };
        let Some(cache_policy) =
            (unsafe { kernel_as.framebuffer_cache_policy(hhdm_fb, hhdm_offset) })
        else {
            return 0;
        };
        flags |= cache_policy.pte_flags;
        leaf_pat = cache_policy.leaf_pat;
        crate::serial_println!(
            "[DISPLAY-LIMINE] mapping cache={} required_len={} mapped_len={}",
            framebuffer_cache_label(cache_policy.pte_flags, cache_policy.leaf_pat),
            map_bytes.saturating_sub(visible_offset),
            page_count
                .checked_mul(4096)
                .and_then(|bytes| bytes.checked_sub(fb_page_offset))
                .unwrap_or(0)
        );
    }

    for page_idx in 0..page_count {
        let Some(user_va) = DISPLAY_FB_VADDR.checked_add(page_idx * 4096) else {
            return 0;
        };
        let Ok(user_page) = Page::<Size4KiB>::from_start_address(VirtAddr::new(user_va)) else {
            return 0;
        };
        if unsafe { process.address_space.is_occupied(user_page, hhdm_offset) } {
            crate::process::address_space::note_mapping_collision();
            return u64::MAX;
        }
    }

    let Some(region_end) = DISPLAY_FB_VADDR.checked_add(page_count * 4096) else {
        return 0;
    };
    let region = match crate::process::region::MappingRegion::new(
        DISPLAY_FB_VADDR,
        region_end,
        protection,
        crate::process::region::MappingKind::Framebuffer,
        crate::process::region::RegionPolicy::SYSTEM
            .union(crate::process::region::RegionPolicy::OWNER_MANAGED),
        crate::process::region::RegionBacking::Internal(3),
    ) {
        Ok(region) => region,
        Err(_) => return 0,
    };
    let reservation = match process.address_space.preflight_region(region) {
        Ok(reservation) => reservation,
        Err(_) => return u64::MAX,
    };

    for page_idx in 0..page_count {
        let user_va = DISPLAY_FB_VADDR + page_idx * 4096;
        let user_page = match Page::<Size4KiB>::from_start_address(VirtAddr::new(user_va)) {
            Ok(p) => p,
            Err(_) => return 0,
        };
        let phys = (fb_phys_base & !0xfff) + page_idx * 4096;
        let fb_frame = unsafe { PhysFrame::from_start_address_unchecked(PhysAddr::new(phys)) };
        if unsafe {
            process.address_space.map_framebuffer_page(
                user_page,
                fb_frame,
                flags,
                leaf_pat,
                &mut *pmm,
                hhdm_offset,
            )
        }
        .is_err()
        {
            for rollback_idx in (0..page_idx).rev() {
                let Ok(rollback_page) = Page::<Size4KiB>::from_start_address(VirtAddr::new(
                    DISPLAY_FB_VADDR + rollback_idx * 4096,
                )) else {
                    continue;
                };
                let rollback_phys = PhysAddr::new((fb_phys_base & !0xfff) + rollback_idx * 4096);
                let _ = unsafe {
                    process.address_space.rollback_mapped_page(
                        rollback_page,
                        rollback_phys,
                        &mut *pmm,
                        hhdm_offset,
                    )
                };
            }
            process.address_space.cancel_region(reservation);
            return u64::MAX;
        }
    }

    if process.address_space.commit_region(reservation).is_err() {
        for rollback_idx in (0..page_count).rev() {
            let rollback_page = Page::<Size4KiB>::from_start_address(VirtAddr::new(
                DISPLAY_FB_VADDR + rollback_idx * 4096,
            ))
            .expect("validated framebuffer rollback page");
            let rollback_phys = PhysAddr::new((fb_phys_base & !0xfff) + rollback_idx * 4096);
            let _ = unsafe {
                process.address_space.rollback_mapped_page(
                    rollback_page,
                    rollback_phys,
                    &mut *pmm,
                    hhdm_offset,
                )
            };
        }
        return u64::MAX;
    }

    // Return base VA in rax.
    // Pack info into registers that raw_syscall surfaces in the synthetic IpcMsg words:
    // words[0] (r8) = width | (height << 32)
    // words[1] (r9) = pitch
    // words[2] (r10) = bpp
    frame.r12 = page_count
        .checked_mul(4096)
        .and_then(|bytes| bytes.checked_sub(fb_page_offset))
        .and_then(|bytes| bytes.checked_sub(visible_offset))
        .unwrap_or(0);
    (DISPLAY_FB_VADDR + fb_page_offset + visible_offset) as u64
}

fn framebuffer_cache_label(flags: PageTableFlags, leaf_pat: bool) -> &'static str {
    match (
        leaf_pat,
        flags.contains(PageTableFlags::NO_CACHE),
        flags.contains(PageTableFlags::WRITE_THROUGH),
    ) {
        (true, false, true) => "wc",
        (true, false, false) => "wp",
        (true, true, _) => "pat-uc",
        (false, true, true) => "uc",
        (false, true, false) => "uc-minus",
        (false, false, true) => "wt",
        (false, false, false) => "wb",
    }
}

fn sys_map_telemetry(_frame: &mut SyscallFrame) -> u64 {
    if matches!(
        option_env!("SUNLIGHT_INJECT_PHASE"),
        Some("shell-phase2" | "shell-pty-liveness")
    ) {
        let sched = crate::sched::SCHEDULER.lock();
        if sched.current_process().name_str() == "sshl" {
            crate::ipc::trace_pty_liveness(&sched);
        }
    }
    let Some(hhdm) = crate::HHDM_REQ.response() else {
        return 0;
    };
    let hhdm_offset = VirtAddr::new(hhdm.offset);

    const PAGE_SIZE: u64 = 4096;

    let telemetry_virt =
        x86_64::VirtAddr::from_ptr(core::ptr::addr_of!(crate::telemetry::TELEMETRY));
    let telemetry_page = x86_64::structures::paging::Page::containing_address(telemetry_virt);

    let kernel_pml4 = x86_64::registers::control::Cr3::read().0.start_address();
    let kernel_as = crate::process::address_space::AddressSpace::from_pml4(kernel_pml4);
    // SAFETY: we walk the currently active kernel page tables via a valid HHDM mapping.
    let telemetry_phys = match unsafe { kernel_as.lookup_phys(telemetry_page, hhdm_offset) } {
        Some(p) => p,
        None => return 0,
    };
    let telemetry_phys_page = telemetry_phys.as_u64() & !0xFFF;
    let telemetry_page_off = telemetry_virt.as_u64() & 0xFFF;
    let telemetry_bytes = core::mem::size_of::<crate::telemetry::TelemetryPage>() as u64;
    let telemetry_pages = telemetry_page_off
        .checked_add(telemetry_bytes)
        .and_then(|bytes| bytes.checked_add(PAGE_SIZE - 1))
        .map(|bytes| bytes / PAGE_SIZE)
        .filter(|pages| *pages > 0)
        .unwrap_or(0);
    if telemetry_pages == 0 {
        return 0;
    }

    // Prefer the reserved system slot. If a process already occupies it
    // (tests, exotic layouts), scan a few page-aligned candidates upward
    // rather than failing hard — callers only need the returned VA.
    const CANDIDATE_STRIDE: u64 = PAGE_SIZE * 16;
    const MAX_CANDIDATES: u64 = 64;
    let preferred = crate::process::layout::USER_TELEMETRY_BASE;
    let mut sched = crate::sched::SCHEDULER.lock();
    let mut pmm = crate::PMM.lock();
    let process = sched.current_process_mut();
    let protection = crate::process::region::RegionProtection::READ_ONLY;
    let flags =
        match crate::process::address_space::AddressSpace::protection_to_pte_flags(protection) {
            Ok(flags) => flags,
            Err(_) => return 0,
        };

    let mut user_addr = x86_64::VirtAddr::new(preferred);
    let mut found_slot = false;
    for candidate_idx in 0..MAX_CANDIDATES {
        let candidate =
            x86_64::VirtAddr::new(preferred.saturating_add(candidate_idx * CANDIDATE_STRIDE));
        // Stay clear of the user stack window (top 2 MiB of the low half).
        let stack_floor = crate::process::layout::USER_STACK_TOP
            .saturating_sub(crate::process::layout::USER_STACK_SIZE);
        if candidate
            .as_u64()
            .saturating_add(telemetry_pages * PAGE_SIZE)
            > stack_floor
        {
            break;
        }
        let mut free = true;
        for i in 0..telemetry_pages {
            let Ok(page) =
                x86_64::structures::paging::Page::from_start_address(candidate + i * PAGE_SIZE)
            else {
                free = false;
                break;
            };
            if unsafe { process.address_space.is_occupied(page, hhdm_offset) } {
                free = false;
                break;
            }
        }
        if free {
            user_addr = candidate;
            found_slot = true;
            break;
        }
    }
    if !found_slot {
        crate::process::address_space::note_mapping_collision();
        return 0;
    }

    let region = match crate::process::region::MappingRegion::new(
        user_addr.as_u64(),
        user_addr.as_u64() + telemetry_pages * PAGE_SIZE,
        protection,
        crate::process::region::MappingKind::Telemetry,
        crate::process::region::RegionPolicy::SYSTEM
            .union(crate::process::region::RegionPolicy::OWNER_MANAGED),
        crate::process::region::RegionBacking::Internal(4),
    ) {
        Ok(region) => region,
        Err(_) => return 0,
    };
    let reservation = match process.address_space.preflight_region(region) {
        Ok(reservation) => reservation,
        Err(_) => return 0,
    };

    // SAFETY: mapping user-visible read-only pages into current process page tables.
    for i in 0..telemetry_pages {
        let user_page =
            match x86_64::structures::paging::Page::from_start_address(user_addr + i * PAGE_SIZE) {
                Ok(p) => p,
                Err(_) => return 0,
            };
        let phys_frame = unsafe {
            x86_64::structures::paging::PhysFrame::from_start_address_unchecked(
                x86_64::PhysAddr::new(telemetry_phys_page + i * PAGE_SIZE),
            )
        };
        if unsafe {
            process
                .address_space
                .map_page(user_page, phys_frame, flags, &mut pmm, hhdm_offset)
        }
        .is_err()
        {
            for rollback_idx in (0..i).rev() {
                let Ok(rollback_page) = x86_64::structures::paging::Page::from_start_address(
                    user_addr + rollback_idx * PAGE_SIZE,
                ) else {
                    continue;
                };
                let rollback_phys =
                    x86_64::PhysAddr::new(telemetry_phys_page + rollback_idx * PAGE_SIZE);
                let _ = unsafe {
                    process.address_space.rollback_mapped_page(
                        rollback_page,
                        rollback_phys,
                        &mut pmm,
                        hhdm_offset,
                    )
                };
            }
            process.address_space.cancel_region(reservation);
            return 0;
        }
    }
    if process.address_space.commit_region(reservation).is_err() {
        for rollback_idx in (0..telemetry_pages).rev() {
            let rollback_page = x86_64::structures::paging::Page::from_start_address(
                user_addr + rollback_idx * PAGE_SIZE,
            )
            .expect("validated telemetry rollback page");
            let rollback_phys =
                x86_64::PhysAddr::new(telemetry_phys_page + rollback_idx * PAGE_SIZE);
            let _ = unsafe {
                process.address_space.rollback_mapped_page(
                    rollback_page,
                    rollback_phys,
                    &mut pmm,
                    hhdm_offset,
                )
            };
        }
        return 0;
    }
    user_addr.as_u64() + telemetry_page_off
}

/// Syscall: get_time_utc (81)
/// Returns the current Unix timestamp in seconds (RTC + tick advancement).
fn sys_get_time_utc() -> u64 {
    crate::arch::x86_64::rtc::unix_time()
}

/// Syscall: set_time_utc (97)
///
/// Step the running UTC wall clock. Restricted to process name `timed`.
/// Monotonic time, timers, and scheduler accounting are not modified.
fn sys_set_time_utc(frame: &mut SyscallFrame) -> u64 {
    {
        let sched = crate::sched::SCHEDULER.lock();
        if sched.current_process().name_str() != "timed" {
            return u64::MAX;
        }
    }
    match crate::arch::x86_64::rtc::set_unix_time(frame.rdi) {
        Ok(()) => {
            crate::serial_println!(
                "wall: ntp_step utc_unix={} (monotonic unchanged)",
                frame.rdi
            );
            0
        }
        Err(()) => u64::MAX,
    }
}

/// Syscall: monotonic_ms (86). Milliseconds since boot, derived from the
/// centralized kernel timekeeper (~100 Hz, so ~10 ms resolution). Used for
/// RTT measurement (e.g. ping) where the 1 s resolution of `get_time_utc` is
/// too coarse.
fn sys_monotonic_ms() -> u64 {
    // Legacy coarse monotonic syscall kept intentionally for existing Ring 3 code.
    crate::timekeeping::monotonic_ms()
}

/// Syscall: MeasurementStamp (167), debug-only FastLane M5.4 clock.
///
/// Writes six little-endian u64 words to `frame.rdi`:
/// `[cpu, calibration_epoch, nanoseconds, tsc_hz, calibration_ppm, flags]`.
/// Returns `u64::MAX` when the qualified clock is unsupported on this CPU so
/// callers must classify the metric instead of falling back to a coarse timer.
#[cfg(all(debug_assertions, feature = "fastlane_measurement_test"))]
fn sys_measurement_stamp(frame: &mut SyscallFrame) -> u64 {
    // rsi = 1 requests the bounded frequency-stability re-check first. A failed
    // re-check invalidates the clock and this call then refuses to stamp.
    if frame.rsi == 1 {
        crate::arch::x86_64::measurement_clock::recalibrate();
    }
    let Some(words) = crate::arch::x86_64::measurement_clock::stamp_words() else {
        return u64::MAX;
    };
    let mut bytes = [0u8; 56];
    for (index, word) in words.iter().enumerate() {
        bytes[index * 8..index * 8 + 8].copy_from_slice(&word.to_ne_bytes());
    }
    match copy_to_user(frame.rdi, &bytes) {
        Ok(()) => 0,
        Err(error) => error,
    }
}

/// Syscall: GetEntropy (87). Returns one conditioned secure u64.
///
/// The kernel starts this stream only after collecting a complete seed from an
/// approved source. Users must query syscall 89 first and fail rather than
/// deriving cryptographic state from TSC when it reports unready.
fn sys_get_entropy() -> u64 {
    crate::entropy::next_u64().unwrap_or(0)
}

/// Syscall: ClockGetTime (88)
/// rdi = clockid (0 realtime, 1 monotonic)
/// rsi = pointer to user timespec { tv_sec, tv_nsec }
fn sys_clock_gettime(frame: &mut SyscallFrame) -> u64 {
    let clockid = frame.rdi as i32;

    let values = match clockid {
        0 => {
            let Some([sec, nanos]) = crate::arch::x86_64::rtc::unix_timespec() else {
                return u64::MAX;
            };
            // The public C ABI uses signed `time_t`/`tv_sec`; do not encode a
            // value that libc would interpret as negative.
            if sec > i64::MAX as u64 {
                return u64::MAX;
            }
            [sec, nanos]
        }
        1 => {
            // Public monotonic time must be consistent across CPU migration.
            // The BSP timekeeper is canonical; raw TSC remains an internal
            // scheduler-accounting source only because its cross-core sync is
            // not established by this kernel.
            let ns = crate::timekeeping::monotonic_ns();
            let sec = ns / 1_000_000_000;
            let nsec = ns % 1_000_000_000;
            [sec, nsec]
        }
        _ => return u64::MAX,
    };
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&values[0].to_ne_bytes());
    bytes[8..].copy_from_slice(&values[1].to_ne_bytes());
    match copy_to_user(frame.rsi, &bytes) {
        Ok(()) => 0,
        Err(error) => error,
    }
}

/// Syscall: sysinfo (82)
/// rdi = user pointer to seven u64s, filled as:
///   [0] total RAM (KiB)
///   [1] used RAM (KiB)
///   [2] uptime (seconds)
///   [3] Unix time (seconds)
///   [4] swap total (KiB)
///   [5] swap used (KiB)
///   [6] swap used, real compressed size (KiB)
fn sys_sysinfo(frame: &mut SyscallFrame) -> u64 {
    let (total_frames, free_frames) = crate::PMM.lock().stats();
    // 4 KiB frames -> KiB
    let total_kb = (total_frames as u64) * 4;
    let used_kb = (total_frames.saturating_sub(free_frames) as u64) * 4;

    let (swap_total_blocks, swap_used_blocks, swap_used_bytes) = crate::memory::zram::stats();
    let swap_total_kb = (swap_total_blocks as u64) * 4;
    let swap_used_kb = (swap_used_blocks as u64) * 4;
    let swap_compressed_kb = (swap_used_bytes as u64 + 1023) / 1024;

    let info = [
        total_kb,
        used_kb,
        crate::arch::x86_64::rtc::uptime_secs(),
        crate::arch::x86_64::rtc::unix_time(),
        swap_total_kb,
        swap_used_kb,
        swap_compressed_kb,
    ];
    let bytes = unsafe { core::slice::from_raw_parts(info.as_ptr() as *const u8, info.len() * 8) };
    if let Err(error) = copy_to_user(frame.rdi, bytes) {
        return error;
    }
    0
}

/// Syscall: swapctl (85).
///
/// Operation 0 performs a bounded, typed diagnostic swap-out over an anonymous
/// range owned by the exact embedded freezram applet. Op 2 reports online
/// CPUs. Op 3 is the one-shot SwapAdmin configuration request;
/// the kernel authenticates the embedded service identity and recomputes the
/// submitted policy from PMM/scheduler state. Op 4 reports active pool count;
/// ops 5/6 copy bounded aggregate/per-pool health snapshots to userspace.
fn sys_swapctl(frame: &mut SyscallFrame) -> u64 {
    match frame.rdi {
        0 => {
            if frame.r8 as usize
                != core::mem::size_of::<::sunlight_ipc::swap_policy::FillDiagnostics>()
            {
                return u64::MAX;
            }
            let hhdm_offset = VirtAddr::new(crate::HHDM_REQ.response().expect("no hhdm").offset);
            let result = {
                let mut sched = crate::sched::SCHEDULER.lock();
                if !sched.current_process().trusted_zram_diagnostic {
                    return u64::MAX;
                }
                let mut pmm = crate::PMM.lock();
                unsafe {
                    crate::memory::swap::diagnostic_fill(
                        frame.rsi,
                        frame.rdx,
                        &mut sched,
                        hhdm_offset,
                        &mut pmm,
                    )
                }
            };
            let bytes = unsafe {
                core::slice::from_raw_parts(
                    (&result as *const ::sunlight_ipc::swap_policy::FillDiagnostics).cast::<u8>(),
                    core::mem::size_of::<::sunlight_ipc::swap_policy::FillDiagnostics>(),
                )
            };
            if copy_to_user(frame.r10, bytes).is_ok() {
                0
            } else {
                return u64::MAX;
            }
        }
        2 => crate::sched::SCHEDULER.lock().online_cores.max(1) as u64,
        3 => {
            let (authorized, owner_pid, owner_generation, online_cpus) = {
                let sched = crate::sched::SCHEDULER.lock();
                let process = sched.current_process();
                (
                    process.trusted_swap_admin_service,
                    process.pid,
                    process.address_space.identity().generation,
                    sched.online_cores.max(1) as u32,
                )
            };
            if !authorized {
                return u64::MAX;
            }
            let total_frames = crate::PMM.lock().stats().0 as u64;
            let Some(usable_ram_bytes) = total_frames.checked_mul(4096) else {
                return u64::MAX;
            };
            let Ok(policy) = ::sunlight_ipc::swap_policy::calculate(usable_ram_bytes, online_cpus)
            else {
                return u64::MAX;
            };
            if frame.rsi != policy.detected_ram_bytes
                || frame.rdx != u64::from(policy.detected_online_cpus)
                || frame.r8 != policy.total_logical_bytes
                || frame.r9 != policy.pool_count as u64
                || frame.r10 != policy.total_physical_budget_bytes
                || frame.r12 != u64::from(policy.version)
            {
                return u64::MAX;
            }
            match crate::memory::zram::configure(policy, owner_pid, owner_generation) {
                Ok(()) => {
                    crate::serial_println!(
                        "[SWAP-1] enabled pools={} logical_mib={} physical_budget_kib={} admin_pid={}",
                        policy.pool_count,
                        policy.total_logical_bytes / (1024 * 1024),
                        policy.total_physical_budget_bytes / 1024,
                        owner_pid
                    );
                    0
                }
                Err(_) => u64::MAX,
            }
        }
        4 => crate::memory::zram::aggregate_stats().active_pool_count as u64,
        5 => {
            if frame.rdx as usize
                != core::mem::size_of::<::sunlight_ipc::swap_policy::AggregateDiagnostics>()
            {
                return u64::MAX;
            }
            let zram = crate::memory::zram::aggregate_stats();
            let reclaim = crate::memory::swap::diagnostics();
            let last_fill = crate::memory::swap::last_fill_result();
            let policy = crate::memory::zram::policy();
            let diagnostics = ::sunlight_ipc::swap_policy::AggregateDiagnostics {
                active_pool_count: zram.active_pool_count as u64,
                configured_logical_pages: zram.configured_logical_pages,
                configured_physical_budget_bytes: zram.configured_physical_budget_bytes,
                stored_pages: zram.stored_pages,
                compressed_bytes: zram.compressed_bytes,
                allocator_consumed_bytes: zram.allocator_consumed_bytes,
                pages_stored_raw: zram.pages_stored_raw,
                incompressible_rejected: zram.incompressible_rejected,
                swap_out_attempts: zram.swap_out_attempts,
                swap_out_successes: zram.swap_out_successes,
                swap_out_failures: zram.swap_out_failures,
                swap_in_attempts: zram.swap_in_attempts,
                swap_in_successes: zram.swap_in_successes,
                swap_in_failures: zram.swap_in_failures,
                checksum_failures: zram.checksum_failures,
                decompression_failures: zram.decompression_failures,
                full_pool_events: zram.full_pool_events,
                budget_full_events: zram.budget_full_events,
                fallback_to_next_pool: zram.fallback_to_next_pool,
                candidate_scans: reclaim.candidate_scans,
                pages_reclaimed: reclaim.pages_reclaimed,
                watermark_activations: reclaim.watermark_activations,
                service_configured: u64::from(zram.service_configured),
                admin_owner_alive: u64::from(zram.admin_owner_alive),
                detected_ram_bytes: policy.map_or(0, |value| value.detected_ram_bytes),
                detected_online_cpus: policy
                    .map_or(0, |value| u64::from(value.detected_online_cpus)),
                last_fill_requested_pages: last_fill.requested_pages,
                last_fill_stored_pages: last_fill.stored_pages,
                last_fill_error: last_fill.error,
            };
            let bytes = unsafe {
                core::slice::from_raw_parts(
                    (&diagnostics as *const ::sunlight_ipc::swap_policy::AggregateDiagnostics)
                        .cast::<u8>(),
                    core::mem::size_of::<::sunlight_ipc::swap_policy::AggregateDiagnostics>(),
                )
            };
            if copy_to_user(frame.rsi, bytes).is_ok() {
                0
            } else {
                u64::MAX
            }
        }
        6 => {
            if frame.r8 as usize
                != core::mem::size_of::<::sunlight_ipc::swap_policy::PoolDiagnostics>()
            {
                return u64::MAX;
            }
            let Some(pool) = crate::memory::zram::pool_stats(frame.rsi as usize) else {
                return u64::MAX;
            };
            let diagnostics = ::sunlight_ipc::swap_policy::PoolDiagnostics {
                logical_capacity_pages: pool.logical_capacity_pages,
                physical_budget_bytes: pool.physical_budget_bytes,
                used_logical_pages: pool.used_logical_pages,
                used_compressed_bytes: pool.used_compressed_bytes,
                allocator_consumed_bytes: pool.allocator_consumed_bytes,
                compression_successes: pool.compression_successes,
                compression_failures: pool.compression_failures,
                raw_pages: pool.raw_pages,
                incompressible_rejected: pool.incompressible_rejected,
                swap_out_attempts: pool.swap_out_attempts,
                swap_out_successes: pool.swap_out_successes,
                swap_out_failures: pool.swap_out_failures,
                swap_in_attempts: pool.swap_in_attempts,
                swap_in_successes: pool.swap_in_successes,
                swap_in_failures: pool.swap_in_failures,
                checksum_failures: pool.checksum_failures,
                decompression_failures: pool.decompression_failures,
                full_events: pool.full_events,
                budget_full_events: pool.budget_full_events,
                slot_releases: pool.slot_releases,
            };
            let bytes = unsafe {
                core::slice::from_raw_parts(
                    (&diagnostics as *const ::sunlight_ipc::swap_policy::PoolDiagnostics)
                        .cast::<u8>(),
                    core::mem::size_of::<::sunlight_ipc::swap_policy::PoolDiagnostics>(),
                )
            };
            if copy_to_user(frame.rdx, bytes).is_ok() {
                0
            } else {
                u64::MAX
            }
        }
        _ => u64::MAX,
    }
}

// ---------------------------------------------------------------------------
// Keyboard driver syscalls (Ring 3 migration)
// ---------------------------------------------------------------------------

fn current_process_is_keyboard_driver() -> bool {
    let sched = crate::sched::SCHEDULER.lock();
    sched.current_process().service_identity == ::sunlight_ipc::service_identity::KEYBOARD
}

/// Syscall: kbd_register (110)
/// rdi = endpoint_id
/// Register the calling process as the keyboard driver.
fn sys_kbd_register(frame: &mut SyscallFrame) -> u64 {
    // rdi carries the full endpoint capability token. Resolve it to the real
    // internal endpoint id so IRQ1 keyboard events are queued on the same
    // endpoint the driver receives on via ipc_recv. Storing the raw token here
    // (truncated to u32) queues events on a non-existent endpoint, so the
    // driver's ipc_recv never returns and the keyboard appears dead.
    // Only the root-launched embedded input driver may own the hardware stream.
    if !current_process_is_keyboard_driver() {
        return u64::MAX;
    }
    let token = CapabilityToken(frame.rdi);
    let caps = crate::capability::CAP_BROKER.lock();
    let endpoint_id = match caps.check(token, CapabilityRights::RECV_ONLY) {
        Ok(id) => id,
        Err(_) => return u64::MAX,
    };
    drop(caps);
    crate::arch::x86_64::keyboard::register_kbd_driver(endpoint_id);
    crate::hardware_inventory::update_ps2(
        0,
        crate::hardware_inventory::pack_short_name("keyboard"),
        crate::hardware_inventory::pack_short_name("keyboard"),
        ::sunlight_ipc::HardwareState::Active,
        ::sunlight_ipc::HardwareFailureStage::None,
        0,
    );
    0
}

/// Syscall: kbd_unregister (111)
/// Unregister the keyboard driver.
fn sys_kbd_unregister() -> u64 {
    if !current_process_is_keyboard_driver() {
        return u64::MAX;
    }
    crate::arch::x86_64::keyboard::unregister_kbd_driver();
    0
}

/// Syscall: kbd_pop_scancode (112)
/// Pop one raw scancode from the kernel's ring buffer.
/// Returns the scancode in the low byte, or u64::MAX if none available.
fn sys_kbd_pop_scancode() -> u64 {
    if !current_process_is_keyboard_driver() {
        return u64::MAX;
    }
    crate::arch::x86_64::keyboard::pop_scancode()
        .map(|sc| sc as u64)
        .unwrap_or(u64::MAX)
}

/// Syscall: kbd_get_stats (113)
/// rdi = pointer to [u64; 3] buffer for stats
/// Returns 0 on success, u64::MAX on error.
fn sys_kbd_get_stats(frame: &mut SyscallFrame) -> u64 {
    let (pending, dropped, capacity) = crate::arch::x86_64::keyboard::get_stats();
    let values = [pending as u64, dropped as u64, capacity as u64];
    let bytes =
        unsafe { core::slice::from_raw_parts(values.as_ptr() as *const u8, values.len() * 8) };
    if let Err(error) = copy_to_user(frame.rdi, bytes) {
        return error;
    }
    0
}

// ---------------------------------------------------------------------------
// Mouse driver syscalls (Ring 3 migration)
// ---------------------------------------------------------------------------

/// Syscall: mouse_register (114)
fn sys_mouse_register(frame: &mut SyscallFrame) -> u64 {
    let token = CapabilityToken(frame.rdi);
    let caps = crate::capability::CAP_BROKER.lock();
    let endpoint_id = match caps.check(token, CapabilityRights::RECV_ONLY) {
        Ok(id) => id,
        Err(_) => return u64::MAX,
    };
    drop(caps);
    crate::arch::x86_64::mouse::register_mouse_driver(endpoint_id);
    crate::hardware_inventory::update_ps2(
        1,
        crate::hardware_inventory::pack_short_name("mouse"),
        crate::hardware_inventory::pack_short_name("mouse"),
        ::sunlight_ipc::HardwareState::Active,
        ::sunlight_ipc::HardwareFailureStage::None,
        0,
    );
    0
}

/// Syscall: mouse_pop_byte (115)
fn sys_mouse_pop_byte() -> u64 {
    crate::arch::x86_64::mouse::pop_mouse_byte()
        .map(|b| b as u64)
        .unwrap_or(u64::MAX)
}

fn current_process_is_mouse_driver() -> bool {
    crate::sched::SCHEDULER.lock().current_process().name_str() == "sunlight-mouse"
}

fn is_mouse_port(port: u16) -> bool {
    port == 0x60 || port == 0x64
}

/// Syscall: mouse_init (116)
/// Restricted to sunlight-mouse. Performs PS/2 controller setup atomically in kernel mode.
fn sys_mouse_init() -> u64 {
    if !current_process_is_mouse_driver() {
        return u64::MAX;
    }
    if let Some(mode) = crate::arch::x86_64::mouse::init_ps2_mouse() {
        mode as u64
    } else {
        crate::hardware_inventory::update_ps2(
            1,
            crate::hardware_inventory::pack_short_name("mouse"),
            0,
            ::sunlight_ipc::HardwareState::ProbeFailed,
            ::sunlight_ipc::HardwareFailureStage::DeviceInitialization,
            1,
        );
        u64::MAX
    }
}

/// Syscall: mouse_port_read (117)
/// Restricted debug helper for sunlight-mouse and PS/2 data/status ports.
fn sys_mouse_port_read(frame: &mut SyscallFrame) -> u64 {
    let port = frame.rdi as u16;
    if !current_process_is_mouse_driver() || !is_mouse_port(port) {
        return u64::MAX;
    }
    unsafe {
        let mut p: x86_64::instructions::port::Port<u8> =
            x86_64::instructions::port::Port::new(port);
        p.read() as u64
    }
}

/// Syscall: mouse_get_stats (125)
/// rdi = pointer to [u64; 3] buffer for stats
/// Returns 0 on success, u64::MAX on error.
fn sys_mouse_get_stats(frame: &mut SyscallFrame) -> u64 {
    if !current_process_is_mouse_driver() {
        return u64::MAX;
    }
    let (pending, dropped, capacity) = crate::arch::x86_64::mouse::get_stats();
    let values = [pending as u64, dropped as u64, capacity as u64];
    let bytes =
        unsafe { core::slice::from_raw_parts(values.as_ptr() as *const u8, values.len() * 8) };
    if let Err(error) = copy_to_user(frame.rdi, bytes) {
        return error;
    }
    0
}

const USB_MOUSE_MMIO_VADDR: u64 = 0x0000_0005_0000_0000;
const USB_MOUSE_DMA_VADDR: u64 = 0x0000_0005_1000_0000;
const USB_MOUSE_MAX_BAR_SIZE: u64 = 1024 * 1024;
const USB_MOUSE_MAX_DMA_PAGES: usize = 16;
const AUDIOD_MMIO_VADDR: u64 = 0x0000_0005_2000_0000;
const AUDIOD_DMA_VADDR: u64 = 0x0000_0005_3000_0000;
const AUDIOD_MAX_BAR_SIZE: u64 = 1024 * 1024;
const AUDIOD_MAX_DMA_PAGES: usize = 32;
const ES1371_MAX_IO_SIZE: u32 = 0x1000;

static XHCI_BAR_PHYS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static XHCI_BAR_SIZE: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static HDA_BAR_PHYS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static HDA_BAR_SIZE: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static HDA_PCI_IDS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static HDA_PCI_LOC: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static ES1371_IO_BASE: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static ES1371_IO_SIZE: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static ES1371_PCI_IDS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

#[derive(Clone, Copy)]
enum DeviceGrant {
    UsbMouse,
    Audiod,
}

fn current_device_grant() -> Option<DeviceGrant> {
    match crate::sched::SCHEDULER.lock().current_process().name_str() {
        "sunlight-usb-mouse" => Some(DeviceGrant::UsbMouse),
        "audiod" => Some(DeviceGrant::Audiod),
        _ => None,
    }
}

use crate::usb_direct_grant::{Grant as DirectUsbGrant, Owner as UsbOwner};

// Generation 1 is the only generation. Retain the record and DMA references
// for the entire boot even if the owner exits or replaces its address space.
static DIRECT_USB_GRANT: spin::Mutex<Option<DirectUsbGrant>> = spin::Mutex::new(None);

fn authenticated_usb_owner() -> Option<UsbOwner> {
    let scheduler = crate::sched::SCHEDULER.lock();
    let process = scheduler.current_process();
    (process.uid == 0
        && process.service_identity == ::sunlight_ipc::service_identity::USB_MOUSE)
        .then(|| UsbOwner {
            pid: process.pid,
            incarnation: process.foreground.incarnation,
            address_space: process.address_space.identity().generation,
        })
}

fn block_client_role(client: &crate::process::Process) -> u64 {
    use ::sunlight_ipc::{service_identity, ServiceCapability};
    if crate::usb_storage::DIRECT_REQUESTED
        && ::sunlight_ipc::block_grant::VFS_READ_PROFILE
        && crate::ipc::vfs_registration::is_registered_service(client)
    {
        return ::sunlight_ipc::block_grant::VFS_ROLE;
    }
    if client.service_identity == service_identity::BLOCK_PROBE &&
        client.service_lookup_restrictions.is_some_and(|mask| mask & ServiceCapability::BlockRead.bit() != 0) {
        2
    } else if client.uid == 0 && client.account_membership.is_some_and(|session| {
        crate::capability::CAP_BROKER.lock().session_allocation_live(session, crate::timekeeping::global_ticks())
    }) { 1 } else { 0 }
}

fn sys_block_peer(frame: &mut SyscallFrame) -> u64 {
    use ::sunlight_ipc::service_identity;
    let scheduler = crate::sched::SCHEDULER.lock();
    let service = scheduler.current_process();
    let find = |pid| scheduler.processes.iter().find(|p| p.pid == pid && !p.is_exiting());
    let caller = |server: &crate::process::Process| {
        let reply = server.ipc_reply_target?;
        let peer = find(reply.call.pid)?;
        crate::ipc::reply_target_matches_pending_request(peer.pid, peer.foreground.incarnation,
            peer.pending_call, Some(reply)).then_some(peer)
    };
    let (peer, role) = if frame.rdi == 0 {
        let Ok((_, pid)) = crate::capability::CAP_BROKER.lock().token_owner(CapabilityToken(frame.rsi), CapabilityRights::SEND) else { return 0 };
        let Some(peer) = find(pid).filter(|p| p.service_identity == service_identity::STORAGE_MANAGER) else { return 0 };
        (peer, 0)
    } else {
        if service.service_identity != service_identity::STORAGE_MANAGER { return 0; }
        if frame.rdi == 4 {
            let Some(word) = crate::usb_boot_record::word(frame.rsi as usize) else { return 0 };
            frame.r8 = word;
            return 1;
        }
        if frame.rdi == 3 {
            let Some(peer) = find(frame.rsi as usize).filter(|p| p.foreground.incarnation == frame.rdx &&
                p.address_space.identity().generation == frame.r8) else { return 0 };
            (peer, 0)
        } else {
            let Some(provider) = caller(service) else { return 0 };
            let owner = UsbOwner { pid: provider.pid, incarnation: provider.foreground.incarnation,
                address_space: provider.address_space.identity().generation };
            if provider.service_identity != service_identity::USB_MOUSE ||
                !DIRECT_USB_GRANT.lock().as_ref().is_some_and(|g| g.belongs_to(owner)) { return 0; }
            match frame.rdi {
                #[cfg(feature = "vfs_c2i1_candidate")]
                5 | 6 => {
                    let Some(client) = caller(provider) else { return 0 };
                    if block_client_role(client) != ::sunlight_ipc::block_grant::VFS_ROLE { return 0; }
                    let identity = (client.pid as u64, client.foreground.incarnation,
                        client.address_space.identity().generation);
                    drop(scheduler);
                    return u64::from(crate::vfs_n1j_test::direct_attachment_live(
                        identity, frame.rsi, frame.rdx, frame.rdi == 6));
                }
                1 => (provider, 0),
                2 => {
                    let Some(client) = caller(provider) else { return 0 };
                    (client, block_client_role(client))
                }
                _ => return 0,
            }
        }
    };
    frame.r8 = peer.foreground.incarnation;
    frame.r9 = peer.address_space.identity().generation;
    frame.r10 = role;
    peer.pid as u64
}

/// Authenticate the current call, or revalidate a previously captured client.
fn sys_usb_storage_client(frame: &mut SyscallFrame) -> u64 {
    if frame.rdi == u64::MAX {
        let owner = {
            let scheduler = crate::sched::SCHEDULER.lock();
            let caps = crate::capability::CAP_BROKER.lock();
            let Ok((_, pid)) = caps.token_owner(CapabilityToken(frame.rsi), CapabilityRights::SEND) else {
                return 0;
            };
            let Some(service) = scheduler.processes.iter().find(|p| p.pid == pid && !p.is_exiting()) else {
                return 0;
            };
            UsbOwner {
                pid,
                incarnation: service.foreground.incarnation,
                address_space: service.address_space.identity().generation,
            }
        };
        return u64::from(DIRECT_USB_GRANT.lock().as_ref().is_some_and(|grant| grant.belongs_to(owner)));
    }
    let Some(owner) = authenticated_usb_owner() else {
        return 0;
    };
    if !DIRECT_USB_GRANT.lock().as_ref().is_some_and(|grant| grant.belongs_to(owner)) {
        return 0;
    }
    let scheduler = crate::sched::SCHEDULER.lock();
    let service = scheduler.current_process();
    if service.pid != owner.pid
        || service.foreground.incarnation != owner.incarnation
        || service.address_space.identity().generation != owner.address_space
    {
        return 0;
    }
    if frame.rdi == ::sunlight_ipc::usb_storage::OWNER_TERMINAL_FENCE {
        let Some(reply) = service.ipc_reply_target else { return 0 };
        if frame.rsi > 1 {
            return 0;
        }
        let settlement_reply = {
            let Some(peer) = scheduler.processes.iter().find(|p| {
                p.pid == reply.call.pid && !p.is_exiting()
                    && crate::ipc::vfs_registration::is_registered_service(p)
                    && crate::ipc::reply_target_matches_pending_request(
                        p.pid, p.foreground.incarnation, p.pending_call, Some(reply))
            }) else { return 0; };
            ::sunlight_ipc::usb_storage::SettlementOwner {
                pid: peer.pid,
                incarnation: peer.foreground.incarnation,
                address_space: peer.address_space.identity().generation,
            }
        };
        let settlement_owner = ::sunlight_ipc::usb_storage::SettlementOwner {
            pid: owner.pid,
            incarnation: owner.incarnation,
            address_space: owner.address_space,
        };
        let cpu = crate::sched::current_cpu_id();
        drop(scheduler);
        return u64::from(crate::usb_storage::terminal_settlement(
            settlement_owner,
            settlement_reply,
            frame.rsi != 0,
            cpu,
        ));
    }
    if frame.rdi == ::sunlight_ipc::usb_storage::OWNER_CPU_SAMPLE {
        return scheduler.current_process_index()
            .map_or(u64::MAX, |index| scheduler.effective_runtime_at(index, now_ns()));
    }
    if frame.rdi == ::sunlight_ipc::usb_storage::OWNER_INVENTORY {
        if !::sunlight_ipc::block_grant::VFS_READ_PROFILE { return 0; }
        drop(scheduler);
        return crate::storage::direct_usb_inventory(frame.rsi, frame.rdx).unwrap_or(0);
    }
    let reply = service.ipc_reply_target;
    let pid = if frame.rdi == 0 {
        let Some(reply) = reply else { return 0 };
        reply.call.pid
    } else {
        frame.rdi as usize
    };
    let Some(client) = scheduler.processes.iter().find(|p| p.pid == pid && !p.is_exiting()) else {
        return 0;
    };
    let incarnation = client.foreground.incarnation;
    let address_space = client.address_space.identity().generation;
    if block_client_role(client) == 0 {
        return 0;
    }
    if frame.rdi == 0 {
        if !crate::ipc::reply_target_matches_pending_request(pid, incarnation, client.pending_call, reply) {
            return 0;
        }
    } else if frame.rsi != incarnation || frame.rdx != address_space {
        return 0;
    }
    frame.r8 = incarnation;
    frame.r9 = address_space;
    pid as u64
}

/// Locate one PCI xHCI controller and return its BAR0 physical range.
///
/// The PCI configuration mechanism remains privileged; userspace receives only
/// the resource assigned to class 0c:03, programming interface 30. BAR sizing
/// is performed before bus mastering is enabled and then cached for map_mmio.
fn sys_xhci_info(frame: &mut SyscallFrame) -> u64 {
    let owner = authenticated_usb_owner();
    frame.r8 = 0;
    if crate::usb_storage::DIRECT_REQUESTED {
        let physical = crate::usb_storage::DIRECT_BAR.load(core::sync::atomic::Ordering::Acquire);
        if physical == 0 {
            return if owner.is_some() { 0 } else { u64::MAX };
        }
        let size = crate::usb_storage::DIRECT_BAR_SIZE;
        if !DirectUsbGrant::claim(&mut DIRECT_USB_GRANT.lock(), owner, physical, size) {
            return u64::MAX;
        }
        let owner = owner.expect("direct claim requires authenticated owner");
        frame.r8 = 1;
        frame.rdx = size;
        crate::serial_println!(
            "[USB-DIRECT] claim PCI 00:04.0 pid={} incarnation={} vm={} generation=1 bar={physical:#x} size={size:#x} irq=poll",
            owner.pid, owner.incarnation, owner.address_space
        );
        return physical;
    }
    if owner.is_none() {
        return u64::MAX;
    }
    use sunlight_virtio::pci::{pci_read32, pci_write32};

    for bus in 0u8..8 {
        for slot in 0u8..32 {
            let header = unsafe { pci_read32(bus, slot, 0, 0x0c) };
            let functions = if (header >> 16) as u8 & 0x80 != 0 {
                8
            } else {
                1
            };
            for function in 0..functions {
                let ids = unsafe { pci_read32(bus, slot, function, 0x00) };
                if ids == 0xffff_ffff {
                    continue;
                }
                let class = unsafe { pci_read32(bus, slot, function, 0x08) };
                if (class >> 8) & 0x00ff_ffff != 0x000c_0330 {
                    continue;
                }

                let command = unsafe { pci_read32(bus, slot, function, 0x04) } as u16;
                let bar_low = unsafe { pci_read32(bus, slot, function, 0x10) };
                if bar_low & 1 != 0 || bar_low & !0xf == 0 {
                    continue;
                }
                let is_64_bit = (bar_low >> 1) & 3 == 2;
                let bar_high = if is_64_bit {
                    unsafe { pci_read32(bus, slot, function, 0x14) }
                } else {
                    0
                };

                let physical_bar = ((bar_high as u64) << 32) | (bar_low as u64 & !0xf);
                if crate::usb_storage::reserved(physical_bar) {
                    crate::input_diag::record(::sunlight_ipc::input_diag::Source::Usb, format_args!(
                        "[USB-HW] Ring 3 grant denied PCI {bus:02x}:{slot:02x}.{function} reserved bar={physical_bar:#x}"
                    ));
                    continue;
                }

                // Disable memory decoding and bus mastering while probing BAR size.
                unsafe { pci_write32(bus, slot, function, 0x04, (command & !0x6) as u32) };
                unsafe { pci_write32(bus, slot, function, 0x10, 0xffff_ffff) };
                if is_64_bit {
                    unsafe { pci_write32(bus, slot, function, 0x14, 0xffff_ffff) };
                }
                let mask_low = unsafe { pci_read32(bus, slot, function, 0x10) };
                let mask_high = if is_64_bit {
                    unsafe { pci_read32(bus, slot, function, 0x14) }
                } else {
                    0
                };
                unsafe { pci_write32(bus, slot, function, 0x10, bar_low) };
                if is_64_bit {
                    unsafe { pci_write32(bus, slot, function, 0x14, bar_high) };
                }
                let physical = ((bar_high as u64) << 32) | (bar_low as u64 & !0xf);
                let mask = if is_64_bit {
                    ((mask_high as u64) << 32) | (mask_low as u64 & !0xf)
                } else {
                    mask_low as u64 & !0xf
                };
                let size =
                    (!mask).wrapping_add(1) & if is_64_bit { u64::MAX } else { u32::MAX as u64 };
                if size < 4096 || size > USB_MOUSE_MAX_BAR_SIZE || !size.is_power_of_two() {
                    return u64::MAX;
                }
                unsafe { pci_write32(bus, slot, function, 4, u32::from(command | 6)) };
                crate::input_diag::record(::sunlight_ipc::input_diag::Source::Usb, format_args!(
                    "[USB-HW] Ring 3 grant PCI {bus:02x}:{slot:02x}.{function} bar={physical:#x} size={size:#x}"
                ));
                XHCI_BAR_PHYS.store(physical, core::sync::atomic::Ordering::Release);
                XHCI_BAR_SIZE.store(size, core::sync::atomic::Ordering::Release);
                frame.rdx = size;
                return physical;
            }
        }
    }
    0
}

/// Map the cached xHCI BAR into the USB driver's address space as uncached,
/// writable, non-executable device memory.
fn sys_map_mmio(frame: &mut SyscallFrame) -> u64 {
    let Some(grant) = current_device_grant() else {
        return u64::MAX;
    };
    if matches!(grant, DeviceGrant::UsbMouse) && authenticated_usb_owner().is_none() {
        return u64::MAX;
    }
    let (physical, size, vaddr, backing) = match grant {
        DeviceGrant::UsbMouse => {
            let Some(owner) = authenticated_usb_owner() else {
                return u64::MAX;
            };
            let (physical, size) = if crate::usb_storage::DIRECT_REQUESTED {
                let direct = DIRECT_USB_GRANT.lock();
                if !direct.as_ref().is_some_and(|grant| grant.permits_mmio(owner, frame.rdi, frame.rsi)) {
                    return u64::MAX;
                }
                (frame.rdi, frame.rsi)
            } else {
                (
                    XHCI_BAR_PHYS.load(core::sync::atomic::Ordering::Acquire),
                    XHCI_BAR_SIZE.load(core::sync::atomic::Ordering::Acquire),
                )
            };
            (physical, size, USB_MOUSE_MMIO_VADDR, 0x5848_4349u64)
        }
        DeviceGrant::Audiod => (
            HDA_BAR_PHYS.load(core::sync::atomic::Ordering::Acquire),
            HDA_BAR_SIZE.load(core::sync::atomic::Ordering::Acquire),
            AUDIOD_MMIO_VADDR,
            0x4844_4120u64,
        ),
    };
    if physical == 0 || frame.rdi != physical || frame.rsi != size || physical & 0xfff != 0 {
        return u64::MAX;
    }
    if size == 0 || size & 0xfff != 0 {
        return u64::MAX;
    }
    map_usb_mouse_pages(
        vaddr,
        physical,
        size as usize / 4096,
        crate::process::region::MappingKind::Framebuffer,
        backing,
        false,
    )
}

/// Allocate physically-contiguous, zeroable DMA memory and map it into the
/// owning driver's address space. rax is the user VA; rdx is the bus address.
fn sys_dma_alloc(frame: &mut SyscallFrame) -> u64 {
    let Some(grant) = current_device_grant() else {
        return u64::MAX;
    };
    let mut direct = DIRECT_USB_GRANT.lock();
    let usb = matches!(grant, DeviceGrant::UsbMouse);
    let owner = if usb {
        let Some(owner) = authenticated_usb_owner() else { return u64::MAX };
        Some(owner)
    } else {
        None
    };
    let mut retained = if usb && crate::usb_storage::DIRECT_REQUESTED {
        let Some(grant) = direct.as_mut() else { return u64::MAX };
        if !owner.is_some_and(|owner| grant.permits_dma(owner)) {
            return u64::MAX;
        }
        Some(grant)
    } else {
        None
    };
    let (page_limit, vaddr) = match grant {
        DeviceGrant::UsbMouse => (USB_MOUSE_MAX_DMA_PAGES, USB_MOUSE_DMA_VADDR),
        DeviceGrant::Audiod => (AUDIOD_MAX_DMA_PAGES, AUDIOD_DMA_VADDR),
    };
    let page_count = frame.rdi as usize;
    if page_count == 0 || page_count > page_limit {
        return u64::MAX;
    }
    let (pid, physical) = {
        let sched = crate::sched::SCHEDULER.lock();
        let pid = sched.current_process().pid;
        drop(sched);
        let Some(physical) = crate::PMM.lock().alloc_frames_owned(page_count, pid as u32) else {
            return u64::MAX;
        };
        (pid, physical.as_u64())
    };
    let frames: [PhysAddr; USB_MOUSE_MAX_DMA_PAGES] =
        core::array::from_fn(|index| PhysAddr::new(physical + index as u64 * 4096));
    if retained.is_some() {
        let mut pmm = crate::PMM.lock();
        if !pmm.retain_backing_frames(pid as u32, &frames[..page_count]) {
            for frame in &frames[..page_count] {
                pmm.free_frame(*frame);
            }
            return u64::MAX;
        }
    }
    let result = map_usb_mouse_pages(
        vaddr,
        physical,
        page_count,
        crate::process::region::MappingKind::InternalUserMapping,
        pid as u64,
        true,
    );
    if result == u64::MAX {
        let mut pmm = crate::PMM.lock();
        if retained.is_some() {
            pmm.release_backing_frames(&frames[..page_count]);
        }
        for index in 0..page_count {
            pmm.free_frame(PhysAddr::new(physical + index as u64 * 4096));
        }
        return result;
    }
    if let Some(grant) = retained.as_mut() {
        grant.record_dma(physical, page_count);
        crate::serial_println!("[USB-DIRECT] DMA generation=1 base={physical:#x} pages={page_count} retained");
    }
    frame.rdx = physical;
    result
}

/// Locate one Intel HDA controller (PCI class 04:03) and return BAR0.
///
/// PCI configuration stays privileged. `audiod` receives only the assigned
/// memory BAR so it can program the controller through map_mmio/dma_alloc.
fn sys_hda_info(frame: &mut SyscallFrame) -> u64 {
    if !matches!(current_device_grant(), Some(DeviceGrant::Audiod)) {
        return u64::MAX;
    }
    use sunlight_virtio::pci::{pci_read32, pci_write32};

    if let Some(cached) = cached_hda_grant() {
        frame.rdx = cached.1;
        frame.r8 = cached.2;
        return cached.0;
    }

    for bus in 0u8..8 {
        for slot in 0u8..32 {
            let header = unsafe { pci_read32(bus, slot, 0, 0x0c) };
            let functions = if (header >> 16) as u8 & 0x80 != 0 {
                8
            } else {
                1
            };
            for function in 0..functions {
                let ids = unsafe { pci_read32(bus, slot, function, 0x00) };
                if ids == 0xffff_ffff {
                    continue;
                }
                let class = unsafe { pci_read32(bus, slot, function, 0x08) };
                // Multimedia / HD Audio (class 04, subclass 03).
                if (class >> 16) & 0xffff != 0x0403 {
                    continue;
                }

                let command = unsafe { pci_read32(bus, slot, function, 0x04) } as u16;
                let bar_low = unsafe { pci_read32(bus, slot, function, 0x10) };
                if bar_low & 1 != 0 || bar_low & !0xf == 0 {
                    continue;
                }
                let is_64_bit = (bar_low >> 1) & 3 == 2;
                let bar_high = if is_64_bit {
                    unsafe { pci_read32(bus, slot, function, 0x14) }
                } else {
                    0
                };

                unsafe { pci_write32(bus, slot, function, 0x04, (command & !0x6) as u32) };
                unsafe { pci_write32(bus, slot, function, 0x10, 0xffff_ffff) };
                if is_64_bit {
                    unsafe { pci_write32(bus, slot, function, 0x14, 0xffff_ffff) };
                }
                let mask_low = unsafe { pci_read32(bus, slot, function, 0x10) };
                let mask_high = if is_64_bit {
                    unsafe { pci_read32(bus, slot, function, 0x14) }
                } else {
                    0
                };
                unsafe { pci_write32(bus, slot, function, 0x10, bar_low) };
                if is_64_bit {
                    unsafe { pci_write32(bus, slot, function, 0x14, bar_high) };
                }
                unsafe { pci_write32(bus, slot, function, 0x04, (command | 0x6) as u32) };

                let physical = ((bar_high as u64) << 32) | (bar_low as u64 & !0xf);
                let mask = if is_64_bit {
                    ((mask_high as u64) << 32) | (mask_low as u64 & !0xf)
                } else {
                    mask_low as u64 & !0xf
                };
                let size =
                    (!mask).wrapping_add(1) & if is_64_bit { u64::MAX } else { u32::MAX as u64 };
                if size < 0x100 || size > AUDIOD_MAX_BAR_SIZE || !size.is_power_of_two() {
                    return u64::MAX;
                }
                let vendor = (ids & 0xffff) as u16;
                let device = ((ids >> 16) & 0xffff) as u16;
                let packed_ids = ids as u64;
                HDA_BAR_PHYS.store(physical, core::sync::atomic::Ordering::Release);
                HDA_BAR_SIZE.store(size, core::sync::atomic::Ordering::Release);
                HDA_PCI_IDS.store(packed_ids, core::sync::atomic::Ordering::Release);
                HDA_PCI_LOC.store(
                    (bus as u64) | ((slot as u64) << 8) | ((function as u64) << 16),
                    core::sync::atomic::Ordering::Release,
                );
                crate::hardware_inventory::update_pci(
                    bus,
                    slot,
                    function,
                    crate::hardware_inventory::pack_short_name("hda"),
                    crate::hardware_inventory::pack_short_name("audiod"),
                    ::sunlight_ipc::HardwareState::Loaded,
                    ::sunlight_ipc::HardwareFailureStage::None,
                    0,
                );
                crate::serial_println!(
                    "[HDA] pci {:04x}:{:04x} @ {}:{}.{} bar0={:#x} size={:#x}",
                    vendor,
                    device,
                    bus,
                    slot,
                    function,
                    physical,
                    size
                );
                frame.rdx = size;
                frame.r8 = packed_ids;
                return physical;
            }
        }
    }
    0
}

/// Locate and claim the Ensoniq AudioPCI ES1371 I/O BAR for audiod.
///
/// The BAR probe is bounded and restores the original value. PCI command
/// bits unrelated to I/O decoding and bus mastering are preserved.
fn sys_es1371_info(frame: &mut SyscallFrame) -> u64 {
    if !matches!(current_device_grant(), Some(DeviceGrant::Audiod)) {
        return u64::MAX;
    }
    use sunlight_virtio::pci::{pci_read32, pci_read8, pci_write32};

    let cached_base = ES1371_IO_BASE.load(core::sync::atomic::Ordering::Acquire);
    if cached_base != 0 {
        if frame.rdi == 1 || frame.rdi == 2 {
            for bus in 0u8..8 {
                for slot in 0u8..32 {
                    let header = unsafe { pci_read32(bus, slot, 0, 0x0c) };
                    let functions = if (header >> 16) as u8 & 0x80 != 0 {
                        8
                    } else {
                        1
                    };
                    for function in 0..functions {
                        let ids = unsafe { pci_read32(bus, slot, function, 0x00) };
                        if (ids & 0xffff) as u16 == 0x1274 && (ids >> 16) as u16 == 0x1371 {
                            crate::hardware_inventory::update_pci(
                                bus,
                                slot,
                                function,
                                crate::hardware_inventory::pack_short_name("es1371"),
                                crate::hardware_inventory::pack_short_name("audiod"),
                                if frame.rdi == 1 {
                                    ::sunlight_ipc::HardwareState::Active
                                } else {
                                    ::sunlight_ipc::HardwareState::ProbeFailed
                                },
                                if frame.rdi == 1 {
                                    ::sunlight_ipc::HardwareFailureStage::None
                                } else {
                                    ::sunlight_ipc::HardwareFailureStage::DeviceInitialization
                                },
                                if frame.rdi == 1 { 0 } else { 1 },
                            );
                            return 0;
                        }
                    }
                }
            }
            return u64::MAX;
        }
        frame.rdx = ES1371_IO_SIZE.load(core::sync::atomic::Ordering::Acquire);
        frame.r8 = ES1371_PCI_IDS.load(core::sync::atomic::Ordering::Acquire);
        return cached_base;
    }

    for bus in 0u8..8 {
        for slot in 0u8..32 {
            let header = unsafe { pci_read32(bus, slot, 0, 0x0c) };
            let functions = if (header >> 16) as u8 & 0x80 != 0 {
                8
            } else {
                1
            };
            for function in 0..functions {
                let ids = unsafe { pci_read32(bus, slot, function, 0x00) };
                if ids == 0xffff_ffff
                    || (ids & 0xffff) as u16 != 0x1274
                    || (ids >> 16) as u16 != 0x1371
                {
                    continue;
                }
                let raw_bar = unsafe { pci_read32(bus, slot, function, 0x10) };
                if raw_bar & 1 == 0 {
                    continue;
                }
                let command = unsafe { pci_read32(bus, slot, function, 0x04) };
                unsafe {
                    pci_write32(bus, slot, function, 0x04, command & !0x5);
                    pci_write32(bus, slot, function, 0x10, 0xffff_ffff);
                }
                let mask = unsafe { pci_read32(bus, slot, function, 0x10) };
                unsafe {
                    pci_write32(bus, slot, function, 0x10, raw_bar);
                    pci_write32(bus, slot, function, 0x04, command | 0x5);
                }
                let base = (raw_bar & !0x3) as u64;
                // The low two bits of an I/O BAR are type flags, not size
                // address bits. Mask them before applying the PCI sizing rule.
                let size = (!(mask & !0x3)).wrapping_add(1);
                if base == 0
                    || size < 0x40
                    || size > ES1371_MAX_IO_SIZE
                    || !size.is_power_of_two()
                    || (base & (size as u64 - 1)) != 0
                    || base > u16::MAX as u64
                    || base + size as u64 > (u16::MAX as u64 + 1)
                {
                    continue;
                }
                let irq = unsafe { pci_read8(bus, slot, function, 0x3c) };
                let packed_ids = ids as u64 | ((irq as u64) << 32);
                ES1371_IO_BASE.store(base, core::sync::atomic::Ordering::Release);
                ES1371_IO_SIZE.store(size as u64, core::sync::atomic::Ordering::Release);
                ES1371_PCI_IDS.store(packed_ids, core::sync::atomic::Ordering::Release);
                crate::hardware_inventory::update_pci(
                    bus,
                    slot,
                    function,
                    crate::hardware_inventory::pack_short_name("es1371"),
                    crate::hardware_inventory::pack_short_name("audiod"),
                    ::sunlight_ipc::HardwareState::Loaded,
                    ::sunlight_ipc::HardwareFailureStage::None,
                    0,
                );
                crate::serial_println!(
                    "[ES1371] pci {:04x}:{:04x} @ {}:{}.{} io={:#x} size={:#x} irq={}",
                    ids as u16,
                    (ids >> 16) as u16,
                    bus,
                    slot,
                    function,
                    base,
                    size,
                    irq
                );
                frame.rdx = size as u64;
                frame.r8 = packed_ids;
                return base;
            }
        }
    }
    0
}

fn es1371_port_allowed(port: u16, width: u8) -> bool {
    let base = ES1371_IO_BASE.load(core::sync::atomic::Ordering::Acquire);
    let size = ES1371_IO_SIZE.load(core::sync::atomic::Ordering::Acquire);
    matches!(width, 1 | 2 | 4)
        && base != 0
        && (port as u64) >= base
        && (port as u64).saturating_add(width as u64) <= base.saturating_add(size)
}

fn sys_io_port_read(frame: &mut SyscallFrame) -> u64 {
    if !matches!(current_device_grant(), Some(DeviceGrant::Audiod))
        || frame.rdi > u16::MAX as u64
        || frame.rsi > u8::MAX as u64
        || !es1371_port_allowed(frame.rdi as u16, frame.rsi as u8)
    {
        return u64::MAX;
    }
    let port = frame.rdi as u16;
    let value = unsafe {
        match frame.rsi as u8 {
            1 => x86_64::instructions::port::Port::<u8>::new(port).read() as u32,
            2 => x86_64::instructions::port::Port::<u16>::new(port).read() as u32,
            4 => x86_64::instructions::port::Port::<u32>::new(port).read(),
            _ => return u64::MAX,
        }
    };
    value as u64
}

fn sys_io_port_write(frame: &mut SyscallFrame) -> u64 {
    if !matches!(current_device_grant(), Some(DeviceGrant::Audiod))
        || frame.rdi > u16::MAX as u64
        || frame.rsi > u8::MAX as u64
        || !es1371_port_allowed(frame.rdi as u16, frame.rsi as u8)
    {
        return u64::MAX;
    }
    let port = frame.rdi as u16;
    unsafe {
        match frame.rsi as u8 {
            1 => x86_64::instructions::port::Port::<u8>::new(port).write(frame.rdx as u8),
            2 => x86_64::instructions::port::Port::<u16>::new(port).write(frame.rdx as u16),
            4 => x86_64::instructions::port::Port::<u32>::new(port).write(frame.rdx as u32),
            _ => return u64::MAX,
        }
    }
    0
}

fn cached_hda_grant() -> Option<(u64, u64, u64)> {
    let physical = HDA_BAR_PHYS.load(core::sync::atomic::Ordering::Acquire);
    let size = HDA_BAR_SIZE.load(core::sync::atomic::Ordering::Acquire);
    let ids = HDA_PCI_IDS.load(core::sync::atomic::Ordering::Acquire);
    if physical == 0 || size == 0 {
        None
    } else {
        Some((physical, size, ids))
    }
}

fn map_usb_mouse_pages(
    virtual_base: u64,
    physical_base: u64,
    page_count: usize,
    kind: crate::process::region::MappingKind,
    backing: u64,
    write_back: bool,
) -> u64 {
    if page_count == 0 {
        return u64::MAX;
    }
    let Some(hhdm) = crate::HHDM_REQ.response() else {
        return u64::MAX;
    };
    let hhdm_offset = VirtAddr::new(hhdm.offset);
    let protection = crate::process::region::RegionProtection::READ_WRITE;
    let mut flags =
        match crate::process::address_space::AddressSpace::protection_to_pte_flags(protection) {
            Ok(flags) => flags,
            Err(_) => return u64::MAX,
        };
    if !write_back {
        flags |= PageTableFlags::NO_CACHE | PageTableFlags::WRITE_THROUGH;
    }

    let mut sched = crate::sched::SCHEDULER.lock();
    let mut pmm = crate::PMM.lock();
    let process = sched.current_process_mut();
    for index in 0..page_count {
        let address = virtual_base + index as u64 * 4096;
        let page = Page::<Size4KiB>::from_start_address(VirtAddr::new(address))
            .expect("fixed USB mapping is page aligned");
        if unsafe { process.address_space.is_occupied(page, hhdm_offset) } {
            return u64::MAX;
        }
    }
    let region = match crate::process::region::MappingRegion::new(
        virtual_base,
        virtual_base + page_count as u64 * 4096,
        protection,
        kind,
        crate::process::region::RegionPolicy::SYSTEM
            .union(crate::process::region::RegionPolicy::OWNER_MANAGED),
        crate::process::region::RegionBacking::Internal(backing),
    ) {
        Ok(region) => region,
        Err(_) => return u64::MAX,
    };
    let reservation = match process.address_space.preflight_region(region) {
        Ok(reservation) => reservation,
        Err(_) => return u64::MAX,
    };
    for index in 0..page_count {
        let page =
            Page::<Size4KiB>::from_start_address(VirtAddr::new(virtual_base + index as u64 * 4096))
                .expect("fixed USB mapping is page aligned");
        let physical = PhysAddr::new(physical_base + index as u64 * 4096);
        let physical_frame = unsafe { PhysFrame::from_start_address_unchecked(physical) };
        if unsafe {
            process
                .address_space
                .map_page(page, physical_frame, flags, &mut *pmm, hhdm_offset)
        }
        .is_err()
        {
            for rollback in (0..index).rev() {
                let rollback_page = Page::<Size4KiB>::from_start_address(VirtAddr::new(
                    virtual_base + rollback as u64 * 4096,
                ))
                .expect("fixed USB rollback page is aligned");
                let rollback_phys = PhysAddr::new(physical_base + rollback as u64 * 4096);
                let _ = unsafe {
                    process.address_space.rollback_mapped_page(
                        rollback_page,
                        rollback_phys,
                        &mut *pmm,
                        hhdm_offset,
                    )
                };
            }
            process.address_space.cancel_region(reservation);
            return u64::MAX;
        }
    }
    if process.address_space.commit_region(reservation).is_err() {
        for index in (0..page_count).rev() {
            let page = Page::<Size4KiB>::from_start_address(VirtAddr::new(
                virtual_base + index as u64 * 4096,
            ))
            .expect("fixed USB rollback page is aligned");
            let physical = PhysAddr::new(physical_base + index as u64 * 4096);
            let _ = unsafe {
                process
                    .address_space
                    .rollback_mapped_page(page, physical, &mut *pmm, hhdm_offset)
            };
        }
        return u64::MAX;
    }
    virtual_base
}

/// Syscall: powerctl (80)
/// Power management: shutdown (0) or reboot (1)
fn sys_powerctl(frame: &mut SyscallFrame) -> u64 {
    let command = frame.rdi;
    match command {
        0 => {
            #[cfg(feature = "vfs_c2j3a_candidate")]
            if crate::vfs_n1j_test::orderly_shutdown_required() {
                crate::vfs_n1j_test::begin_shutdown();
                let result = service_file(
                    frame,
                    crate::ipc::FileOperation::SettleShutdown,
                    None,
                    None,
                    |_, completion| {
                        if completion.errno != 0 {
                            return (-(completion.errno as i64)) as u64;
                        }
                        if !crate::vfs_n1j_test::shutdown_inventory("pre-S5", true) {
                            return (-5i64) as u64;
                        }
                        crate::serial_println!("[VFS-SHUTDOWN] settlement confirmed before ACPI S5");
                        crate::arch::x86_64::acpi::shutdown();
                    },
                );
                #[cfg(feature = "vfs_c2j3a_native_io_test")]
                if result == ERR_EIO {
                    crate::vfs_n1j_test::shutdown_inventory("rejected", false);
                }
                return result;
            }
            crate::serial_println!("[SYSCALL] shutdown requested");
            crate::arch::x86_64::acpi::shutdown();
        }
        1 => {
            // Reboot
            crate::serial_println!("[SYSCALL] reboot requested");
            crate::arch::x86_64::acpi::reboot();
        }
        _ => {
            crate::serial_println!("[SYSCALL] unknown powerctl command: {}", command);
            return u64::MAX;
        }
    }
}

// ---------------------------------------------------------------------------
// VirtIO GPU proxy syscalls (119-124)
// Surface operations are gated by kernel image provenance. Cursor operations
// remain display-only; callers cannot choose or replace another service's resource.
// ---------------------------------------------------------------------------

fn current_process_is_display_server() -> bool {
    let sched = crate::sched::SCHEDULER.lock();
    sched.current_process().trusted_display_service
}

/// Independent persistent surfaces: desktop=1, cursor=2, native TTY=3.
fn current_gpu_surface() -> Option<u32> {
    let sched = crate::sched::SCHEDULER.lock();
    let process = sched.current_process();
    if process.trusted_tty_session_service {
        Some(sunlight_virtio::gpu::TTY_RESOURCE_ID)
    } else if process.trusted_display_service {
        Some(sunlight_virtio::gpu::SCANOUT_RESOURCE_ID)
    } else {
        None
    }
}

// Display supplies only transform constants. DMA never targets user memory.
mod gpu_frame;
fn gpu_indexed_frame(frame: &mut SyscallFrame) -> u64 {
    use ::sunlight_ipc::gpu_3d::cube;
    let dimensions = if frame.r8 == 0 {
        ::sunlight_ipc::gpu_comp::size(cube::SIDE, cube::SIDE)
    } else {
        frame.r8
    };
    let Some(layout) = cube::Layout::unpack(dimensions) else {
        return gpu_err(frame, GPU_ERR_BAD_ARGS, 0);
    };
    let mut matrix = [0u32; 16];
    let bytes = unsafe { core::slice::from_raw_parts_mut(matrix.as_mut_ptr().cast(), 64) };
    if copy_from_user(frame.rsi, bytes).is_err() {
        return gpu_err(frame, GPU_ERR_BAD_ARGS, 0);
    }
    let mut packet = [0; 512];
    let len = cube::encode_sized(&mut packet, &matrix, layout);
    let Some(base) = crate::PMM.lock().alloc_frames(layout.pages) else {
        return gpu_err(frame, GPU_ERR_NO_DEVICE, 0);
    };
    let address = crate::HHDM_REQ.response().expect("hhdm").offset + base.as_u64();
    unsafe { (address as *mut u8).write_bytes(0, layout.bytes) };
    let mut dev = gpu_frame::display_device();
    let mut result = Err(GPU_ERR_NO_DEVICE as u32);
    let mut settled = true;
    if let Some(gpu) = dev.as_mut().filter(|gpu| gpu.virgl && gpu.frame_settled()) {
        result = unsafe { gpu.indexed_frame(&packet[..len], layout.width, layout.height, base.as_u64()) };
        settled = gpu.frame_settled();
        if gpu.probe_timeout {
            *dev = None;
        }
    }
    drop(dev);
    if result.is_ok() {
        let pixels = unsafe { core::slice::from_raw_parts(address as *const u8, layout.bytes) };
        if copy_to_user(frame.rdx, pixels).is_err() {
            result = Err(GPU_ERR_BAD_ARGS as u32);
        }
    }
    // Never return possibly live DMA pages to the allocator.
    if settled {
        let mut pmm = crate::PMM.lock();
        for i in 0..layout.pages {
            pmm.free_frame(base + (i * 4096) as u64);
        }
    }
    match result {
        Ok(()) => 1,
        Err(code) => gpu_err(frame, code as u64, 0),
    }
}
/// Syscall 119: GpuGetInfo
/// Selector zero returns dimensions in r8 (width | height << 32).
/// Trusted Display selectors return up to three words or an error in r8.
fn sys_gpu_get_info(frame: &mut SyscallFrame) -> u64 {
    if frame.rdi != 0 {
        use ::sunlight_ipc::gpu_3d;
        if matches!(frame.rdi,gpu_3d::cube::BEGIN | gpu_3d::cube::ADVANCE | gpu_3d::cube::RECOVER) {
            let owner = sched::with_scheduler(|scheduler| {
                let process = scheduler.current_process();
                (process.service_identity == ::sunlight_ipc::service_identity::GPU_COMP)
                    .then(||process.address_space.identity().generation)
            });
            return owner.map_or(0, |generation| gpu_frame::step(frame,generation));
        }
        if frame.rdi == gpu_3d::cube::FRAME
            && crate::sched::SCHEDULER.lock().current_process().service_identity
                == ::sunlight_ipc::service_identity::GPU_COMP
        {
            return gpu_indexed_frame(frame);
        }
        if !current_process_is_display_server() {
            return 0;
        }
        if frame.rdi == gpu_3d::cube::FRAME {
            return gpu_indexed_frame(frame);
        }
        let mut dev = gpu_frame::display_device();
        let Some(gpu) = dev.as_mut() else {
            return 0;
        };
        let Ok(index) = u32::try_from(frame.rsi) else {
            return 0;
        };
        // The lock protects both queues and their shared DMA scratch page.
        let result = unsafe {
            match frame.rdi {
                gpu_3d::FEATURES => Ok([gpu.virgl as u32, gpu.capsets, 0]),
                gpu_3d::CAPSET => gpu.capset_info(index),
                gpu_3d::PROBE => gpu.probe_context(index, &gpu_3d::CLEAR),
                gpu_3d::TRIANGLE => {
                    let (packet, len) = gpu_3d::triangle();
                    gpu.probe_context(index, &packet[..len])
                }
                _ => return 0,
            }
        };
        if gpu.probe_timeout {
            // A late DMA completion could corrupt a subsequent 2D request.
            // Retire this device without recycling its boot-allocated frames.
            *dev = None;
        }
        return match result {
            Ok([a, b, c]) => {
                frame.r8 = a as u64;
                frame.r9 = b as u64;
                frame.r10 = c as u64;
                1
            }
            Err(code) => {
                frame.r8 = code as u64;
                0
            }
        };
    }
    if current_gpu_surface().is_none() {
        return 0;
    }
    let dev = crate::GPU_DEVICE.lock();
    match dev.as_ref() {
        Some(gpu) if gpu.width > 0 && gpu.height > 0 => {
            frame.r8 = (gpu.width as u64) | ((gpu.height as u64) << 32);
            1
        }
        _ => 0,
    }
}

// Failure reason codes for the GPU setup syscalls (120/121), reported to
// userspace in frame.r8 (msg.words[0]) when the syscall returns 0.
// Keep numerically in sync with `sunlight_ipc::gpu_proxy`.
// Layout: low 32 bits = reason, high 32 bits = detail (VirtIO resp code,
// failing page index, or entry count depending on the reason).
const GPU_ERR_NOT_DISPLAY_SERVER: u64 = 1;
const GPU_ERR_BAD_ARGS: u64 = 2;
const GPU_ERR_NO_DEVICE: u64 = 3;
const GPU_ERR_UNMAPPED_PAGE: u64 = 4;
const GPU_ERR_SG_OVERFLOW: u64 = 5;
const GPU_ERR_CREATE_FAILED: u64 = 6;
const GPU_ERR_ATTACH_FAILED: u64 = 7;
const GPU_ERR_SCANOUT_FAILED: u64 = 8;

fn gpu_err(frame: &mut SyscallFrame, reason: u64, detail: u32) -> u64 {
    frame.r8 = reason | ((detail as u64) << 32);
    0
}

/// Syscall 120: GpuAttachBacking
/// rdi = user VA of back_buffer start (must be page-aligned),
/// rsi = number of 4KiB pages.
/// Walks the process page table, coalesces physically-contiguous pages into a
/// scatter-gather list, then sends RESOURCE_CREATE_2D + RESOURCE_ATTACH_BACKING
/// for the caller's kernel-assigned resource. Returns 1 on success; on failure returns 0 with
/// a reason code in r8 and logs the exact step that failed.
fn sys_gpu_attach_backing(frame: &mut SyscallFrame) -> u64 {
    let Some(resource_id) = current_gpu_surface() else {
        return gpu_err(frame, GPU_ERR_NOT_DISPLAY_SERVER, 0);
    };
    let user_va = frame.rdi;
    let num_pages = frame.rsi as usize;
    // 4096 pages = 16 MiB backing, comfortably above any sane scanout size.
    if num_pages == 0 || num_pages > 4096 {
        crate::serial_println!("[GPU] attach_backing: bad num_pages={}", num_pages);
        return gpu_err(frame, GPU_ERR_BAD_ARGS, num_pages as u32);
    }
    if user_va & 0xFFF != 0 {
        // A misaligned buffer would silently shift every scanline: the device
        // scans from the start of the first page, not from user_va.
        crate::serial_println!(
            "[GPU] attach_backing: user_va {:#x} not page-aligned",
            user_va
        );
        return gpu_err(frame, GPU_ERR_BAD_ARGS, (user_va & 0xFFF) as u32);
    }
    let Some(byte_len) = num_pages.checked_mul(4096) else {
        return gpu_err(frame, GPU_ERR_BAD_ARGS, num_pages as u32);
    };
    if crate::memory::user::UserRange::new(user_va, byte_len).is_err() {
        return gpu_err(frame, GPU_ERR_BAD_ARGS, 0);
    }

    use x86_64::{structures::paging::Page, VirtAddr};
    let hhdm = crate::HHDM_REQ.response().expect("no hhdm").offset;
    let hhdm_va = VirtAddr::new(hhdm);

    // Build scatter-gather entries from the process's page table, merging
    // physically-contiguous pages so large buffers stay within the device
    // driver's sg buffer capacity (MAX_SG_ENTRIES).
    let mut entries: alloc::vec::Vec<sunlight_virtio::VirtioGpuMemEntry> = alloc::vec::Vec::new();
    {
        let sched = crate::sched::SCHEDULER.lock();
        let process = sched.current_process();
        for i in 0..num_pages {
            let va = match (i as u64)
                .checked_mul(4096)
                .and_then(|offset| user_va.checked_add(offset))
            {
                Some(address) => address,
                None => return gpu_err(frame, GPU_ERR_BAD_ARGS, i as u32),
            };
            let page = Page::containing_address(VirtAddr::new(va));
            let phys = match unsafe { process.address_space.lookup_entry(page, hhdm_va) } {
                Some((physical, flags))
                    if flags.contains(PageTableFlags::PRESENT)
                        && flags.contains(PageTableFlags::USER_ACCESSIBLE) =>
                {
                    physical.as_u64()
                }
                None => {
                    crate::serial_println!(
                        "[GPU] attach_backing: page {}/{} at va {:#x} not mapped",
                        i,
                        num_pages,
                        va
                    );
                    return gpu_err(frame, GPU_ERR_UNMAPPED_PAGE, i as u32);
                }
                Some(_) => return gpu_err(frame, GPU_ERR_UNMAPPED_PAGE, i as u32),
            };
            match entries.last_mut() {
                Some(last) if last.addr + last.length as u64 == phys => {
                    last.length += 4096;
                }
                _ => entries.push(sunlight_virtio::VirtioGpuMemEntry {
                    addr: phys,
                    length: 4096,
                    padding: 0,
                }),
            }
        }
    }
    if entries.len() > sunlight_virtio::gpu::MAX_SG_ENTRIES {
        crate::serial_println!(
            "[GPU] attach_backing: {} pages need {} sg entries, driver max is {}",
            num_pages,
            entries.len(),
            sunlight_virtio::gpu::MAX_SG_ENTRIES
        );
        return gpu_err(frame, GPU_ERR_SG_OVERFLOW, entries.len() as u32);
    }

    let mut dev = gpu_frame::display_device();
    let gpu = match dev.as_mut() {
        Some(g) => g,
        None => return gpu_err(frame, GPU_ERR_NO_DEVICE, 0),
    };

    // Reject undersized DMA backing before creating a resource.
    if byte_len < gpu.width as usize * gpu.height as usize * 4 {
        return gpu_err(frame, GPU_ERR_BAD_ARGS, num_pages as u32);
    }

    // First create the scanout resource (idempotent if already created, but safe)
    let (w, h) = (gpu.width, gpu.height);
    crate::serial_println!(
        "[GPU] attach_backing: va={:#x} pages={} sg_entries={} resource={}x{}",
        user_va,
        num_pages,
        entries.len(),
        w,
        h
    );
    if let Err(code) = unsafe {
        gpu.resource_create_2d(
            resource_id,
            // The back_buffer holds packed little-endian 0x00RRGGBB pixels,
            // which is memory byte order B,G,R,X. Using X8R8G8B8 here swaps
            // R/G and drops blue entirely (green-tinted screen).
            sunlight_virtio::gpu::VIRTIO_GPU_FORMAT_B8G8R8X8_UNORM,
            w,
            h,
        )
    } {
        crate::serial_println!(
            "[GPU] RESOURCE_CREATE_2D {}x{} failed: {:#x} ({})",
            w,
            h,
            code,
            sunlight_virtio::gpu::resp_code_name(code)
        );
        return gpu_err(frame, GPU_ERR_CREATE_FAILED, code);
    }

    if let Err(code) = unsafe { gpu.resource_attach_backing(resource_id, &entries) } {
        crate::serial_println!(
            "[GPU] RESOURCE_ATTACH_BACKING ({} entries) failed: {:#x} ({})",
            entries.len(),
            code,
            sunlight_virtio::gpu::resp_code_name(code)
        );
        return gpu_err(frame, GPU_ERR_ATTACH_FAILED, code);
    }
    1
}

/// Syscall 121: GpuSetScanout
/// Sends SET_SCANOUT for the caller's resource on scanout 0. Returns 1 on success;
/// on failure returns 0 with a reason code in r8.
fn sys_gpu_set_scanout(frame: &mut SyscallFrame) -> u64 {
    let Some(resource_id) = current_gpu_surface() else {
        return gpu_err(frame, GPU_ERR_NOT_DISPLAY_SERVER, 0);
    };
    let mut dev = gpu_frame::display_device();
    let gpu = match dev.as_mut() {
        Some(g) => g,
        None => return gpu_err(frame, GPU_ERR_NO_DEVICE, 0),
    };
    let (w, h) = (gpu.width, gpu.height);
    if let Err(code) =
        unsafe { gpu.set_scanout(sunlight_virtio::gpu::SCANOUT_ID, resource_id, w, h) }
    {
        crate::serial_println!(
            "[GPU] SET_SCANOUT {}x{} failed: {:#x} ({})",
            w,
            h,
            code,
            sunlight_virtio::gpu::resp_code_name(code)
        );
        return gpu_err(frame, GPU_ERR_SCANOUT_FAILED, code);
    }
    crate::serial_println!(
        "[GPU] SET_SCANOUT {}x{} OK (scanout 0, resource {})",
        w,
        h,
        resource_id
    );
    1
}

/// Syscall 122: GpuFlush
/// rdi = x | (y << 32), rsi = w | (h << 32)
/// Issues TRANSFER_TO_HOST_2D then RESOURCE_FLUSH for the dirty rect.
fn sys_gpu_flush(frame: &mut SyscallFrame) -> u64 {
    let Some(resource_id) = current_gpu_surface() else {
        return 0;
    };
    let x = (frame.rdi & 0xFFFF_FFFF) as u32;
    let y = (frame.rdi >> 32) as u32;
    let w = (frame.rsi & 0xFFFF_FFFF) as u32;
    let h = (frame.rsi >> 32) as u32;

    let mut dev = gpu_frame::display_device();
    let gpu = match dev.as_mut() {
        Some(g) => g,
        None => return 0,
    };
    let width = gpu.width;
    let ok1 = unsafe { gpu.transfer_to_host_2d(resource_id, x, y, w, h, width) };
    let ok2 = unsafe { gpu.resource_flush(resource_id, x, y, w, h) };
    if ok1.is_ok() && ok2.is_ok() {
        1
    } else {
        0
    }
}

/// Syscall 123: GpuUpdateCursor
/// rdi = user VA of 64×64 BGRA pixels
/// rsi = num_pixels (≤ 64*64 = 4096)
/// rdx = hot_x | (hot_y << 32)
///
/// Copies pixels from user VA into kernel cursor backing, creates the cursor
/// resource (if needed), attaches backing, then calls UPDATE_CURSOR.
fn sys_gpu_update_cursor(frame: &mut SyscallFrame) -> u64 {
    if !current_process_is_display_server() {
        return 0;
    }
    let user_va = frame.rdi;
    let num_pixels = (frame.rsi as usize)
        .min((sunlight_virtio::gpu::CURSOR_W * sunlight_virtio::gpu::CURSOR_H) as usize);
    let hot_x = (frame.rdx & 0xFFFF_FFFF) as u32;
    let hot_y = (frame.rdx >> 32) as u32;

    // Copy pixels from user VA into kernel cursor backing
    let cursor_pixel_bytes = num_pixels * 4;
    let mut pixels = [0u8; 4 * 4096];
    if cursor_pixel_bytes > 0 {
        if let Err(error) = copy_from_user(user_va, &mut pixels[..cursor_pixel_bytes]) {
            return error;
        }
    }
    {
        let mut dev = gpu_frame::display_device();
        let gpu = match dev.as_mut() {
            Some(g) => g,
            None => return 0,
        };
        let dst = gpu.cursor_pixels_virt() as *mut u8;
        // Zero the backing first (clear any previous cursor shape)
        unsafe {
            dst.write_bytes(0, 4 * 4096);
        }
        if cursor_pixel_bytes > 0 {
            unsafe {
                core::ptr::copy_nonoverlapping(pixels.as_ptr(), dst, cursor_pixel_bytes);
            }
        }
    }

    let mut dev = gpu_frame::display_device();
    let gpu = match dev.as_mut() {
        Some(g) => g,
        None => return 0,
    };

    // Create cursor resource (format B8G8R8A8 for transparency)
    if let Err(code) = unsafe {
        gpu.resource_create_2d(
            sunlight_virtio::gpu::CURSOR_RESOURCE_ID,
            sunlight_virtio::gpu::VIRTIO_GPU_FORMAT_B8G8R8A8_UNORM,
            sunlight_virtio::gpu::CURSOR_W,
            sunlight_virtio::gpu::CURSOR_H,
        )
    } {
        crate::serial_println!(
            "[GPU] cursor resource_create_2d failed: {:#x} ({})",
            code,
            sunlight_virtio::gpu::resp_code_name(code)
        );
    }

    // Attach backing (kernel-allocated cursor pages)
    let cursor_pages = gpu.cursor_pages_phys();
    if let Err(code) = unsafe {
        gpu.resource_attach_backing(sunlight_virtio::gpu::CURSOR_RESOURCE_ID, &cursor_pages)
    } {
        crate::serial_println!(
            "[GPU] cursor resource_attach_backing failed: {:#x} ({})",
            code,
            sunlight_virtio::gpu::resp_code_name(code)
        );
    }

    // Transfer cursor pixels to host
    if let Err(code) = unsafe {
        gpu.transfer_to_host_2d(
            sunlight_virtio::gpu::CURSOR_RESOURCE_ID,
            0,
            0,
            sunlight_virtio::gpu::CURSOR_W,
            sunlight_virtio::gpu::CURSOR_H,
            sunlight_virtio::gpu::CURSOR_W,
        )
    } {
        crate::serial_println!(
            "[GPU] cursor transfer failed: {:#x} ({})",
            code,
            sunlight_virtio::gpu::resp_code_name(code)
        );
    }

    // Update cursor on scanout
    let result = unsafe {
        gpu.update_cursor(
            sunlight_virtio::gpu::SCANOUT_ID,
            sunlight_virtio::gpu::CURSOR_RESOURCE_ID,
            0,
            0, // position — display_server will call move_cursor immediately
            hot_x,
            hot_y,
        )
    };
    match result {
        Ok(()) => 1,
        Err(code) => {
            crate::serial_println!(
                "[GPU] cursor UPDATE_CURSOR command failed: {:#x} ({})",
                code,
                sunlight_virtio::gpu::resp_code_name(code)
            );
            0
        }
    }
}

/// Syscall 124: GpuMoveCursor
/// rdi = x | (y << 32)
fn sys_gpu_move_cursor(frame: &mut SyscallFrame) -> u64 {
    if !current_process_is_display_server() {
        return 0;
    }
    let x = (frame.rdi & 0xFFFF_FFFF) as u32;
    let y = (frame.rdi >> 32) as u32;

    let mut dev = gpu_frame::display_device();
    let gpu = match dev.as_mut() {
        Some(g) => g,
        None => return 0,
    };
    match unsafe { gpu.move_cursor(sunlight_virtio::gpu::SCANOUT_ID, x, y) } {
        Ok(()) => 1,
        Err(code) => {
            crate::serial_println!(
                "[GPU] cursor MOVE_CURSOR command failed: {:#x} ({})",
                code,
                sunlight_virtio::gpu::resp_code_name(code)
            );
            0
        }
    }
}

/// Syscall 127: SvgaGetInfo
/// Returns 1 when the VMware SVGA II backend is Active and usable.
/// r8 = width | (height << 32)
/// r9 = pitch_bytes | (bpp << 32)
/// r10 = flags (bit0 = boot Limine FB lies inside SVGA VRAM)
///      | (max_width << 8) | (max_height << 32)  — max packed in high bits of r10
///      Actually: r10 low 8 = flags; we also put max in a second packing:
/// r10 = flags | ((max_w as u64) << 8) | ((max_h as u64) << 32)
fn sys_svga_get_info(frame: &mut SyscallFrame) -> u64 {
    if !current_process_is_display_server() {
        return 0;
    }
    let dev = crate::SVGA_DEVICE.lock();
    match dev.as_ref() {
        Some(svga) if svga.is_ready() => {
            frame.r8 = (svga.width as u64) | ((svga.height as u64) << 32);
            frame.r9 = (svga.pitch as u64) | ((svga.bpp as u64) << 32);
            let flags = if svga.boot_fb_in_vram { 1u64 } else { 0u64 };
            frame.r10 = flags | ((svga.max_width as u64) << 8) | ((svga.max_height as u64) << 32);
            // r12 = map budget bytes (for compositor capacity checks)
            frame.r12 = (svga.map_bytes() & 0xFFFF_FFFF) | ((svga.fb_offset as u64) << 32);
            1
        }
        _ => 0,
    }
}

/// Syscall 128: SvgaUpdate
/// rdi = x | (y << 32), rsi = w | (h << 32)
/// Issues SVGA_CMD_UPDATE after the display server wrote pixels to the FB.
fn sys_svga_update(frame: &mut SyscallFrame) -> u64 {
    if !current_process_is_display_server() {
        return 0;
    }
    let x = (frame.rdi & 0xFFFF_FFFF) as u32;
    let y = (frame.rdi >> 32) as u32;
    let w = (frame.rsi & 0xFFFF_FFFF) as u32;
    let h = (frame.rsi >> 32) as u32;

    let mut dev = crate::SVGA_DEVICE.lock();
    let svga = match dev.as_mut() {
        Some(s) if s.is_ready() => s,
        _ => return 0,
    };
    match unsafe { svga.update_rect(x, y, w, h) } {
        Ok(()) => 1,
        Err(e) => {
            // Bounded: do not log every failed rect (idle spam). Only first few
            // failures are useful; counters live on the device for later dumps.
            if svga.counters.present_failures <= 4 {
                crate::serial_println!(
                    "[SVGA] update {}x{}+{}+{} failed: {}",
                    w,
                    h,
                    x,
                    y,
                    e.as_str()
                );
            }
            0
        }
    }
}

/// Syscall 129: SvgaSetMode
/// rdi = width | (height << 32)
/// Applies VM policy with the given host/window hint (or exact size when it
/// already satisfies policy). Returns 1 on success; r8 = new width|(height<<32),
/// r9 = pitch|(bpp<<32). Returns 2 when mode unchanged, 0 on failure.
fn sys_svga_set_mode(frame: &mut SyscallFrame) -> u64 {
    if !current_process_is_display_server() {
        return 0;
    }
    let host_w = (frame.rdi & 0xFFFF_FFFF) as u32;
    let host_h = (frame.rdi >> 32) as u32;
    if host_w == 0 || host_h == 0 {
        return 0;
    }

    let mut dev = crate::SVGA_DEVICE.lock();
    let svga = match dev.as_mut() {
        Some(s) if s.is_ready() => s,
        _ => return 0,
    };
    let exact = frame.rsi == 1;
    let result = if exact {
        if !svga.manual_mode_supported(host_w, host_h) {
            crate::serial_println!(
                "[DISPLAY-MODE] failed stage=driver-preflight requested={}x{} current={}x{} fb_size={} map_bytes={} error=mode-rejected",
                host_w,
                host_h,
                svga.width,
                svga.height,
                svga.fb_size,
                svga.map_bytes()
            );
            Err(sunlight_virtio::SvgaError::ModeRejected)
        } else {
            unsafe { svga.set_exact_mode(host_w, host_h) }
        }
    } else {
        unsafe { svga.apply_policy_mode(host_w, host_h) }
    };
    match result {
        Ok(changed) => {
            frame.r8 = (svga.width as u64) | ((svga.height as u64) << 32);
            frame.r9 = (svga.pitch as u64) | ((svga.bpp as u64) << 32);
            let flags = if svga.boot_fb_in_vram { 1u64 } else { 0u64 };
            frame.r10 = flags | ((svga.max_width as u64) << 8) | ((svga.max_height as u64) << 32);
            frame.r12 = (svga.map_bytes() & 0xFFFF_FFFF) | ((svga.fb_offset as u64) << 32);
            if changed {
                crate::serial_println!(
                    "[SVGA] modeset {}x{} pitch={} reason={}",
                    svga.width,
                    svga.height,
                    svga.pitch,
                    svga.mode_reason
                );
                1
            } else {
                2
            }
        }
        Err(e) => {
            crate::serial_println!(
                "[DISPLAY-MODE] failed stage=driver-modeset requested={}x{} error={}",
                host_w,
                host_h,
                e.as_str()
            );
            0
        }
    }
}

/// Private debug-only authority experiment. Ordinary images have no selector.
#[cfg(all(debug_assertions, feature = "fastlane_channel_test"))]
fn sys_fastlane_channel(frame: &mut SyscallFrame) -> u64 {
    // Read-only receipt readiness: avoid introducing repeated sweeps merely to
    // wait for the native pin-gated cleanup completion boundary.
    #[cfg(all(debug_assertions, feature = "fastlane_lifecycle_trace"))]
    if frame.rdi == 62 {
        let sched = crate::sched::SCHEDULER.lock();
        let who = crate::capability::delivery::RecipientIdentity::of(sched.current_process());
        let broker = crate::capability::CAP_BROKER.lock();
        let h = crate::capability::channel::Handle {
            token: crate::capability::CapabilityToken(frame.rsi),
            generation: frame.rdx,
        };
        return match crate::capability::lifecycle_trace::ready(&broker, h, who) {
            Ok(value) => {
                frame.rsi = value;
                0
            }
            Err(error) => error as u64,
        };
    }
    use crate::capability::{channel::Handle, CapabilityToken};
    #[cfg(all(debug_assertions, feature = "restricted_remote_test"))]
    if matches!(frame.rdi, 42 | 43) {
        let mut sched = crate::sched::SCHEDULER.lock();
        let handle = Handle {
            token: CapabilityToken(frame.rsi),
            generation: frame.rdx,
        };
        let result = if frame.rdi == 42 {
            sched.fastlane_remote_revoke(handle)
        } else {
            sched.fastlane_remote_reuse_release(handle)
        };
        return match result {
            Ok(()) => {
                frame.rsi = 0;
                0
            }
            Err(e) => e as u64,
        };
    }
    #[cfg(all(debug_assertions, feature = "fastlane_hybrid_lifecycle_test"))]
    if frame.rdi == 40 {
        return match crate::capability::hybrid_race::retire_current(frame.r10) {
            Ok(v) => {
                frame.rsi = v;
                0
            }
            Err(e) => e as u64,
        };
    }
    #[cfg(all(debug_assertions, feature = "fastlane_hybrid_lifecycle_test"))]
    if matches!(frame.rdi, 37..=39) {
        let mut sched = crate::sched::SCHEDULER.lock();
        let h = Handle {
            token: CapabilityToken(frame.rsi),
            generation: frame.rdx,
        };
        let result = if frame.rdi == 37 {
            crate::capability::hybrid_race::arm(&sched, h, frame.r10)
        } else if frame.rdi == 39 {
            crate::capability::hybrid_race::stale_policy(&sched, h, frame.r10)
        } else {
            sched.fastlane_mapping_sweep();
            crate::capability::hybrid_race::inventory(&mut sched, h)
        };
        return match result {
            Ok(v) => {
                frame.rsi = v;
                0
            }
            Err(e) => e as u64,
        };
    }
    #[cfg(all(debug_assertions, feature = "fastlane_contract_test"))]
    if (31..=36).contains(&frame.rdi) {
        let mut sched = crate::sched::SCHEDULER.lock();
        let result = sched.fastlane_contract(
            Handle {
                token: CapabilityToken(frame.rsi),
                generation: frame.rdx,
            },
            frame.rdi,
            frame.r10,
        );
        sched.fastlane_mapping_sweep();
        return match result {
            Ok(value) => {
                frame.rsi = value;
                0
            }
            Err(error) => {
                frame.rsi = 0;
                error as u64
            }
        };
    }
    #[cfg(all(debug_assertions, feature = "fastlane_doorbell_test"))]
    if matches!(frame.rdi, 10 | 11 | 13 | 14 | 15 | 16 | 17) {
        let (mut sched, actor) = crate::capability::bell_race::acquire(frame.rdi, frame.rdx);
        let result = sched.fastlane_bell(
            frame.rdi,
            Handle {
                token: CapabilityToken(frame.rsi),
                generation: frame.rdx,
            },
            frame.r10,
        );
        crate::capability::bell_race::finished(
            actor,
            result.as_ref().err().map_or(0, |e| *e as u64),
        );
        return match result {
            Ok(value) => {
                frame.rsi = value;
                0
            }
            Err(e) => {
                frame.rsi = 0;
                e as u64
            }
        };
    }
    #[cfg(all(debug_assertions, feature = "fastlane_mediated_accounting_test"))]
    if matches!(frame.rdi, 28 | 29 | 30) {
        let mut sched = crate::sched::SCHEDULER.lock();
        return match sched.fastlane_mediated_accounting(
            Handle {
                token: CapabilityToken(frame.rsi),
                generation: frame.rdx,
            },
            frame.rdi,
            frame.r10,
        ) {
            Ok(()) => {
                frame.rsi = 0;
                0
            }
            Err(e) => {
                frame.rsi = 0;
                e as u64
            }
        };
    }
    #[cfg(all(debug_assertions, feature = "fastlane_measurement_test"))]
    if matches!(frame.rdi, 26 | 27) {
        let mut sched = crate::sched::SCHEDULER.lock();
        return match sched.fastlane_measurement(
            Handle {
                token: CapabilityToken(frame.rsi),
                generation: frame.rdx,
            },
            frame.rdi == 26,
        ) {
            Ok(()) => {
                frame.rsi = 0;
                0
            }
            Err(e) => {
                frame.rsi = 0;
                e as u64
            }
        };
    }
    #[cfg(all(debug_assertions, feature = "fastlane_shared_ring_test"))]
    if frame.rdi == 25 {
        crate::sched::SCHEDULER.lock().fastlane_shared_diagnostics();
        frame.rsi = 0;
        return 0;
    }
    #[cfg(all(debug_assertions, feature = "fastlane_shared_ring_test"))]
    if frame.rdi == 24 {
        let mut sched = crate::sched::SCHEDULER.lock();
        return match sched.fastlane_shared_ring(
            Handle {
                token: CapabilityToken(frame.rsi),
                generation: frame.rdx,
            },
            frame.r10,
        ) {
            Ok(()) => {
                frame.rsi = 0;
                0
            }
            Err(e) => {
                frame.rsi = 0;
                e as u64
            }
        };
    }
    #[cfg(all(debug_assertions, feature = "fastlane_transfer_test"))]
    if matches!(frame.rdi, 18 | 19) {
        let mut sched = crate::sched::SCHEDULER.lock();
        return match sched.fastlane_word(
            Handle {
                token: CapabilityToken(frame.rsi),
                generation: frame.rdx,
            },
            frame.rdi == 19,
            frame.r10,
            frame.r8,
        ) {
            Ok(value) => {
                frame.rsi = value;
                0
            }
            Err(e) => {
                frame.rsi = 0;
                e as u64
            }
        };
    }
    #[allow(unused_mut)]
    let (mut sched, actor) = crate::capability::channel_race::acquire(frame.rdi, frame.rdx);
    #[cfg(all(debug_assertions, feature = "fastlane_mapping_test"))]
    if frame.rdi == 8 {
        return match sched.fastlane_map(
            Handle {
                token: CapabilityToken(frame.rsi),
                generation: frame.rdx,
            },
            frame.r10,
        ) {
            Ok((va, size)) => {
                frame.rsi = va;
                frame.rdx = size;
                0
            }
            Err(e) => {
                frame.rsi = 0;
                frame.rdx = 0;
                e as u64
            }
        };
    }
    #[cfg(all(debug_assertions, feature = "fastlane_mapping_test"))]
    if frame.rdi == 9 {
        let (objects, views) = sched.fastlane_mapping_inventory(frame.r10);
        frame.rsi = objects;
        frame.rdx = views;
        return 0;
    }
    let result = sched.fastlane_channel(
        frame.rdi,
        Handle {
            token: CapabilityToken(frame.rsi),
            generation: frame.rdx,
        },
        frame.r10,
        ::sunlight_ipc::account_session::SessionRef {
            id: frame.r8,
            epoch: frame.r9,
        },
    );
    #[cfg(feature = "fastlane_coord_diag")]
    if frame.rdi == 7 && frame.r10 == 2 && result.is_ok() {
        crate::capability::channel_race::diagnostic_arm(&mut sched);
    }
    #[cfg(all(debug_assertions, feature = "fastlane_mapping_test"))]
    sched.fastlane_mapping_sweep();
    crate::capability::channel_race::finished(
        actor,
        result.as_ref().err().map_or(0, |e| *e as u64),
    );
    match result {
        Ok((value, generation)) => {
            frame.rsi = value;
            frame.rdx = generation;
            0
        }
        Err(error) => {
            frame.rsi = 0;
            frame.rdx = 0;
            error as u64
        }
    }
}

/// Native synchronous signal ABI (174): status is a positive errno, or zero.
/// op 0 = action (signal, new, old, trampoline), 1 = raise, 2 = return.
/// Only initial native threads and SIGUSR1/2 are supported. No PID targeting.
fn sys_native_signal(frame: &mut SyscallFrame) -> u64 {
    if sched::with_scheduler(|s| {
        s.current_process().is_linux_compat() || !s.current_process().owns_address_space
    }) {
        return 38; // ENOSYS: native worker/group semantics are not implemented.
    }
    // RSP immediately follows the saved GPRs in the assembly entry frame.
    let rsp_slot = unsafe { (frame as *mut SyscallFrame).add(1).cast::<u64>() };
    let rsp = unsafe { *rsp_slot };
    if frame.rdi == 2 {
        let valid = sched::with_scheduler(|s| {
            s.current_process()
                .native_signal
                .saved
                .as_ref()
                .is_some_and(|saved| rsp == saved.return_rsp)
        });
        if !valid {
            sys_native_exit_group(139);
        }
        let saved =
            sched::with_scheduler(|s| s.current_process_mut().native_signal.saved.take()).unwrap();
        *frame = saved.regs;
        unsafe {
            *rsp_slot = saved.rsp;
        }
        sched::with_scheduler(|s| {
            s.current_process_mut().fs_base = saved.fs_base;
            unsafe {
                x86_64::registers::model_specific::Msr::new(0xC0000100).write(saved.fs_base);
                saved.fp.restore();
            }
        });
        drop(saved);
        // Deliver a coalesced same-signal raise before returning to its caller.
        let pending = sched::with_scheduler(|s| {
            let state = &mut s.current_process_mut().native_signal;
            let pending = state.pending;
            state.pending = 0;
            pending
        });
        if pending != 0 {
            return native_signal_enter(frame, rsp_slot, pending as u32);
        }
        return frame.rax;
    }
    let sig = frame.rsi as u32;
    if !matches!(sig, 10 | 12) || frame.rsi != sig as u64 {
        return 22;
    }
    let index = if sig == 10 { 0 } else { 1 };
    match frame.rdi {
        0 => {
            let mut action = [0u8; 24];
            if frame.rdx != 0 {
                if crate::memory::user::copy_from_current(frame.rdx, &mut action).is_err() {
                    return 14;
                }
                let handler = u64::from_ne_bytes(action[0..8].try_into().unwrap());
                let mask = u64::from_ne_bytes(action[8..16].try_into().unwrap());
                let flags = u64::from_ne_bytes(action[16..24].try_into().unwrap());
                if flags != 0 || mask != 0 || handler == u64::MAX {
                    return 22;
                }
                if handler > 1
                    && (crate::memory::user::validate_current_execute(handler).is_err()
                        || crate::memory::user::validate_current_execute(frame.r8).is_err())
                {
                    return 14;
                }
            }
            let old = sched::with_scheduler(|s| s.current_process().native_signal.actions[index]);
            let mut wire = [0u8; 24];
            for i in 0..3 {
                wire[i * 8..i * 8 + 8].copy_from_slice(&old[i].to_ne_bytes());
            }
            if frame.r10 != 0 && crate::memory::user::copy_to_current(frame.r10, &wire).is_err() {
                return 14;
            }
            if frame.rdx != 0 {
                sched::with_scheduler(|s| {
                    let state = &mut s.current_process_mut().native_signal;
                    for i in 0..3 {
                        state.actions[index][i] =
                            u64::from_ne_bytes(action[i * 8..i * 8 + 8].try_into().unwrap());
                    }
                    state.trampoline = frame.r8;
                });
            }
            0
        }
        1 => {
            let active = sched::with_scheduler(|s| {
                let state = &mut s.current_process_mut().native_signal;
                if let Some(saved) = &state.saved {
                    if saved.regs.rsi == sig as u64 {
                        state.pending = sig as u64;
                        return 1;
                    }
                    return 2;
                }
                0
            });
            if active == 1 {
                return 0;
            }
            if active == 2 {
                return 38;
            } // cross-signal nesting unsupported
            frame.rax = 0;
            native_signal_enter(frame, rsp_slot, sig)
        }
        _ => 22,
    }
}

fn native_signal_enter(frame: &mut SyscallFrame, rsp_slot: *mut u64, sig: u32) -> u64 {
    use crate::process::native_signal::Saved;
    let (handler, trampoline) = sched::with_scheduler(|s| {
        let state = &s.current_process().native_signal;
        (
            state.actions[if sig == 10 { 0 } else { 1 }][0],
            state.trampoline,
        )
    });
    if handler == 0 {
        sys_native_exit_group(128 + sig as i32);
    }
    if handler == 1 {
        return frame.rax;
    }
    let rsp = unsafe { *rsp_slot };
    // Preserve the entire x86-64 red zone; handler entry RSP is 8 mod 16.
    let Some(stack) = rsp.checked_sub(128 + 16).map(|s| (s & !15) + 8) else {
        sys_native_exit_group(139)
    };
    if crate::memory::user::validate_current_execute(handler).is_err()
        || crate::memory::user::validate_current_execute(trampoline).is_err()
        || crate::memory::user::copy_to_current(stack, &trampoline.to_ne_bytes()).is_err()
    {
        sys_native_exit_group(139);
    }
    let Ok(mut saved) = crate::process::thread_admission::try_box_uninit::<Saved>() else {
        sys_native_exit_group(139)
    };
    let mut fp = crate::arch::x86_64::cpu::FxState::initial();
    sched::with_scheduler(|s| {
        unsafe {
            fp.save();
        }
        let process = s.current_process_mut();
        unsafe {
            saved.as_mut_ptr().write(Saved {
                regs: *frame,
                rsp,
                return_rsp: stack + 8,
                fs_base: process.fs_base,
                fp,
            });
            process.native_signal.saved = Some(saved.assume_init());
        }
    });
    frame.rcx = handler;
    frame.rdi = sig as u64;
    unsafe {
        *rsp_slot = stack;
    }
    0
}
