mod application_instance;
pub mod address_space;
pub mod elf_loader;
pub mod env;
pub mod epoll;
pub mod eventfd;
mod exec_authority;
pub(crate) mod exec_retirement;
pub mod fd_table;
pub mod inet_socket;
pub(crate) mod route_netlink;
pub mod foreground;
pub mod fork;
pub mod layout;
pub(crate) mod mm2a_plan;
pub(crate) mod mm2b_state;
pub mod mmap;
pub(crate) mod pid;
// Production entry points are reserved for the subsequent publication transaction.
#[allow(dead_code)]
pub(crate) mod pending;
pub(crate) mod pending_state;
pub mod pipe;
pub mod region;
pub mod signal;
pub mod native_signal;
pub mod spawn;
pub(crate) mod thread_admission;
pub mod tty_io;
pub mod unix_socket;

use crate::ipc::IpcMsg;
use crate::memory::pmm::PhysicalMemoryManager;
use address_space::AddressSpace;
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use layout::USER_STACK_TOP;
use x86_64::VirtAddr;

pub const KERNEL_STACK_SIZE: usize = 32 * 1024;

pub fn try_kernel_stack(
) -> Result<alloc::boxed::Box<[u8; KERNEL_STACK_SIZE]>, thread_admission::Error> {
    let mut stack = thread_admission::try_box_uninit::<[u8; KERNEL_STACK_SIZE]>()?;
    // SAFETY: the entire allocation is initialized without a stack temporary.
    unsafe {
        core::ptr::write_bytes(stack.as_mut_ptr() as *mut u8, 0, KERNEL_STACK_SIZE);
        Ok(stack.assume_init())
    }
}

pub fn new_kernel_stack() -> alloc::boxed::Box<[u8; KERNEL_STACK_SIZE]> {
    let mut stack = alloc::boxed::Box::<[u8; KERNEL_STACK_SIZE]>::new_uninit();
    // Avoid `Box::new([0; N])`: it builds a 32 KiB temporary on the current
    // kernel stack, which can overflow during spawn/fork syscalls.
    unsafe {
        core::ptr::write_bytes(stack.as_mut_ptr() as *mut u8, 0, KERNEL_STACK_SIZE);
        stack.assume_init()
    }
}

mod ipc_identity;
pub use ipc_identity::{IpcCallId, IpcCallOutcome, IpcReplyTarget};

#[derive(Debug, Clone, Copy)]
pub struct PendingIpcCall {
    pub target_cap: u64,
    pub endpoint_id: u32,
    pub msg: IpcMsg,
    pub generation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeferredIpcReply {
    pub token: u64,
    pub target: IpcReplyTarget,
}

/// Linux-only process state. Keeping these fields together prevents the
/// compatibility ABI from leaking into native process semantics.
#[derive(Debug, Clone, Copy)]
pub struct LinuxProcessState {
    pub brk_base: u64,
    pub brk_current: u64,
    pub poll_wake_tick: Option<u64>,
    pub poll_deadline_ns: Option<u64>,
    pub pselect_deadline_ns: Option<u64>,
    /// (eventfd pool index, required write value, waiting to write).
    pub eventfd_wait: Option<(u32, u64, bool)>,
    /// Underlying pipe ring and direction for a blocked read/write or recv.
    pub pipe_wait: Option<(u32, bool)>,
    pub termios: crate::arch::x86_64::syscall::LinuxTermios,
    pub altstack: [u64; 3],
    pub tid_address: u64,
    /// 32-bit futex address on which this thread is sleeping, if any.
    pub futex_wait: Option<u64>,
    pub robust_list_head: u64,
    pub robust_list_len: u64,
    pub note_ready_logged: bool,
}

impl LinuxProcessState {
    pub const fn new() -> Self {
        Self {
            brk_base: 0,
            brk_current: 0,
            poll_wake_tick: None,
            poll_deadline_ns: None,
            pselect_deadline_ns: None,
            eventfd_wait: None,
            pipe_wait: None,
            termios: crate::arch::x86_64::syscall::LinuxTermios::default_cooked(),
            altstack: [0, 2, 0],
            tid_address: 0,
            futex_wait: None,
            robust_list_head: 0,
            robust_list_len: 0,
            note_ready_logged: false,
        }
    }
}

/// Thread-group-owned SEM_UNDO context. System V semaphore operations are not
/// implemented, so this table stays empty; future semop support can attach
/// adjustments to the existing group owner rather than to individual tasks.
#[derive(Default)]
pub struct LinuxSysvSemAdj {
    /// (semaphore set ID, semaphore number, adjustment).
    pub adjustments: Vec<(i32, u16, i32)>,
}

#[derive(Debug, Clone, Copy)]
pub enum ProcessPersonality {
    Native,
    Linux(LinuxProcessState),
}

pub struct Process {
    pub pid: usize,
    /// Linux thread-group ID. None for native tasks. The leader has TGID=TID.
    pub linux_tgid: Option<usize>,
    /// Only the Linux group owner holds its shared SEM_UNDO context.
    pub linux_sysv_semadj: Option<LinuxSysvSemAdj>,
    pub foreground: foreground::Foreground,
    /// Kernel-validated Account membership; preserved by exec.
    pub(crate) account_membership: Option<sunlight_ipc::account_session::SessionRef>,
    pub(crate) observed_desktop: Option<(sunlight_ipc::account_session::SessionRef, u64, u64)>,
    /// Explicit kernel-admitted system resource policy; never derived from UID.
    pub(crate) system_allocation: bool,
    pub ppid: usize, // parent pid
    pub name: [u8; 32],
    pub telemetry_started_secs: u64,
    pub(crate) proc_start_ticks: u64,
    pub(crate) proc_reaped_runtime_ns: u64,
    pub(crate) proc_executable: Option<alloc::string::String>,
    pub(crate) proc_args: alloc::vec::Vec<u8>,
    pub state: ProcessState,
    pub address_space: AddressSpace,
    pub owns_address_space: bool,
    /// Native group terminal receipt, independent of the original task state.
    /// Only the retained VM owner is authoritative. Written under SCHEDULER;
    /// None permits surviving members, Some fences admission and fixes status.
    pub(crate) native_group_exit: Option<i32>,
    /// True for a borrower created through native syscalls 22 or 158. Synthetic
    /// MM-0 test borrowers leave this false so runtime diagnostics stay exact.
    pub native_thread: bool,
    /// Native std compare/wait registration and absolute monotonic deadline.
    pub native_futex_wait: Option<u64>,
    pub native_futex_deadline: Option<u64>,
    /// One-shot (address, result) receipt, owned by the waiting thread.
    pub native_futex_result: Option<(u64, u64)>,
    pub(crate) sleep_wait: Option<crate::sched::sleep::Wait>,
    pub(crate) absolute_receive: Option<crate::ipc::absolute_receive::Wait<crate::ipc::IpcMsg>>,
    #[cfg(feature = "time_hr_smp_test")]
    pub(crate) absolute_receive_trace: [u64; 24],
    #[cfg(feature = "time_hr_smp_test")]
    pub(crate) hr06a_send: [u64; 8],
    #[cfg(feature = "time_hr_smp_test")]
    pub(crate) hr06a_close: [u64; 5],
    #[cfg(feature = "time_hr_smp_test")]
    pub(crate) absolute_receive_kill_ticket: Option<u64>,
    #[cfg(feature = "time_hr_smp_test")]
    pub(crate) sleep_trace: [u64; 4],
    /// Registered WAIT whose userspace return is still pending (address, Linux).
    /// Completion detaches the waiter; syscall replay then retires this scalar.
    pub futex_return_pending: Option<(u64, bool)>,
    /// Native pipe operation blocked on the ring becoming readable/writable.
    pub native_pipe_wait: Option<(u32, bool)>,
    /// Native bounded pipe-readiness set; wakeups recheck the supplied fds.
    pub native_pipe_poll_wait: bool,
    /// Deadline for a native readiness wait. `None` means wait indefinitely.
    pub native_poll_wake_tick: Option<u64>,
    /// Absolute deadline retained across native poll syscall retries.
    pub native_poll_deadline: Option<u64>,
    /// Blocking TTY output waiting for space in this tab's bounded ring.
    pub tty_write_wait: Option<usize>,
    /// Native blocking input waits; independent of Linux poll state.
    pub tty_read_wait: Option<usize>,
    /// Opt-in std workers share this owner's descriptor table and cwd.
    pub native_shared_owner: Option<usize>,
    /// Immutable quota owner captured when a native worker joins its process.
    /// Separate from descriptor ownership and from the worker's VM lifetime.
    pub(crate) shared_quota_owner: Option<crate::memory::shared_quota::ProcessIdentity>,
    pub capabilities: Vec<Capability>,
    /// Present while the task may execute. Reaping drops the allocation before
    /// the task slot becomes reusable.
    pub kernel_stack: Option<alloc::boxed::Box<[u8; KERNEL_STACK_SIZE]>>,
    pub kernel_stack_top: u64,
    pub user_stack_top: u64,
    pub entry_point: u64,
    pub context_rsp: u64,
    pub fs_base: u64,
    pub fx_state: crate::arch::x86_64::cpu::FxState,
    pub uid: u32,
    pub gid: u32,
    pub nice: i8,
    /// Exit code set by ProcessExit; read by waitpid once state is Finished.
    pub exit_code: i32,
    /// Environment variable registry (Phase 6.5 Step 2).
    /// Populated with defaults at spawn or inherited from the parent.
    pub env: env::EnvMap,
    pub ipc_queue: VecDeque<IpcMsg>,
    pub ipc_endpoint: Option<u32>,
    #[cfg(all(debug_assertions, feature = "native_doorbell_test"))]
    pub(crate) doorbell_wait: Option<crate::sched::doorbell_state::Registration>,
    #[cfg(all(debug_assertions, feature = "fastlane_doorbell_test"))]
    pub(crate) fastlane_bell: Option<crate::capability::channel_doorbell_native::Receipt>,
    #[cfg(all(debug_assertions, feature = "fastlane_contract_test"))]
    pub(crate) contract_service: Option<crate::capability::channel_contract::Service>,
    /// A synchronous call has exactly one terminal outcome. The scheduler lock
    /// serializes reply, deadline, cancel, and peer-close transitions; the call
    /// generation rejects stale timer entries and late replies.
    pub ipc_reply: Option<(u64, IpcMsg)>,
    pub pending_call: Option<PendingIpcCall>,
    pub ipc_call_outcome: Option<IpcCallOutcome>,
    pub ipc_call_generation: u64,
    pub ipc_next_deadline_tick: Option<u64>,
    pub ipc_deadline: Option<(u64, u64)>,
    /// Generation, absolute tick, and endpoint for a blocked timed receive.
    pub ipc_recv_deadline: Option<(u64, u64, u32)>,
    /// Completed receive deadline retained until that receive syscall retries.
    pub ipc_recv_timeout: Option<(u64, u32)>,
    pub ipc_recv_generation: u64,
    pub personality: ProcessPersonality,
    pub pending_reply_wait: Option<(u32, IpcMsg)>,
    pub ipc_reply_target: Option<IpcReplyTarget>,
    pub deferred_reply_targets: VecDeque<DeferredIpcReply>,
    pub next_deferred_reply_token: u64,
    pub fd_table: alloc::boxed::Box<fd_table::FdTable>,
    pub capability_mode: bool,
    pub signal_state: signal::SignalState,
    pub native_signal: native_signal::State,
    pub(crate) linux_signal: crate::arch::x86_64::linux_signal::ThreadState,
    pub trusted_display_service: bool,
    /// Set only by the kernel's embedded-path resolver for sunlight-swapd.
    pub trusted_swap_admin_service: bool,
    /// Set only for the exact embedded freezram diagnostic applet path.
    pub trusted_zram_diagnostic: bool,
    /// Set only for the embedded PTY broker. It may resolve IPC caller
    /// credentials through the narrow PTY credential syscall.
    pub trusted_pty_service: bool,
    /// Set only for the embedded Mezzo session-lock policy service.
    pub trusted_lock_service: bool,
    /// Set only for the embedded sunlight-kv daemon. It may resolve the real
    /// credentials of an IPC caller through the narrow KV credential syscall.
    pub trusted_kv_service: bool,
    /// Set only for the embedded sunlight-clipd daemon. It may resolve the
    /// kernel-authenticated session binding of an IPC caller through the narrow
    /// clipboard credential syscall.
    pub trusted_clipboard_service: bool,
    /// Set only for the kernel-loaded TTY/login session service.
    pub trusted_tty_session_service: bool,
    /// Set only for the native desktop session manager service.
    pub trusted_session_service: bool,
    /// Kernel-installed identities derived from exact embedded executable
    /// paths. These are provenance markers, not process-name checks.
    pub trusted_wiseowl_braind: bool,
    pub trusted_wiseowl_console: bool,
    pub trusted_control_panel: bool,
    /// Set only for the kernel-loaded online-accounts broker. It is the sole
    /// identity permitted to call the account-broker caller-role syscall.
    pub trusted_account_broker: bool,
    /// Trust-chain markers used only for the authenticated-session broker.
    pub trusted_service_manager: bool,
    pub trusted_auth_broker: bool,
    pub trusted_vfs_service: bool,
    /// Withdrawable metadata admission, selected by boot provenance or an
    /// authenticated retained-object spawn/exec handoff.
    pub vfs_root_metadata: bool,
    #[cfg(feature = "vfs_c2e_candidate")]
    pub(crate) vfs_shared_cwd_join: Option<crate::ipc::vfs_registration::SharedCwdJoin>,
    #[cfg(feature = "vfs_c2e_candidate")]
    pub(crate) vfs_shared_cwd_join_allowed: bool,
    /// Boot provenance for initial `/` provisioning. Derived profiles never
    /// acquire this role, so service replacement cannot widen their roots.
    pub vfs_boot_root: bool,
    /// An opaque service root replaced the boot root; the kernel cannot
    /// project its mount table into that view.
    pub vfs_root_rebased: bool,
    /// The shared cwd is owned by the opt-in Downloads authority.
    pub vfs_downloads_cwd: bool,
    /// Sticky native StatPath routing choice. Withdrawal and exec must not
    /// restore kernel traversal. Selected parents pass this choice to children.
    pub vfs_stat_routed: bool,
    /// Sticky native regular-file routing choice for explicitly selected
    /// callers. Descriptor inheritance and close-on-exec transfer are not yet
    /// implemented, so this stays off until a caller is proven to survive it.
    pub vfs_file_routed: bool,
    /// Kernel-provenance service identity key (`name_to_u64` of the registered
    /// service name), or 0 for user/unknown processes. Supplied to trusted
    /// brokers (e.g. sunlight-kv) so callers can be classified as
    /// `Caller::Service(key)` without trusting user-supplied names.
    pub service_identity: u64,
    application_instance: Option<application_instance::ApplicationInstance>,
    /// This image may publish the executing stack's discovery snapshot only.
    pub(crate) trusted_network_discovery: bool,
    /// When set, this process may only resolve nameserver entries that map to
    /// the declared service capability profile.
    pub service_lookup_restrictions: Option<u64>,
    /// Next free virtual address for anonymous `mmap(addr=0)` allocations.
    /// 0 means "uninitialized"; the mmap handler lazily seeds it to the
    /// mmap region base on first use and bumps it per mapping so successive
    /// anonymous mappings don't alias the same VA range.
    pub mmap_next: u64,
    pub sched_type: u8, // SCHED_NORMAL=0, SCHED_FIFO=1 for real-time bypass
    pub weight: u32,    // CFS weight (default 1024)
    pub cpu_mask: u64,  // CPU affinity mask

    // === SMP scheduler fast-path fields ===
    /// Which logical CPU currently has this process as its current_task.
    /// u8::MAX means not currently running on any core.
    pub owning_core: u8,
    /// Which logical CPU's run-queue this process is enqueued in.
    /// u8::MAX means not in any ready queue.
    pub queued_on_core: u8,
    /// Last CPU to pin this saved context's physical outgoing stack. A stale
    /// value is harmless: the stable per-CPU handoff slot must also match.
    pub stack_handoff_core: u8,

    // === BORE Scheduling Metrics (Phase 3.0) ===
    /// Burst score: 0-1024 (0=interactive, 1024=CPU-bound)
    /// Lower scores → moved to HIGH priority queue
    pub burst_score: u32,
    /// Ticks consumed in current timeslice (0-10)
    pub timeslice_used: u32,
    /// Unexpired RR service entitlement after a forced priority interruption.
    pub(crate) slice_credit: Option<crate::sched::quantum::Credit>,
    /// An external Ready publication not yet satisfied by a dispatch. Internal
    /// RR rotation/residual requeue must never create another wake entitlement.
    pub(crate) priority_wake_pending: bool,
    /// Global tick counter when this process last ran
    pub last_run_tick: u64,
    /// C1 diagnostic timestamp for the current runnable interval.
    #[cfg(feature = "scheduler_perf_diag")]
    pub perf_ready_since_ns: u64,
    #[cfg(feature = "scheduler_perf_diag")]
    pub perf_ready_cpu: u8,
    /// Ticks spent blocked on IPC/IO (for interactivity detection)
    pub io_wait_time: u32,
    /// Latency bonus ticks for interactive processes (-50..+50)
    pub interactive_bonus: i32,
    /// Global tick when this process entered BlockedOnIpc state
    pub block_start_tick: u64,
    /// Counter for aging mechanism (prevent starvation)
    pub aging_counter: u32,
    /// Child pid this process is blocked in `waitpid` on, if any. Used to wake
    /// the parent from `BlockedOnIpc` when that child exits, instead of having
    /// the parent busy-spin in a yield loop.
    pub wait_child: Option<usize>,
    pub(crate) child_wait: ChildWait,

    /// TTY tab this process is attached to, if any. Set when the shell is
    /// spawned for a tab and inherited by children, so a spawned app's fd0/fd1
    /// route to that tab's kernel stdin/stdout rings (see process::tty_io).
    pub tty_tab: Option<u8>,
    /// Generation of the controlling PTY session. Zero denotes the legacy
    /// framebuffer TTY attachment, which has no PTY-broker identity.
    pub tty_generation: u64,

    /// Shared memory regions this process owns (via shm_alloc / shm_create).
    pub owned_shared: alloc::vec::Vec<crate::memory::shared::SharedRegion>,
    /// Shared memory regions this process currently has mapped via tokens (owner + receivers).
    /// (token, base_virt, size_in_bytes)
    pub mapped_shared:
        alloc::vec::Vec<(crate::capability::CapabilityToken, x86_64::VirtAddr, usize)>,

    // === Scheduler bug-fix / feature fields ===
    /// Watchdog: maximum runtime per quantum, in ticks. None = disabled. [FEAT-1]
    pub wd_period_ticks: Option<u64>,
    /// Nice-weighted counter for RoundRobin promotion/demotion. [FEAT-3]
    pub counter: i32,
    /// Guards against double starvation boost within a single pick(). [FEAT-3]
    pub aging_boosted_this_pick: bool,
    /// Quantum override set on promotion, consumed by tick(). [FEAT-3]
    pub quantum_override: Option<u32>,

    // === CPU Accounting (for sunlight-top and scheduler) ===
    /// Total CPU runtime consumed by this process, in nanoseconds (monotonic).
    pub cpu_runtime_ns: u64,
    #[cfg(all(debug_assertions, feature = "fastlane_measurement_test"))]
    pub measurement: crate::capability::channel_shared_ring::ActorCounters,
    /// Bounded D3.8-W diagnostics: Ready publications, IPC-state publications,
    /// receive deadline expirations and call deadline expirations. Per incarnation.
    #[cfg(feature = "cpu_accounting_diag")]
    pub wake_audit: [u64; 4],
    /// Open execution interval, including the tail of a blocking syscall.
    pub cpu_charge_since: Option<u64>,
    /// Monotonic burst-policy clock. Cleared at block/yield; independent of
    /// the execution interval so accounting cannot change churn decisions.
    pub last_start_ns: u64,

    /// Current working directory, used to resolve relative paths in sys_open/chdir/getcwd.
    pub cwd: alloc::string::String,
    /// True while a finished task still has kernel-side resources pending
    /// final reclamation after its address space is no longer active.
    pub exit_cleanup_pending: bool,
    /// Generation, private frames, page tables and free PMM frames at completed
    /// reap. Kept after AddressSpace::identity is invalidated, until slot reuse.
    pub service_reap_receipt: [u64; 4],
    /// A cooperative service's small reaped slot is retained until its manager
    /// consumes the receipt, or that manager itself is reaped.
    pub service_reap_watcher: Option<(usize, u64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessState {
    Ready,
    Running,
    Suspended,
    Finished,
    /// Fully reaped: kernel resources cleaned, slot is reusable by add_process.
    Reaped,
    BlockedOnIpc,
    /// Blocked waiting for a timer/sleep to expire. [FEAT-2]
    BlockedOnTimer,
    BlockedOnDeadline,
    /// Blocked waiting for I/O completion. [FEAT-2]
    BlockedOnIo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueTier {
    High,
    Medium,
    Low,
}

/// A capability held by a process.
#[derive(Debug, Clone, Copy)]
pub struct Capability {
    pub token: u64,
    pub endpoint_id: u32,
    pub can_send: bool,
    pub can_recv: bool,
    pub can_grant: bool,
}

/// Fully owned, unpublished resources. Moving this value into a Process does
/// not allocate; failed preparation drops it before descriptor adoption.
pub(crate) struct ThreadResources {
    pub fd_table: alloc::boxed::Box<fd_table::FdTable>,
    pub env: env::EnvMap,
    pub capabilities: Vec<Capability>,
    pub kernel_stack: alloc::boxed::Box<[u8; KERNEL_STACK_SIZE]>,
    pub cwd: alloc::string::String,
    pub uid: u32,
    pub gid: u32,
    pub nice: i8,
    pub tty_tab: Option<u8>,
    pub tty_generation: u64,
}

impl Process {
    /// Detach a futex registration before any wake, exit or slot reuse.
    /// The scheduler lock serializes this with registration and timeout scans.
    pub(crate) fn clear_futex_wait(&mut self) {
        self.complete_futex_wait(0);
        self.native_futex_result = None;
        self.futex_return_pending = None;
    }

    /// The first serialized completion detaches the registration and owns its
    /// result. Subsequent generic wake bookkeeping cannot overwrite it.
    pub(crate) fn complete_futex_wait(&mut self, result: u64) {
        #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
        crate::sched::t4a_fixture::completing(self, result);
        if let Some(address) = self.native_futex_wait.take() {
            self.native_futex_result = Some((address, result));
        }
        self.native_futex_deadline = None;
        if let Some(state) = self.linux_state_mut() {
            state.futex_wait = None;
        }
    }

    /// External termination can race an in-flight syscall on another CPU.
    /// Cleanup remains pending until that CPU safely releases this task.
    pub(crate) fn is_exiting(&self) -> bool {
        self.exit_cleanup_pending
            || (self.native_group_owner() && self.native_group_exit.is_some())
            || matches!(self.state, ProcessState::Finished | ProcessState::Reaped)
    }

    pub(crate) fn native_group_owner(&self) -> bool {
        self.owns_address_space && self.linux_tgid.is_none() && !self.is_linux_compat()
    }

    pub(crate) fn retained_native_group_live(&self) -> bool {
        self.native_group_owner()
            && self.state == ProcessState::Finished
            && self.native_group_exit.is_none()
    }

    /// Session/PTY supervision follows the retained group, not its first task.
    pub(crate) fn process_lifetime_live(&self) -> bool {
        self.state != ProcessState::Reaped
            && if self.native_group_owner() {
                self.native_group_exit.is_none()
            } else {
                !self.is_exiting()
            }
    }

    /// Parent waits concern group completion; Finished alone is task death.
    pub(crate) fn wait_exit_code(&self) -> Option<i32> {
        if self.native_group_owner() {
            self.native_group_exit
        } else if matches!(self.state, ProcessState::Finished | ProcessState::Reaped) {
            Some(self.exit_code)
        } else {
            None
        }
    }

    pub fn is_linux_compat(&self) -> bool {
        matches!(self.personality, ProcessPersonality::Linux(_))
    }

    pub fn linux_state(&self) -> Option<&LinuxProcessState> {
        match &self.personality {
            ProcessPersonality::Linux(state) => Some(state),
            ProcessPersonality::Native => None,
        }
    }

    pub fn linux_state_mut(&mut self) -> Option<&mut LinuxProcessState> {
        match &mut self.personality {
            ProcessPersonality::Linux(state) => Some(state),
            ProcessPersonality::Native => None,
        }
    }

    /// Returns the process name as a `&str`, interpreting the fixed byte array
    /// up to the first NUL byte.
    pub fn name_str(&self) -> &str {
        let len = self.name.iter().position(|&b| b == 0).unwrap_or(32);
        core::str::from_utf8(&self.name[..len]).unwrap_or("?")
    }

    /// Create a new user process with its own address space.
    /// SAFETY: `hhdm_offset` must be the correct HHDM base.
    pub unsafe fn new(
        pid: usize,
        ppid: usize,
        name: &str,
        pmm: &mut PhysicalMemoryManager,
        hhdm_offset: VirtAddr,
    ) -> Self {
        Self::try_new(pid, ppid, name, pmm, hhdm_offset)
            .expect("boot process address-space allocation failed")
    }

    /// Fallible process construction for syscall-reachable spawn/exec paths.
    /// SAFETY: `hhdm_offset` must be the correct HHDM base.
    pub unsafe fn try_new(
        pid: usize,
        ppid: usize,
        name: &str,
        pmm: &mut PhysicalMemoryManager,
        hhdm_offset: VirtAddr,
    ) -> Result<Self, address_space::MappingError> {
        Self::try_new_with_checkpoint(pid, ppid, name, pmm, hhdm_offset, || Ok(()))
    }

    pub(crate) unsafe fn try_new_with_checkpoint(
        pid: usize,
        ppid: usize,
        name: &str,
        pmm: &mut PhysicalMemoryManager,
        hhdm_offset: VirtAddr,
        mut checkpoint: impl FnMut() -> Result<(), address_space::MappingError>,
    ) -> Result<Self, address_space::MappingError> {
        use address_space::MappingError::FrameAllocationFailed;

        checkpoint()?;
        let kernel_stack = try_kernel_stack().map_err(|_| FrameAllocationFailed)?;
        checkpoint()?;
        let cwd = thread_admission::try_string("/").map_err(|_| FrameAllocationFailed)?;
        checkpoint()?;
        let storage = thread_admission::try_box_uninit().map_err(|_| FrameAllocationFailed)?;
        let mut fd_table = fd_table::FdTable::try_init_boxed(storage, || checkpoint().map_err(|_| ()))
            .map_err(|()| FrameAllocationFailed)?;
        let address_space = match AddressSpace::try_new(pmm, hhdm_offset) {
            Ok(space) => space,
            Err(error) => {
                for fd in 0..3 {
                    fd_table.take(fd).expect("initial spawn descriptor");
                }
                return Err(error);
            }
        };

        let kernel_stack_top = core::ptr::addr_of!(kernel_stack[KERNEL_STACK_SIZE - 1]) as u64 + 1;
        let user_stack_top = USER_STACK_TOP;

        let name_arr = sunlight_ipc::telemetry::executable_name(name.as_bytes());

        Ok(Self {
            pid,
            linux_tgid: None,
            linux_sysv_semadj: None,
            ppid,
            name: name_arr,
            telemetry_started_secs: crate::timekeeping::uptime_secs(),
            proc_start_ticks: crate::timekeeping::global_ticks(),
            proc_reaped_runtime_ns: 0,
            proc_executable: None,
            proc_args: alloc::vec::Vec::new(),
            state: ProcessState::Ready,
            address_space,
            owns_address_space: true,
            native_group_exit: None,
            native_thread: false,
            native_futex_wait: None,
            native_futex_deadline: None,
            native_futex_result: None,
            sleep_wait: None,
            absolute_receive: None,
            #[cfg(feature = "time_hr_smp_test")]
            absolute_receive_trace: [0; 24],
            #[cfg(feature = "time_hr_smp_test")]
            hr06a_send: [0; 8],
            #[cfg(feature = "time_hr_smp_test")]
            hr06a_close: [0; 5],
            #[cfg(feature = "time_hr_smp_test")]
            absolute_receive_kill_ticket: None,
            #[cfg(feature = "time_hr_smp_test")]
            sleep_trace: [0; 4],
            futex_return_pending: None,
            native_pipe_wait: None,
            native_pipe_poll_wait: false,
            native_poll_wake_tick: None,
            native_poll_deadline: None,
            tty_write_wait: None,
            tty_read_wait: None,
            native_shared_owner: None,
            shared_quota_owner: None,
            account_membership: None,
            observed_desktop: None,
            system_allocation: false,
            capabilities: Vec::new(),
            kernel_stack: Some(kernel_stack),
            kernel_stack_top,
            user_stack_top,
            entry_point: 0,
            context_rsp: 0,
            fs_base: 0,
            fx_state: crate::arch::x86_64::cpu::FxState::initial(),
            uid: 0,
            gid: 0,
            nice: 0,
            exit_code: 0,
            env: env::EnvMap::new(),
            ipc_queue: VecDeque::new(),
            ipc_endpoint: None,
            #[cfg(all(debug_assertions, feature = "native_doorbell_test"))]
            doorbell_wait: None,
            #[cfg(all(debug_assertions, feature = "fastlane_doorbell_test"))]
            fastlane_bell: None,
            #[cfg(all(debug_assertions, feature = "fastlane_contract_test"))]
            contract_service: None,
            ipc_reply: None,
            pending_call: None,
            ipc_call_outcome: None,
            ipc_call_generation: 0,
            ipc_next_deadline_tick: None,
            ipc_deadline: None,
            ipc_recv_deadline: None,
            ipc_recv_timeout: None,
            ipc_recv_generation: 0,
            personality: ProcessPersonality::Native,
            pending_reply_wait: None,
            ipc_reply_target: None,
            deferred_reply_targets: VecDeque::new(),
            next_deferred_reply_token: 0,
            fd_table,
            capability_mode: false,
            foreground: foreground::Foreground::for_process(),
            signal_state: signal::SignalState::new(),
            native_signal: native_signal::State::default(),
            linux_signal: Default::default(),
            trusted_display_service: false,
            trusted_swap_admin_service: false,
            trusted_zram_diagnostic: false,
            trusted_pty_service: false,
            trusted_lock_service: false,
            trusted_kv_service: false,
            trusted_clipboard_service: false,
            trusted_tty_session_service: false,
            trusted_session_service: false,
            trusted_wiseowl_braind: false,
            trusted_wiseowl_console: false,
            trusted_control_panel: false,
            trusted_account_broker: false,
            trusted_service_manager: false,
            trusted_auth_broker: false,
            trusted_vfs_service: false,
            vfs_root_metadata: false,
            #[cfg(feature = "vfs_c2e_candidate")]
            vfs_shared_cwd_join: None,
            #[cfg(feature = "vfs_c2e_candidate")]
            vfs_shared_cwd_join_allowed: false,
            vfs_boot_root: false,
            vfs_root_rebased: false,
            vfs_downloads_cwd: false,
            vfs_stat_routed: false,
            vfs_file_routed: false,
            service_identity: 0,
            application_instance: None,
            trusted_network_discovery: false,
            service_lookup_restrictions: None,
            mmap_next: 0,
            sched_type: 0,           // SCHED_NORMAL
            weight: 1024,            // default CFS weight
            cpu_mask: u64::MAX,      // all CPUs
            owning_core: u8::MAX,    // not running on any core
            queued_on_core: u8::MAX, // not in any ready queue
            stack_handoff_core: u8::MAX,
            burst_score: 256, // Start at MEDIUM tier (interactive bias)
            slice_credit: None,
            priority_wake_pending: false,
            timeslice_used: 0, // Fresh quantum
            last_run_tick: 0,  // Will be set on first run
            #[cfg(feature = "scheduler_perf_diag")]
            perf_ready_since_ns: 0,
            #[cfg(feature = "scheduler_perf_diag")]
            perf_ready_cpu: u8::MAX,
            io_wait_time: 0,       // No wait yet
            interactive_bonus: 20, // Assume interactive initially
            block_start_tick: 0,   // Not blocked yet
            aging_counter: 0,      // No aging yet
            wait_child: None,      // Not waiting on a child
            child_wait: ChildWait::Untracked,
            tty_tab: None,         // Attached to a TTY tab only when spawned for one
            tty_generation: 0,
            owned_shared: alloc::vec::Vec::new(),
            mapped_shared: alloc::vec::Vec::new(),
            wd_period_ticks: None,
            counter: 0,
            aging_boosted_this_pick: false,
            quantum_override: None,
            cpu_runtime_ns: 0,
            #[cfg(all(debug_assertions, feature = "fastlane_measurement_test"))]
            measurement: crate::capability::channel_shared_ring::ActorCounters::new(),
            #[cfg(feature = "cpu_accounting_diag")]
            wake_audit: [0; 4],
            cpu_charge_since: None,
            last_start_ns: 0,
            cwd,
            exit_cleanup_pending: false,
            service_reap_receipt: [0; 4],
            service_reap_watcher: None,
        })
    }

    /// Build the initial context frame on the kernel stack for first entry.
    /// Layout matches the pop order used by `iretq_to_context` and the timer handler.
    pub fn init_context(&mut self, entry_point: u64, user_stack_top: u64) {
        self.entry_point = entry_point;
        self.user_stack_top = user_stack_top;

        // Frame layout (from context_rsp upward):
        // [+0]   r15
        // [+8]   r14
        // [+16]  r13
        // [+24]  r12
        // [+32]  rbp
        // [+40]  rbx
        // [+48]  r11
        // [+56]  r10
        // [+64]  r9
        // [+72]  r8
        // [+80]  rdi
        // [+88]  rsi
        // [+96]  rdx
        // [+104] rcx
        // [+112] rax
        // [+120] RIP
        // [+128] CS
        // [+136] RFLAGS
        // [+144] RSP
        // [+152] SS
        const FRAME_SIZE: u64 = 160;

        let frame_base = self.kernel_stack_top - FRAME_SIZE;
        self.context_rsp = frame_base;

        // SAFETY: frame_base is within the allocated kernel stack.
        unsafe {
            let base = frame_base as *mut u64;
            // 15 GPRs (all zero)
            for i in 0..15 {
                base.add(i).write_volatile(0);
            }
            // RIP
            base.add(15).write_volatile(entry_point);
            // CS (Ring 3 code)
            base.add(16).write_volatile(0x2B);
            // RFLAGS (IF set)
            base.add(17).write_volatile(0x202);
            // RSP (user stack top)
            base.add(18).write_volatile(user_stack_top);
            // SS (Ring 3 data)
            base.add(19).write_volatile(0x23);
        }
    }

    /// Create a new thread that shares the parent's address space and ledger.
    ///
    /// Unlike `Process::new`, this does not allocate a new page table. The
    /// checked shared handle wraps the existing root and MM-2C ledger. The caller is
    /// responsible for calling `init_context` + `set_initial_args` afterwards.
    ///
    pub fn new_thread(
        pid: usize,
        ppid: usize,
        name: &str,
        shared_address_space: address_space::SharedAddressSpaceHandle,
        fd_table: alloc::boxed::Box<fd_table::FdTable>,
        env: env::EnvMap,
        uid: u32,
        gid: u32,
        nice: i8,
        capabilities: Vec<Capability>,
        tty_tab: Option<u8>,
        tty_generation: u64,
    ) -> Self {
        Self::thread_with_resources(
            pid,
            ppid,
            name,
            shared_address_space,
            ThreadResources {
                fd_table,
                env,
                uid,
                gid,
                nice,
                capabilities,
                tty_tab,
                tty_generation,
                kernel_stack: new_kernel_stack(),
                cwd: alloc::string::String::from("/"),
            },
        )
    }

    pub fn thread_with_resources(
        pid: usize,
        ppid: usize,
        name: &str,
        shared_address_space: address_space::SharedAddressSpaceHandle,
        resources: ThreadResources,
    ) -> Self {
        let ThreadResources {
            fd_table,
            env,
            capabilities,
            kernel_stack,
            cwd,
            uid,
            gid,
            nice,
            tty_tab,
            tty_generation,
        } = resources;
        let address_space = address_space::AddressSpace::from_shared(shared_address_space);
        let kernel_stack_top = core::ptr::addr_of!(kernel_stack[KERNEL_STACK_SIZE - 1]) as u64 + 1;

        let name_arr = sunlight_ipc::telemetry::executable_name(name.as_bytes());

        Self {
            pid,
            linux_tgid: None,
            linux_sysv_semadj: None,
            ppid,
            name: name_arr,
            telemetry_started_secs: crate::timekeeping::uptime_secs(),
            proc_start_ticks: crate::timekeeping::global_ticks(),
            proc_reaped_runtime_ns: 0,
            proc_executable: None,
            proc_args: alloc::vec::Vec::new(),
            state: ProcessState::Ready,
            address_space,
            owns_address_space: false,
            native_group_exit: None,
            native_thread: false,
            native_futex_wait: None,
            native_futex_deadline: None,
            native_futex_result: None,
            sleep_wait: None,
            absolute_receive: None,
            #[cfg(feature = "time_hr_smp_test")]
            absolute_receive_trace: [0; 24],
            #[cfg(feature = "time_hr_smp_test")]
            hr06a_send: [0; 8],
            #[cfg(feature = "time_hr_smp_test")]
            hr06a_close: [0; 5],
            #[cfg(feature = "time_hr_smp_test")]
            absolute_receive_kill_ticket: None,
            #[cfg(feature = "time_hr_smp_test")]
            sleep_trace: [0; 4],
            futex_return_pending: None,
            native_pipe_wait: None,
            native_pipe_poll_wait: false,
            native_poll_wake_tick: None,
            native_poll_deadline: None,
            tty_write_wait: None,
            tty_read_wait: None,
            native_shared_owner: None,
            shared_quota_owner: None,
            account_membership: None,
            observed_desktop: None,
            system_allocation: false,
            capabilities,
            kernel_stack: Some(kernel_stack),
            kernel_stack_top,
            user_stack_top: 0,
            entry_point: 0,
            context_rsp: 0,
            fs_base: 0,
            fx_state: crate::arch::x86_64::cpu::FxState::initial(),
            uid,
            gid,
            nice,
            exit_code: 0,
            env,
            ipc_queue: VecDeque::new(),
            ipc_endpoint: None,
            #[cfg(all(debug_assertions, feature = "native_doorbell_test"))]
            doorbell_wait: None,
            #[cfg(all(debug_assertions, feature = "fastlane_doorbell_test"))]
            fastlane_bell: None,
            #[cfg(all(debug_assertions, feature = "fastlane_contract_test"))]
            contract_service: None,
            ipc_reply: None,
            pending_call: None,
            ipc_call_outcome: None,
            ipc_call_generation: 0,
            ipc_next_deadline_tick: None,
            ipc_deadline: None,
            ipc_recv_deadline: None,
            ipc_recv_timeout: None,
            ipc_recv_generation: 0,
            personality: ProcessPersonality::Native,
            pending_reply_wait: None,
            ipc_reply_target: None,
            deferred_reply_targets: VecDeque::new(),
            next_deferred_reply_token: 0,
            fd_table,
            capability_mode: false,
            foreground: foreground::Foreground::for_process(),
            signal_state: signal::SignalState::new(),
            native_signal: native_signal::State::default(),
            linux_signal: Default::default(),
            trusted_display_service: false,
            trusted_swap_admin_service: false,
            trusted_zram_diagnostic: false,
            trusted_pty_service: false,
            trusted_lock_service: false,
            trusted_kv_service: false,
            trusted_clipboard_service: false,
            trusted_tty_session_service: false,
            trusted_session_service: false,
            trusted_wiseowl_braind: false,
            trusted_wiseowl_console: false,
            trusted_control_panel: false,
            trusted_account_broker: false,
            trusted_service_manager: false,
            trusted_auth_broker: false,
            trusted_vfs_service: false,
            vfs_root_metadata: false,
            #[cfg(feature = "vfs_c2e_candidate")]
            vfs_shared_cwd_join: None,
            #[cfg(feature = "vfs_c2e_candidate")]
            vfs_shared_cwd_join_allowed: false,
            vfs_boot_root: false,
            vfs_root_rebased: false,
            vfs_downloads_cwd: false,
            vfs_stat_routed: false,
            vfs_file_routed: false,
            service_identity: 0,
            application_instance: None,
            trusted_network_discovery: false,
            service_lookup_restrictions: None,
            mmap_next: 0,
            sched_type: 0,
            weight: 1024,
            cpu_mask: u64::MAX,
            owning_core: u8::MAX,
            queued_on_core: u8::MAX,
            stack_handoff_core: u8::MAX,
            burst_score: 256,
            slice_credit: None,
            priority_wake_pending: false,
            timeslice_used: 0,
            last_run_tick: 0,
            #[cfg(feature = "scheduler_perf_diag")]
            perf_ready_since_ns: 0,
            #[cfg(feature = "scheduler_perf_diag")]
            perf_ready_cpu: u8::MAX,
            io_wait_time: 0,
            interactive_bonus: 20,
            block_start_tick: 0,
            aging_counter: 0,
            wait_child: None,
            child_wait: ChildWait::Untracked,
            tty_tab,
            tty_generation,
            owned_shared: Vec::new(),
            mapped_shared: Vec::new(),
            wd_period_ticks: None,
            counter: 0,
            aging_boosted_this_pick: false,
            quantum_override: None,
            cpu_runtime_ns: 0,
            #[cfg(all(debug_assertions, feature = "fastlane_measurement_test"))]
            measurement: crate::capability::channel_shared_ring::ActorCounters::new(),
            #[cfg(feature = "cpu_accounting_diag")]
            wake_audit: [0; 4],
            cpu_charge_since: None,
            last_start_ns: 0,
            cwd,
            exit_cleanup_pending: false,
            service_reap_receipt: [0; 4],
            service_reap_watcher: None,
        }
    }

    /// Set initial userspace argument registers for a freshly initialized context.
    pub fn set_initial_args(&mut self, rdi: u64, rsi: u64, rdx: u64, rcx: u64) {
        unsafe {
            let base = self.context_rsp as *mut u64;
            base.add(10).write_volatile(rdi);
            base.add(11).write_volatile(rsi);
            base.add(12).write_volatile(rdx);
            base.add(13).write_volatile(rcx);
        }
    }

    /// Determine which priority queue this process belongs to based on burst_score
    pub fn get_queue_tier(&self) -> QueueTier {
        match self.burst_score {
            0..=256 => QueueTier::High,     // Interactive
            257..=768 => QueueTier::Medium, // Mixed
            769..=1024 => QueueTier::Low,   // CPU-bound
            _ => QueueTier::Low,            // Clamp to Low for out-of-range values
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChildWait {
    Untracked,
    Pending,
    Consumed,
}
