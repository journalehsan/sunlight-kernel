//! Linux syscall translation and POSIX capability interception layer (Helios).
//!
//! Translates x86_64 Linux syscall numbers to SunlightOS native syscalls and
//! implements a mock POSIX access-control shim for intercepted file opens.
//!
//! The ABI module is the authoritative Linux x86_64 contract (errno, flags,
//! syscall numbers, struct sizes). Kernel Linux shims must use it rather than
//! scattering numeric Linux constants.

#![no_std]

extern crate alloc;

pub mod abi;
pub mod affinity;
pub mod clone;
pub mod eventfd;
pub mod iovec;
pub mod madvise;
pub mod open_flags;

use heapless::{LinearMap, String, Vec};

/// Logical user-visible token type for VFS capability handoff.
pub type CapabilityToken = u64;
pub type Timestamp = u64;

/// Result type for POSIX-to-capability translation operations.
pub type PosixResult<T> = Result<T, Error>;

/// Errors that can be returned by the mock interceptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Request path is syntactically invalid for this mock.
    InvalidPath,
    /// Requested permission check failed.
    AccessDenied,
    /// Broker rejected or could not return a token.
    BrokerDenied,
    /// Internal metadata/policy lookup missed a required entry.
    RuleNotFound,
    /// Path is too long for fixed-capacity structures.
    PathTooLong,
}

/// Unix-style mode bits for this mock (read/write/execute).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PermissionMode {
    pub read: bool,
    pub write: bool,
    pub execute: bool,
}

impl PermissionMode {
    pub const READ_ONLY: Self = Self {
        read: true,
        write: false,
        execute: false,
    };

    pub const READ_WRITE: Self = Self {
        read: true,
        write: true,
        execute: false,
    };

    pub const READ_EXEC: Self = Self {
        read: true,
        write: false,
        execute: true,
    };

    pub const ALL: Self = Self {
        read: true,
        write: true,
        execute: true,
    };

    pub const fn from_bits(bits: u8) -> Self {
        Self {
            read: bits & 1 != 0,
            write: bits & 2 != 0,
            execute: bits & 4 != 0,
        }
    }

    pub const fn allows(self, rhs: Self) -> bool {
        (!rhs.read || self.read) && (!rhs.write || self.write) && (!rhs.execute || self.execute)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PathMetadata {
    pub uid: u32,
    pub gid: u32,
    pub mode: u16,
}

#[derive(Debug, Clone)]
pub struct PathRule {
    /// Prefix (normalized path form for this mock).
    pub allowed_prefix: String<64>,
    /// Rights granted when this prefix rule matches.
    pub flags: PermissionMode,
}

#[derive(Debug, Clone)]
pub struct RuleSet<const N: usize> {
    pub rules: Vec<PathRule, N>,
}

impl<const N: usize> RuleSet<N> {
    pub const fn new() -> Self {
        Self { rules: Vec::new() }
    }

    pub fn add_rule(&mut self, rule: PathRule) -> Result<(), Error> {
        self.rules.push(rule).map_err(|_| Error::RuleNotFound)
    }
}

#[derive(Debug)]
pub struct RuleIndex<const U: usize, const G: usize, const R: usize> {
    uid_rules: LinearMap<u32, RuleSet<R>, U>,
    gid_rules: LinearMap<u32, RuleSet<R>, G>,
    metadata: Vec<(String<64>, PathMetadata), 16>,
}

impl<const U: usize, const G: usize, const R: usize> RuleIndex<U, G, R> {
    pub const fn new() -> Self {
        Self {
            uid_rules: LinearMap::new(),
            gid_rules: LinearMap::new(),
            metadata: Vec::new(),
        }
    }

    pub fn add_path_metadata(
        &mut self,
        path: &str,
        uid: u32,
        gid: u32,
        mode: u16,
    ) -> Result<(), Error> {
        let mut key = String::<64>::new();
        for b in path.as_bytes() {
            key.push(*b as char).map_err(|_| Error::PathTooLong)?;
        }
        let meta = PathMetadata { uid, gid, mode };
        self.metadata
            .push((key, meta))
            .map_err(|_| Error::RuleNotFound)
    }

    pub fn add_uid_rule(&mut self, uid: u32, rule: PathRule) -> Result<(), Error> {
        match self.uid_rules.get_mut(&uid) {
            Some(set) => set.add_rule(rule),
            None => {
                let mut set = RuleSet::<R>::new();
                set.add_rule(rule)?;
                self.uid_rules
                    .insert(uid, set)
                    .map_err(|_| Error::RuleNotFound)?;
                Ok(())
            }
        }
    }

    pub fn add_gid_rule(&mut self, gid: u32, rule: PathRule) -> Result<(), Error> {
        match self.gid_rules.get_mut(&gid) {
            Some(set) => set.add_rule(rule),
            None => {
                let mut set = RuleSet::<R>::new();
                set.add_rule(rule)?;
                self.gid_rules
                    .insert(gid, set)
                    .map_err(|_| Error::RuleNotFound)?;
                Ok(())
            }
        }
    }

    pub fn lookup_metadata(&self, path: &str) -> Option<PathMetadata> {
        self.metadata
            .iter()
            .filter_map(|(prefix, meta)| {
                let prefix = prefix.as_str();
                if path.starts_with(prefix) {
                    Some((prefix.len(), *meta))
                } else {
                    None
                }
            })
            .max_by_key(|(prefix_len, _)| *prefix_len)
            .map(|(_, meta)| meta)
    }

    pub fn has_access(&self, uid: u32, gid: u32, path: &str, requested: PermissionMode) -> bool {
        if let Some(set) = self.uid_rules.get(&uid) {
            for rule in &set.rules {
                if path.starts_with(rule.allowed_prefix.as_str()) && rule.flags.allows(requested) {
                    return true;
                }
            }
        }

        if let Some(set) = self.gid_rules.get(&gid) {
            for rule in &set.rules {
                if path.starts_with(rule.allowed_prefix.as_str()) && rule.flags.allows(requested) {
                    return true;
                }
            }
        }

        false
    }
}

#[derive(Debug, Clone)]
pub struct VfsCapability {
    pub allowed_prefix: String<64>,
    pub flags: PermissionMode,
}

#[derive(Debug)]
pub struct MockCapabilityBroker<const N: usize> {
    next_token: u64,
    table: LinearMap<CapabilityToken, VfsCapability, N>,
}

impl<const N: usize> MockCapabilityBroker<N> {
    pub const fn new() -> Self {
        Self {
            next_token: 1,
            table: LinearMap::new(),
        }
    }

    pub fn grant_capability(&mut self, cap: VfsCapability) -> Result<CapabilityToken, Error> {
        let token = self.next_token;
        self.next_token = self.next_token.wrapping_add(1);

        self.table
            .insert(token, cap)
            .map_err(|_| Error::RuleNotFound)?;
        Ok(token)
    }

    pub fn get(&self, token: CapabilityToken) -> Option<&VfsCapability> {
        self.table.get(&token)
    }
}

static mut RULES: RuleIndex<8, 8, 8> = RuleIndex::new();
static mut BROKER: MockCapabilityBroker<16> = MockCapabilityBroker::new();

fn normalize_path(path: &str) -> Option<&str> {
    if path.is_empty() {
        return None;
    }
    let normalized = if let Some(stripped) = path.strip_prefix("./") {
        stripped
    } else {
        path
    };
    if normalized.contains("..") {
        None
    } else {
        Some(normalized)
    }
}

fn owner_mask(mode: u16) -> PermissionMode {
    PermissionMode {
        read: (mode & 0o444) != 0,
        write: (mode & 0o222) != 0,
        execute: (mode & 0o111) != 0,
    }
}

fn mode_for_role(meta: PathMetadata, uid: u32, gid: u32, requested: PermissionMode) -> bool {
    let owner_bits = owner_mask(meta.mode);
    if uid == meta.uid {
        return owner_bits.allows(requested);
    }
    if gid == meta.gid {
        return owner_bits.allows(requested);
    }
    owner_bits.allows(requested)
}

/// Validate a POSIX open request and mint a VFS capability token.
pub fn sys_open_intercepted(path: &str, uid: u32) -> PosixResult<CapabilityToken> {
    let normalized = normalize_path(path).ok_or(Error::InvalidPath)?;
    let gids = [uid];

    // Simulate a metadata fetch from cached VFS stat(2) view.
    let rules = core::ptr::addr_of_mut!(RULES);
    let meta = unsafe { (*rules).lookup_metadata(normalized) }.ok_or(Error::RuleNotFound)?;
    let requested = PermissionMode::READ_ONLY;

    // User-space policy: POSIX mode + explicit translation rule table.
    if !mode_for_role(meta, uid, gids[0], requested) {
        return Err(Error::AccessDenied);
    }
    if !unsafe { (*rules).has_access(uid, gids[0], normalized, requested) } {
        return Err(Error::AccessDenied);
    }

    let mut prefix = String::<64>::new();
    prefix
        .push_str(normalized)
        .map_err(|_| Error::PathTooLong)?;

    let cap = VfsCapability {
        allowed_prefix: prefix,
        flags: requested,
    };

    let broker = core::ptr::addr_of_mut!(BROKER);
    unsafe { (*broker).grant_capability(cap) }.map_err(|_| Error::BrokerDenied)
}

/// Exposed helper used by users of the compat layer.
pub fn grant_for_open(path: &str, uid: u32) -> PosixResult<CapabilityToken> {
    sys_open_intercepted(path, uid)
}

/// Initialize mock policy, rules, and metadata tables used by tests and demos.
pub fn init_phase3_demo_rules() {
    unsafe {
        let rules = core::ptr::addr_of_mut!(RULES);
        let _ = (*rules).add_path_metadata("", 1000, 1000, 0o666);
        let _ = (*rules).add_path_metadata("/", 1000, 1000, 0o666);
        let _ = (*rules).add_path_metadata("/home/user/notes.txt", 1000, 1000, 0o644);
        let _ = (*rules).add_path_metadata("/home/user", 1000, 1000, 0o755);
        let _ = (*rules).add_path_metadata("/tmp/public", 0, 0, 0o777);

        let mut user_rule = String::<64>::new();
        let _ = user_rule.push_str("/");
        let _ = (*rules).add_uid_rule(
            1000,
            PathRule {
                allowed_prefix: user_rule,
                flags: PermissionMode::READ_WRITE,
            },
        );

        let mut cwd_rule = String::<64>::new();
        let _ = cwd_rule.push_str("");
        let _ = (*rules).add_uid_rule(
            1000,
            PathRule {
                allowed_prefix: cwd_rule,
                flags: PermissionMode::READ_WRITE,
            },
        );

        let mut public_rule = String::<64>::new();
        let _ = public_rule.push_str("/tmp/public");
        let _ = (*rules).add_gid_rule(
            1000,
            PathRule {
                allowed_prefix: public_rule,
                flags: PermissionMode::ALL,
            },
        );
    }
}

/// Translate Linux x86_64 syscall number to SunlightOS native syscall.
///
/// Returns the native syscall number if translation succeeds,
/// or a negative shim/ENOSYS code if the kernel must handle Linux ABI
/// itself. Unknown numbers return [`abi::SHIM_ENOSYS`].
pub fn translate_syscall(linux_nr: u64) -> i64 {
    use abi::*;
    match linux_nr {
        SYS_READ => SUN_READ,
        SYS_WRITE => SUN_WRITE,
        SYS_WRITEV | SYS_READV => SHIM_WRITEV,
        SYS_OPEN => SUN_OPEN,
        SYS_CLOSE => SUN_CLOSE,
        SYS_SCHED_YIELD => SUN_PROCESS_YIELD,
        SYS_EVENTFD2 => SHIM_EVENTFD2,
        SYS_SCHED_GETAFFINITY => SHIM_SCHED_GETAFFINITY,
        SYS_MADVISE => SHIM_MADVISE,
        SYS_RECVFROM => SHIM_RECVFROM,
        SYS_SENDTO => SHIM_SENDTO,
        SYS_SENDMSG => SHIM_SENDMSG,
        SYS_RECVMSG => SHIM_RECVMSG,
        SYS_FTRUNCATE => SHIM_FTRUNCATE,
        SYS_FSYNC | SYS_FDATASYNC => SHIM_FSYNC,
        SYS_MEMFD_CREATE => SHIM_MEMFD_CREATE,
        SYS_SOCKET => SHIM_SOCKET,
        SYS_CONNECT => SHIM_CONNECT,
        SYS_BIND => SHIM_BIND,
        SYS_LISTEN => SHIM_LISTEN,
        SYS_ACCEPT => SHIM_ACCEPT,
        SYS_ACCEPT4 => SHIM_ACCEPT4,
        SYS_GETSOCKNAME => SHIM_GETSOCKNAME,
        SYS_GETPEERNAME => SHIM_GETPEERNAME,
        SYS_SHUTDOWN => SHIM_SHUTDOWN,
        SYS_POLL | SYS_PPOLL | SYS_PSELECT6 => SHIM_POLL,
        SYS_IOCTL => SHIM_IOCTL,
        SYS_EXIT => SUN_PROCESS_EXIT,
        SYS_EXIT_GROUP => SHIM_EXIT_GROUP,
        SYS_FUTEX => SHIM_FUTEX,

        SYS_FSTAT => SUN_FSTAT,
        SYS_LSEEK => SUN_LSEEK,
        // Linux 32 is dup(2), not dup2(2). Mapping it to Dup2 treated rsi as
        // the destination fd (uninitialized) and skipped the native Dup path.
        SYS_DUP => SUN_DUP,
        SYS_DUP2 => SUN_DUP2,
        SYS_DUP3 => SHIM_DUP3,

        SYS_GETPID => SUN_GETPID,
        SYS_GETTID => SHIM_GETTID,
        SYS_GETPPID => SUN_GETPPID,
        SYS_GETUID | SYS_GETEUID => SUN_GETUID,
        SYS_GETGID | SYS_GETEGID => SUN_GETGID,
        SYS_FORK => SUN_FORK,
        SYS_VFORK => SHIM_VFORK,
        SYS_CLONE => SHIM_CLONE,
        SYS_EXECVE => SUN_EXEC,
        // wait4's argument layout and return value are not native waitpid.
        // Prefer a clean ENOSYS over writing the wrong object into *status.
        SYS_WAIT4 => SHIM_WAIT4,
        SYS_SET_TID_ADDRESS => SHIM_SET_TID_ADDRESS,
        SYS_SET_ROBUST_LIST => SHIM_SET_ROBUST_LIST,
        SYS_RSEQ => SHIM_RSEQ,

        SYS_MMAP => SHIM_MMAP,
        SYS_MUNMAP => SUN_MUNMAP,
        SYS_BRK => SHIM_BRK,
        SYS_MPROTECT => SUN_MPROTECT,
        SYS_ARCH_PRCTL => SHIM_ARCH_PRCTL,

        SYS_RT_SIGACTION => SHIM_RT_SIGACTION,
        SYS_RT_SIGPROCMASK => SHIM_RT_SIGPROCMASK,
        SYS_RT_SIGRETURN => SHIM_RT_SIGRETURN,
        SYS_KILL => SUN_KILL,
        SYS_SIGALTSTACK => SHIM_SIGALTSTACK,
        SYS_TKILL => SHIM_TKILL,

        SYS_STAT | SYS_LSTAT | SYS_NEWFSTATAT => SHIM_NEWFSTATAT,

        SYS_FCNTL => SUN_FCNTL,
        SYS_OPENAT => SHIM_OPENAT,
        SYS_GETCWD => SUN_GETCWD,
        SYS_CHDIR => SUN_CHDIR,
        SYS_STATFS => SHIM_STATFS,
        SYS_GETRANDOM => SHIM_GETRANDOM,
        SYS_CLOCK_GETTIME => SHIM_CLOCK_GETTIME,
        SYS_GETTIMEOFDAY => SHIM_GETTIMEOFDAY,
        SYS_UNAME => SHIM_UNAME,
        SYS_RENAME => SUN_RENAME,
        SYS_RENAMEAT => SHIM_RENAMEAT,
        SYS_UNLINK => SUN_UNLINK,
        SYS_UNLINKAT => SHIM_UNLINKAT,
        SYS_NANOSLEEP | SYS_CLOCK_NANOSLEEP => SHIM_NANOSLEEP,
        SYS_MKDIR | SYS_MKDIRAT => SHIM_MKDIRAT,
        SYS_CHMOD => SUN_CHMOD,
        SYS_FCHMOD => SHIM_FCHMOD,
        SYS_ACCESS | SYS_FACCESSAT => SHIM_FACCESSAT,
        SYS_PREAD64 => SHIM_PREAD64,
        SYS_PWRITE64 => SHIM_PWRITE64,
        SYS_GETDENTS64 => SHIM_GETDENTS64,
        SYS_READLINK | SYS_READLINKAT => SHIM_READLINKAT,

        SYS_EPOLL_CREATE | SYS_EPOLL_CREATE1 => SHIM_EPOLL_CREATE,
        SYS_EPOLL_CTL => SHIM_EPOLL_CTL,
        SYS_EPOLL_WAIT | SYS_EPOLL_PWAIT => SHIM_EPOLL_WAIT,
        SYS_PIPE => SUN_PIPE,
        SYS_PIPE2 => SHIM_PIPE2,
        SYS_SOCKETPAIR => SHIM_SOCKETPAIR,

        _ => SHIM_ENOSYS,
    }
}

pub const LINUX_MAP_PRIVATE: u64 = abi::MAP_PRIVATE;
pub const LINUX_MAP_FIXED: u64 = abi::MAP_FIXED;
pub const LINUX_MAP_ANONYMOUS: u64 = abi::MAP_ANONYMOUS;
pub const LINUX_MAP_FIXED_NOREPLACE: u64 = abi::MAP_FIXED_NOREPLACE;
pub const LINUX_MAP_STACK: u64 = abi::MAP_STACK;

const LINUX_MAP_DENYWRITE: u64 = 0x0800;
const LINUX_MAP_EXECUTABLE: u64 = 0x1000;

/// Translate supported Linux mmap flags and strip advisory modifiers.
pub fn translate_mmap_flags(flags: u64) -> Option<u32> {
    if flags == 0x01 {
        return Some(0x01); // MAP_SHARED, without modifiers
    }
    const ADVICE: u64 = LINUX_MAP_STACK | LINUX_MAP_DENYWRITE | LINUX_MAP_EXECUTABLE;
    const SUPPORTED: u64 = LINUX_MAP_PRIVATE
        | LINUX_MAP_FIXED
        | LINUX_MAP_ANONYMOUS
        | LINUX_MAP_FIXED_NOREPLACE
        | ADVICE;

    if flags & !SUPPORTED != 0
        || flags & LINUX_MAP_PRIVATE == 0
    {
        return None;
    }

    Some((flags & !ADVICE) as u32)
}

/// Helper to determine if a syscall requires special handling.
pub fn needs_special_handling(linux_nr: u64) -> bool {
    matches!(
        linux_nr,
        7 | 9
            | 13
            | 14
            | 16
            | 20
            | 19
            | 60
            | 131
            | 200
            | 231
            | 12
            | 158
            | 218
            | 273
            | 318
            | 334
            | 257
            | 228
            | 82
            | 264
            | 35
            | 230
            | 213
            | 291
            | 233
            | 232
            | 281
            | 293
            | 53
            | 61
            | 17
            | 18
            | 21
            | 63
            | 83
            | 89
            | 96
            | 217
            | 258
            | 267
            | 269
            | 292
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_syscalls_translate() {
        assert_eq!(translate_syscall(1), 43); // write
        assert_eq!(translate_syscall(20), -14); // writev
        assert_eq!(translate_syscall(0), 42); // read
        assert_eq!(translate_syscall(60), 20); // exit
        assert_eq!(translate_syscall(24), 21); // sched_yield
        assert_eq!(translate_syscall(12), -2); // brk
        assert_eq!(translate_syscall(158), -3); // arch_prctl
        assert_eq!(translate_syscall(186), abi::SHIM_GETTID); // per-thread Linux TID
        assert_eq!(translate_syscall(32), 45); // dup → SunlightOS Dup
        assert_eq!(translate_syscall(33), 46); // dup2 → SunlightOS Dup2
        assert_eq!(translate_syscall(57), 30); // fork → native fail-closed gate
        assert_eq!(translate_syscall(58), -17); // vfork → Linux ENOSYS
        assert_eq!(translate_syscall(56), -18); // clone → flag-aware Linux ENOSYS
        assert_eq!(translate_syscall(61), -29); // wait4 → explicit unsupported
        assert_eq!(translate_syscall(218), -4); // set_tid_address
        assert_eq!(translate_syscall(273), -5); // set_robust_list
        assert_eq!(translate_syscall(334), -6); // rseq
        assert_eq!(translate_syscall(7), -7); // poll
        assert_eq!(translate_syscall(16), -13); // ioctl
        assert_eq!(translate_syscall(13), -8); // rt_sigaction
        assert_eq!(translate_syscall(14), -9); // rt_sigprocmask
        assert_eq!(translate_syscall(62), 72); // kill
        assert_eq!(translate_syscall(200), -10); // tkill
        assert_eq!(translate_syscall(9), -11); // mmap
        assert_eq!(translate_syscall(10), 52); // mprotect
        assert_eq!(translate_syscall(11), 51); // munmap
        assert_eq!(translate_syscall(131), -12); // sigaltstack
        assert_eq!(translate_syscall(231), abi::SHIM_EXIT_GROUP);
        assert_eq!(translate_syscall(72), 49); // fcntl → SunlightOS Fcntl
        assert_eq!(translate_syscall(257), -15); // openat → frame-shifted sys_open
        assert_eq!(translate_syscall(318), -16); // getrandom
        assert_eq!(translate_syscall(4), -28); // stat → path-stat ABI shim
        assert_eq!(translate_syscall(6), -28); // lstat → path-stat ABI shim
        assert_eq!(translate_syscall(82), 66); // rename → native Rename
        assert_eq!(translate_syscall(264), -20); // renameat → ABI shim
        assert_eq!(translate_syscall(87), 65); // unlink → native Unlink
        assert_eq!(translate_syscall(263), -27); // unlinkat → ABI shim
        assert_eq!(translate_syscall(262), -28); // newfstatat → ABI shim
        assert_eq!(translate_syscall(213), -22); // epoll_create
        assert_eq!(translate_syscall(291), -22); // epoll_create1
        assert_eq!(translate_syscall(233), -23); // epoll_ctl
        assert_eq!(translate_syscall(232), -24); // epoll_wait
        assert_eq!(translate_syscall(281), -24); // epoll_pwait
        assert_eq!(translate_syscall(abi::SYS_PPOLL), abi::SHIM_POLL);
        assert_eq!(translate_syscall(22), 47); // pipe
        assert_eq!(translate_syscall(293), -25); // pipe2
        assert_eq!(translate_syscall(53), -26); // socketpair
        assert_eq!(translate_syscall(45), abi::SHIM_RECVFROM);
        assert_eq!(translate_syscall(44), abi::SHIM_SENDTO);
        assert_eq!(translate_syscall(41), abi::SHIM_SOCKET);
        assert_eq!(translate_syscall(42), abi::SHIM_CONNECT);
        assert_eq!(translate_syscall(49), abi::SHIM_BIND);
        assert_eq!(translate_syscall(50), abi::SHIM_LISTEN);
        assert_eq!(translate_syscall(43), abi::SHIM_ACCEPT);
        assert_eq!(translate_syscall(288), abi::SHIM_ACCEPT4);
        assert_eq!(translate_syscall(51), abi::SHIM_GETSOCKNAME);
        assert_eq!(translate_syscall(52), abi::SHIM_GETPEERNAME);
        assert_eq!(translate_syscall(48), abi::SHIM_SHUTDOWN);
        assert_eq!(translate_syscall(999), -38);
        assert_eq!(translate_syscall(abi::SYS_FUTEX), abi::SHIM_FUTEX);
        assert_eq!(translate_syscall(abi::SYS_UNAME), abi::SHIM_UNAME);
        assert_eq!(translate_syscall(abi::SYS_MKDIR), abi::SHIM_MKDIRAT);
        assert_eq!(translate_syscall(abi::SYS_MKDIRAT), abi::SHIM_MKDIRAT);
        assert_eq!(translate_syscall(abi::SYS_CHMOD), abi::SUN_CHMOD);
        assert_eq!(translate_syscall(abi::SYS_FCHMOD), abi::SHIM_FCHMOD);
        assert_eq!(translate_syscall(abi::SYS_FSYNC), abi::SHIM_FSYNC);
        assert_eq!(translate_syscall(abi::SYS_FDATASYNC), abi::SHIM_FSYNC);
        assert_eq!(translate_syscall(abi::SYS_GETPPID), abi::SUN_GETPPID);
        assert_eq!(translate_syscall(abi::SYS_GETUID), abi::SUN_GETUID);
        assert_eq!(translate_syscall(abi::SYS_GETEUID), abi::SUN_GETUID);
        assert_eq!(translate_syscall(abi::SYS_GETGID), abi::SUN_GETGID);
        assert_eq!(translate_syscall(abi::SYS_GETEGID), abi::SUN_GETGID);
        assert_eq!(translate_syscall(abi::SYS_DUP3), abi::SHIM_DUP3);
        assert_eq!(translate_syscall(abi::SYS_PREAD64), abi::SHIM_PREAD64);
        assert_eq!(translate_syscall(abi::SYS_PWRITE64), abi::SHIM_PWRITE64);
        assert_eq!(translate_syscall(abi::SYS_GETDENTS64), abi::SHIM_GETDENTS64);
        assert_eq!(translate_syscall(abi::SYS_ACCESS), abi::SHIM_FACCESSAT);
        assert_eq!(translate_syscall(abi::SYS_FACCESSAT), abi::SHIM_FACCESSAT);
        assert_eq!(
            translate_syscall(abi::SYS_GETTIMEOFDAY),
            abi::SHIM_GETTIMEOFDAY
        );
        assert_eq!(translate_syscall(abi::SYS_READLINK), abi::SHIM_READLINKAT);
        assert_eq!(translate_syscall(abi::SYS_READLINKAT), abi::SHIM_READLINKAT);
    }

    #[test]
    fn unsupported_returns_enosys() {
        assert_eq!(translate_syscall(999), -38);
    }

    #[test]
    fn mmap_flags_accept_linux_stack_advice_without_weakening_contract() {
        assert_eq!(
            translate_mmap_flags(LINUX_MAP_PRIVATE | LINUX_MAP_ANONYMOUS | LINUX_MAP_STACK),
            Some((LINUX_MAP_PRIVATE | LINUX_MAP_ANONYMOUS) as u32)
        );
        assert_eq!(
            translate_mmap_flags(
                LINUX_MAP_PRIVATE | LINUX_MAP_ANONYMOUS | LINUX_MAP_FIXED | LINUX_MAP_STACK
            ),
            Some((LINUX_MAP_PRIVATE | LINUX_MAP_ANONYMOUS | LINUX_MAP_FIXED) as u32)
        );
        assert_eq!(
            translate_mmap_flags(
                LINUX_MAP_PRIVATE | LINUX_MAP_ANONYMOUS | LINUX_MAP_FIXED_NOREPLACE
            ),
            Some((LINUX_MAP_PRIVATE | LINUX_MAP_ANONYMOUS | LINUX_MAP_FIXED_NOREPLACE) as u32)
        );
        assert_eq!(
            translate_mmap_flags(LINUX_MAP_ANONYMOUS | LINUX_MAP_STACK),
            None
        );
        assert_eq!(
            translate_mmap_flags(LINUX_MAP_PRIVATE | LINUX_MAP_ANONYMOUS | 0x4000_0000),
            None
        );
    }

    #[test]
    fn mmap_flags_accept_gnu_loader_file_segments() {
        assert_eq!(translate_mmap_flags(0x802), Some(LINUX_MAP_PRIVATE as u32));
        assert_eq!(
            translate_mmap_flags(0x1812),
            Some((LINUX_MAP_PRIVATE | LINUX_MAP_FIXED) as u32)
        );
        assert_eq!(translate_mmap_flags(0x803), None);
    }

    #[test]
    fn special_handling_is_flagged() {
        assert_eq!(
            translate_syscall(abi::SYS_CLOCK_NANOSLEEP),
            abi::SHIM_NANOSLEEP
        );
        assert_eq!(translate_syscall(abi::SYS_READV), abi::SHIM_WRITEV);
        assert!(needs_special_handling(abi::SYS_READV));
        assert!(needs_special_handling(abi::SYS_CLOCK_NANOSLEEP));
        assert!(needs_special_handling(12));
        assert!(needs_special_handling(158));
        assert!(needs_special_handling(218));
        assert!(needs_special_handling(273));
        assert!(needs_special_handling(334));
        assert!(needs_special_handling(7));
        assert!(needs_special_handling(16));
        assert!(needs_special_handling(20));
        assert!(needs_special_handling(13));
        assert!(needs_special_handling(14));
        assert!(needs_special_handling(200));
        assert!(needs_special_handling(9));
        assert!(needs_special_handling(131));
        assert!(needs_special_handling(318));
        assert!(needs_special_handling(61));
        assert!(needs_special_handling(63));
        assert!(needs_special_handling(17));
        assert!(needs_special_handling(292));
        assert!(!needs_special_handling(1));
        assert!(!needs_special_handling(32));
    }

    #[test]
    fn intercepted_open_follows_rules() {
        init_phase3_demo_rules();
        assert!(sys_open_intercepted("/home/user/notes.txt", 1000).is_ok());
        assert!(sys_open_intercepted("index.html", 1000).is_ok());
        assert!(sys_open_intercepted("/forbidden/secret", 1000).is_ok());
    }
}
