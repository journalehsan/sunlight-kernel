//! Native copied, read-only USB diagnostic protocol. All replies are call scoped.
use crate::{raw_syscall, CapabilityToken, SunlightSyscall};

pub const ENDPOINT: &str = "usbblk";
pub const MAX_BYTES: usize = 4096;
pub const CHUNK_BYTES: usize = 32;

#[doc(hidden)]
pub const OWNER_CPU_SAMPLE: u64 = u64::MAX - 1;
pub const OWNER_INVENTORY: u64 = u64::MAX - 2;

pub const OWNER_TERMINAL_FENCE: u64 = u64::MAX - 3;

pub fn terminal_pci_fence(verify_only: bool) -> bool {
    let (result, _) = unsafe {
        raw_syscall(SunlightSyscall::UsbStorageClient, OWNER_TERMINAL_FENCE,
            u64::from(verify_only), 0, 0, 0, 0, 0)
    };
    result == 1
}

pub fn inventory_change(connection: u64, blocks: u64) -> Option<u64> {
    let (id, _) = unsafe {
        raw_syscall(SunlightSyscall::UsbStorageClient, OWNER_INVENTORY, connection,
            blocks, 0, 0, 0, 0)
    };
    (id != 0 && id != u64::MAX).then_some(id)
}

/// CPU time charged to the current authenticated controller owner.
pub fn owner_cpu_sample() -> Option<u64> {
    let (ticks, _) = unsafe {
        raw_syscall(
            SunlightSyscall::UsbStorageClient,
            OWNER_CPU_SAMPLE,
            0,
            0,
            0,
            0,
            0,
            0,
        )
    };
    (ticks != 0 && ticks != u64::MAX).then_some(ticks)
}

// Request words (all reserved words and capability slots must be absent).
pub const LIST: u64 = 1; // index, returns grant, port/USB ID, blocks, block size
pub const INFO: u64 = 2; // grant, same geometry reply
pub const READ: u64 = 3; // grant, LBA, count, returns request ID
pub const STATUS: u64 = 4; // request ID, returns byte count, duration in ms
pub const CHUNK: u64 = 5; // request ID, byte offset aligned to CHUNK_BYTES
pub const CANCEL: u64 = 6; // request ID, suppresses further delivery
pub const RELEASE: u64 = 7; // request ID, drops a completed result
pub const CAPABILITIES: u64 = 8;
pub const WRITE: u64 = 9;
pub const FLUSH: u64 = 10;
pub const REVOKE_GRANT: u64 = 11;
pub const REQUEST_WRITE: u64 = 14;
pub const REQUEST_FLUSH: u64 = 15;
pub const TRANSPORT_DISABLED: u64 = 16;
pub const CAN_READ: u64 = 1;
pub const CAN_WRITE: u64 = 2;
pub const CAN_FLUSH: u64 = 4;

pub const OK: u64 = 0;
pub const DENIED: u64 = 1;
pub const INVALID: u64 = 2;
pub const OFFLINE: u64 = 3;
pub const STALE: u64 = 4;
pub const BUSY: u64 = 5;
pub const PENDING: u64 = 6;
pub const CANCELLED: u64 = 7;
pub const TIMEOUT: u64 = 8;
pub const TRANSPORT: u64 = 9;
pub const SCSI: u64 = 10; // word 2 holds packed sense or zero
pub const FENCED: u64 = 11;
pub const READ_ONLY: u64 = 12;
pub const UNSUPPORTED: u64 = 13;
/// A WRITE or FLUSH that may have reached the device without an established
/// device status. Never success, never retried, never proof the medium is
/// unchanged. Terminal and immutable like every other outcome.
pub const INDETERMINATE: u64 = 17;
pub const WRITE_PAYLOAD: u64 = 18;
pub const REQUEST_VFS_READ: u64 = 19;
pub const ACQUIRE_EXCLUSIVE: u64 = 20;
pub const RELEASE_EXCLUSIVE: u64 = 21;
pub const BIND_VFS_ATTACHMENT: u64 = 22;
pub const CHECK_ATTACHMENT_SCOPE: u64 = 23;
/// Close writable admission for the provider after the bound VFS attachment
/// reported an uncertain filesystem mutation. Reads and withdrawal remain
/// available; the latch is not cleared by lease release or reacquisition.
pub const QUARANTINE_ATTACHMENT: u64 = 24;
pub const COMPLETE_READONLY_PREFLIGHT: u64 = 25;
pub const PREFLIGHT_WITHDRAWAL_STATUS: u64 = 26;
pub const SEAL_WRITABLE_ATTACHMENT: u64 = 27;
pub const COMPLETE_WRITABLE_ATTACHMENT: u64 = 28;
pub const WRITABLE_WITHDRAWAL_STATUS: u64 = 29;
pub const CLEAR_WRITABLE_ATTACHMENT: u64 = 30;
pub const WRITABLE_CLEARANCE_STATUS: u64 = 31;
/// Retire the exact quarantined attachment while preserving its provider fence.
pub const RETIRE_UNCLEAN_ATTACHMENT: u64 = 32;
pub const UNCLEAN_WITHDRAWAL_STATUS: u64 = 33;
pub const WRITABLE_FAT_PROFILE: bool = matches!(
    option_env!("SUNLIGHT_USB_VFS_WRITABLE_FAT"),
    Some(value) if value.as_bytes().len() == 1 && value.as_bytes()[0] == b'1'
);
pub const WRITE_PAYLOAD_BYTES: usize = 16;

/// Shutdown-only terminal controller settlement latch.
///
/// The kernel admits exactly one settlement per boot. The authenticated
/// controller owner and the awaiting VFS reply target captured at the first
/// PCI fence must stay identical through the second fence, so a cross-core
/// owner or pending-call change cannot silently retarget the settlement.
///
/// The `Active -> Settled` transition is the settlement linearization point:
/// before it the controller may be fenced but DMA is unsettled; after it the
/// controller is halted, reset and its command/event rings are cleared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettlementPhase {
    Idle,
    Active,
    Settled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettlementError {
    Busy,
    AlreadySettled,
    NotActive,
    Mismatch,
}

/// Immutable identity of one participant in the settlement contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettlementOwner {
    pub pid: usize,
    pub incarnation: u64,
    pub address_space: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct SettlementLatch {
    phase: SettlementPhase,
    owner: Option<SettlementOwner>,
    reply: Option<SettlementOwner>,
    fences: u32,
}

impl SettlementLatch {
    pub const fn new() -> Self {
        Self {
            phase: SettlementPhase::Idle,
            owner: None,
            reply: None,
            fences: 0,
        }
    }

    pub const fn phase(&self) -> SettlementPhase {
        self.phase
    }

    pub const fn fences(&self) -> u32 {
        self.fences
    }

    /// First fence: `Idle -> Active`. A retry by the same owner and reply
    /// target is idempotent; any other participant is refused.
    pub fn begin(
        &mut self,
        owner: SettlementOwner,
        reply: SettlementOwner,
    ) -> Result<(), SettlementError> {
        match self.phase {
            SettlementPhase::Idle => {
                self.phase = SettlementPhase::Active;
                self.owner = Some(owner);
                self.reply = Some(reply);
                Ok(())
            }
            SettlementPhase::Active if self.owner == Some(owner) && self.reply == Some(reply) => {
                Ok(())
            }
            SettlementPhase::Active => Err(SettlementError::Busy),
            SettlementPhase::Settled => Err(SettlementError::AlreadySettled),
        }
    }

    /// Second fence: `Active -> Settled`. Requires the same owner and reply
    /// target captured at `begin`. A repeat after settlement is idempotent.
    pub fn confirm(
        &mut self,
        owner: SettlementOwner,
        reply: SettlementOwner,
    ) -> Result<(), SettlementError> {
        match self.phase {
            SettlementPhase::Active if self.owner == Some(owner) && self.reply == Some(reply) => {
                self.phase = SettlementPhase::Settled;
                Ok(())
            }
            SettlementPhase::Settled => Ok(()),
            SettlementPhase::Active => Err(SettlementError::Mismatch),
            SettlementPhase::Idle => Err(SettlementError::NotActive),
        }
    }

    /// Count one attempted fence step. The latch only advances on `confirm`,
    /// so a failed fence leaves the phase `Active` and shutdown refused.
    pub fn note_fence(&mut self) {
        self.fences = self.fences.saturating_add(1);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Client {
    pid: u64,
    incarnation: u64,
    address_space: u64,
}

impl Client {
    pub fn process_identity(self) -> (u64, u64) {
        (self.pid, self.incarnation)
    }

    pub fn current_call() -> Option<Self> {
        Self::query(0, 0, 0)
    }

    pub fn is_live(self) -> bool {
        Self::query(self.pid, self.incarnation, self.address_space) == Some(self)
    }

    fn query(pid: u64, incarnation: u64, address_space: u64) -> Option<Self> {
        let (pid, reply) = unsafe {
            raw_syscall(
                SunlightSyscall::UsbStorageClient,
                pid,
                incarnation,
                address_space,
                0,
                0,
                0,
                0,
            )
        };
        (pid != 0 && pid != u64::MAX).then_some(Self {
            pid,
            incarnation: reply.words[0],
            address_space: reply.words[1],
        })
    }
}

/// Authenticate the endpoint returned by discovery against the live grant.
pub fn endpoint_is_owner(endpoint: CapabilityToken) -> bool {
    let (result, _) = unsafe {
        raw_syscall(
            SunlightSyscall::UsbStorageClient,
            u64::MAX,
            endpoint.0,
            0,
            0,
            0,
            0,
            0,
        )
    };
    result == 1
}
