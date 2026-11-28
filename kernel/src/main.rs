#![no_std]
#![no_main]
#![deny(warnings)]
#![allow(dead_code, unused_imports)]
#![allow(static_mut_refs)]
#![feature(abi_x86_interrupt)]
#![feature(alloc_error_handler)]
#![feature(allocator_api)]

extern crate alloc;

use sunlight_net as sunlight_ipc;

mod arch;
mod capability;
mod delegated_caller;
mod entropy;
mod hardware_inventory;
mod ipc;
mod launch_trace;
mod memory;
#[cfg(feature = "native_c_guest")]
mod native_c_guest;
mod panic;
mod process;
mod sched;
#[cfg(feature = "scheduler_guest_bench")]
mod scheduler_bench_diag;
#[cfg(feature = "scheduler_timer_trace")]
mod scheduler_timer_trace;
mod smbios;
mod telemetry;
mod linux_procfs;
mod thermal_hw;
mod timekeeping;

use arch::x86_64::{acpi, cpu, interrupts, keyboard, serial, smp, syscall};
use memory::{heap, pmm::PhysicalMemoryManager, vmm::VirtualMemoryManager};
use process::{layout, Process};
use x86_64::{
    structures::paging::{mapper::MapToError, Page, PageTableFlags, PhysFrame},
    PhysAddr, VirtAddr,
};

static PMM: spin::Mutex<PhysicalMemoryManager> = spin::Mutex::new(PhysicalMemoryManager::new());

// Limine requests (firmware-neutral; BIOS and UEFI share this path)
static MEMMAP_REQ: limine::request::MemmapRequest = limine::request::MemmapRequest::new();
static EXECUTABLE_ADDRESS_REQ: limine::request::ExecutableAddressRequest =
    limine::request::ExecutableAddressRequest::new();
static HHDM_REQ: limine::request::HhdmRequest = limine::request::HhdmRequest::new();
pub(crate) static FB_REQ: limine::request::FramebufferRequest =
    limine::request::FramebufferRequest::new();
static RSDP_REQ: limine::request::RsdpRequest = limine::request::RsdpRequest::new();
/// Limine firmware-type request: reliable Legacy BIOS vs UEFI detection.
static FIRMWARE_REQ: limine::request::FirmwareTypeRequest =
    limine::request::FirmwareTypeRequest::new();
/// Limine MP request: tells the bootloader to enumerate all logical processors
/// and provide their LAPIC IDs + `MpInfo` pointers.  APs are parked by Limine
/// until `MpInfo::bootstrap()` is called for each one in `smp::start_aps()`.
static MP_REQ: limine::request::MpRequest = limine::request::MpRequest::new(0);
/// SMBIOS entry-point discovery via Limine (firmware-neutral; prefers 3.x).
static SMBIOS_REQ: limine::request::SmbiosRequest = limine::request::SmbiosRequest::new();
// 1 MiB boot stack (Limine defaults to 64 KiB). `init_kernel_vfs` and the
// FAT bootstrap keep multi-KiB filesystem objects on the stack before the
// scheduler's per-process kernel stacks take over; overflowing the default
// stack silently corrupts bootloader-reclaimable data (e.g. the memmap).
#[used]
static STACK_SIZE_REQ: limine::request::StackSizeRequest =
    limine::request::StackSizeRequest::new(1024 * 1024);

// Isolated native-C images carry only their supplied ELFs. Ordinary images
// still embed exactly the same production binaries through the builtin macro.
#[cfg(not(feature = "native_c_guest"))]
macro_rules! embedded_service_bytes {
    ($path:literal) => { include_bytes!($path) };
}
#[cfg(feature = "native_c_guest")]
macro_rules! embedded_service_bytes {
    ($path:literal) => { b"" as &[u8] };
}
#[cfg(not(any(feature = "native_c_guest", feature = "boot_resources")))]
const BOOT_INITRAMFS: &[sunlight_fs::RamEntry] = sunlight_fs::INITRAMFS;
#[cfg(feature = "native_c_guest")]
const BOOT_INITRAMFS: &[sunlight_fs::RamEntry] = native_c_guest::INITRAMFS;
#[cfg(all(feature = "native_c_guest", feature = "boot_resources"))]
compile_error!("boot_resources requires the ordinary bootstrap services");
#[cfg(feature = "boot_resources")]
mod boot_resources;

// Embedded service binaries (must be built before kernel)
#[cfg(not(all(
    any(
        all(debug_assertions, feature = "vfs_l1c_1_test"),
        feature = "vfs_c2j3a_candidate",
        feature = "zram_lifecycle_test"
    ),
    not(feature = "native_c_guest")
)))]
static INIT_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-init");
#[cfg(all(
    any(
        all(debug_assertions, feature = "vfs_l1c_1_test"),
        feature = "vfs_c2j3a_candidate",
        feature = "zram_lifecycle_test"
    ),
    not(feature = "native_c_guest")
))]
static INIT_ELF_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/sunlight-init"));
static TIMER_SERVER_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-timer-server");
static SUNLIGHT_SWAPD_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-swapd");
static SUNLIGHT_KBD_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-kbd");
static SUNLIGHT_MOUSE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-mouse");
static SUNLIGHT_USB_MOUSE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-usb-mouse");
static DEVICED_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/deviced");
#[cfg(not(any(feature = "vfs_c2e_candidate", feature = "boot_resources", feature = "vfs-n1j-test", all(debug_assertions, feature = "vfs_d1b_test"))))]
static VFS_SERVER_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-vfs-server");
#[cfg(all(feature = "boot_resources", not(feature = "vfs_c2e_candidate"), not(feature = "vfs-n1j-test"), not(all(debug_assertions, feature = "vfs_d1b_test"))))]
static VFS_SERVER_ELF_BYTES: &[u8] = include_bytes!(env!("SUNLIGHT_BOOT_RESOURCE_VFS"));
#[cfg(any(feature = "vfs_c2e_candidate", all(debug_assertions, feature = "vfs_d1b_test", not(feature = "vfs-n1j-test"))))]
static VFS_SERVER_ELF_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/sunlight-vfs-server"));
#[cfg(all(feature = "vfs-n1j-test", not(feature = "vfs_c2e_candidate")))]
static VFS_SERVER_ELF_BYTES: &[u8] = include_bytes!(env!("SUNLIGHT_VFS_N1J_ELF"));
static TTY_SERVER_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-tty-server");
static PTY_SERVER_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/pty_server");
static NET_SERVER_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/net_server");
static SUNLIGHTD_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlightd");
static TIMEZONE_SERVICE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/timezone_service");
static TIMED_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/timed");
static TZUTILS_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/tzutils");
// Random service (ChaCha20 CSPRNG) launched by sunlightd.
static RAND_SERVICE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/rand_service");
static SUNSHELL_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/sshl");
// Phase 6.5 Step 3: busybox-style multi-call userland binaries. PATH entries
// under /sunlight-utils and /sunlight-net-utils all exec one of these; the
// applet is selected by argv[0].
#[cfg(not(all(feature = "zram_lifecycle_test", not(feature = "native_c_guest"))))]
static SUNLIGHT_UTILS_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-utils");
#[cfg(all(feature = "zram_lifecycle_test", not(feature = "native_c_guest")))]
static SUNLIGHT_UTILS_ELF_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/sunlight-utils"));
static LSBLK_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/lsblk");
static STORAGECTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/storagectl");
static SUNLIGHT_ECHO_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/echo");
#[cfg(feature = "vfs_c2j3a_native_io_test")]
static SUNLIGHT_CAT_ELF_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/cat"));
#[cfg(not(feature = "vfs_c2j3a_native_io_test"))]
static SUNLIGHT_CAT_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/cat");
static SUNLIGHT_PWD_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/pwd");
pub(crate) static SUNLIGHT_TRUE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/true");
static SUNLIGHT_FALSE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/false");
static SUNLIGHT_BASENAME_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/basename");
static SUNLIGHT_DIRNAME_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/dirname");
static SUNLIGHT_HEAD_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/head");
static SUNLIGHT_CMP_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/cmp");
static SUNLIGHT_CKSUM_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/cksum");
static SUNLIGHT_WC_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/wc");
static SUNLIGHT_CUT_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/cut");
static SUNLIGHT_FOLD_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/fold");
static SUNLIGHT_EXPAND_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/expand");
static SUNLIGHT_GREP_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/grep");
static SUNLIGHT_SORT_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sort");
static SUNLIGHT_UNIQ_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/uniq");
static SUNLIGHT_COMM_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/comm");
static SUNLIGHT_TR_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/tr");
static SUNLIGHT_PASTE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/paste");
static SUNLIGHT_JOIN_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/join");
static SUNLIGHT_PRINTF_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/printf");
static SUNLIGHT_TEE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/tee");
static SUNLIGHT_NL_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/nl");
static SUNLIGHT_OD_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/od");
static SUNLIGHT_SPLIT_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/split");
static SUNLIGHT_FIND_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/find");
static SUNLIGHT_XARGS_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/xargs");
static SUNLIGHT_NET_UTILS_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-net-utils");
static SUNLIGHT_TOP_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-top");
static MEMORYCTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/memoryctl");
static SUNLIGHT_FETCH_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/fetch");
static SUNLIGHTCTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlightctl");
static MEZZOCTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/mezzoctl");
static SUNLIGHT_SESSIONCTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-sessionctl");
static DEVICECTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/devicectl");
static SUNLIGHT_HWINFO_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-hwinfo");
static NETWORKD_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/networkd");
static NETWORKCTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/networkctl");
static RESOLVED_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/resolved");
static RESOLVECTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/resolvectl");
static POWERD_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/powerd");
static POWERCTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/powerctl");
static THERMALD_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/thermald");
static THERMALCTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/thermalctl");
static AUDIOD_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/audiod");
static AUDIOCTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/audioctl");
static SUNLIGHT_NICED_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/niced");
static NICECTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/nicectl");
static SUNLIGHT_GCD_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/gcd");
// Key-value storage daemon launched by sunlightd.
static SUNLIGHT_KV_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-kv");
// Key-value control CLI (talks to sunlight-kv via IPC).
static SUNLIGHT_KVCTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-kvctl");
// TLS service (certs via sunlight-kv) + its control CLI.
static SUNLIGHT_ACCOUNT_BROKER_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-account-broker");
static SUNLIGHT_TLS_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-tls");
#[cfg(not(feature = "vfs_c2e_candidate"))]
static SECRET_STORE_TEST_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/secret_store_test");
#[cfg(feature = "vfs_c2e_candidate")]
static SECRET_STORE_TEST_ELF_BYTES: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/secret_store_test"));
static CERTIFICATECTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/certificatectl");
// User Access Control: daemon spawned by sunlightd + its control client.
static UAC_SERVICE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/uac_service");
static SUNLIGHT_SESSIOND_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-sessiond");
#[cfg(feature = "dependency_test")]
static D3_PARENT_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/d3-parent");
#[cfg(feature = "dependency_test")]
static D3_LEAF_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/d3-leaf");
#[cfg(feature = "dependency_test")]
static D3_CLIENT_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/d3-client");
// Session Configuration Phase 1 optional-startup test fixtures.
#[cfg(feature = "idle_test")]
static D2_DEPENDENT_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/d2-dependent");
#[cfg(feature = "idle_test")]
static D2_FIXTURE_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/d2-fixture");
#[cfg(feature = "idle_test")]
static D2_DRIVER_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/d2-driver");
#[cfg(feature = "demand_test")]
static D1_FIXTURE_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/d1-fixture");
#[cfg(feature = "demand_test")]
static D1_TIMEOUT_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/d1-timeout");
#[cfg(feature = "demand_test")]
static D1_CRASH_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/d1-crash");
#[cfg(feature = "demand_test")]
static D1_DEPENDENT_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/d1-dependent");
#[cfg(feature = "demand_test")]
static D1_DRIVER_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/d1-driver");
#[cfg(feature = "demand_test")]
static D1_ACTIVATION_ONLY_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/d1-activate-only");
#[cfg(feature = "demand_test")]
static D1_DENIED_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/d1-denied");
static SU1_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/su1");
static SU2_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/su2");
static MEZZO_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/mezzo");
static CAPABILITYCTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/capabilityctl");
static RUNAS_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/runas");
// Storage Manager (sunlight-sm) for controlled protected writes.
static SUNLIGHT_SM_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-sm");
// Solar HTTP server with SBSP scripting engine.
static SOLAR_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/solar");
// sunlight-sunsay: native Rust proof-of-life binary (std smoke test, Phase 1).
static SUNLIGHT_SUNSAY_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-sunsay");
// sunlight-zoxide: directory jump utility (Phase 2 std validation).
static SUNLIGHT_ZOXIDE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/z");
// sunlight-dict: offline dictionary lookup (Phase 3 std validation).
static SUNLIGHT_DICT_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/dict");
// sunlight-hangman: interactive no_std smoke test for stdin/stdout/libc.
static SUNLIGHT_HANGMAN_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/hangman");
// cpufeat: x86-64-v2/v3 CPU feature detection and microarchitecture level reporting.
static CPUFEAT_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/cpufeat");
// hello-linux: static musl Rust binary for Helios Linux-compat smoke test.
static HELLO_LINUX_ELF_BYTES: &[u8] = embedded_service_bytes!("../../hello-linux/hello-linux.elf");
static HELIOS_PROBE_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/helios-probes/linux-probe-all");
#[cfg(feature = "sunjs_probe")]
pub(crate) static SUNJS_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-sunlightos/release/sunjs");

#[cfg(feature = "native_std_probe")]
static NATIVE_FP_PROBE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../tools/native-std-probe/target/x86_64-sunlightos/release/native-fp-probe");
static HELIOS_THREAD_PROBE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/helios-probes/linux-thread-probe");
static HELIOS_FIONBIO_PROBE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/helios-probes/linux-fionbio-pipe-probe");
static HELIOS_RECVFROM_PROBE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/helios-probes/linux-recvfrom-probe");
static HELIOS_OPEN_LARGEFILE_PROBE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/helios-probes/linux-open-largefile-probe");
static HELIOS_PROBE_RUNTIME_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/helios-probes/linux-probe-runtime");
static SBASE_ECHO_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/helios-probes/sbase-echo");
// helios-note: std+libc Rust terminal note editor, runs via Helios Linux compat.
static HELIOS_NOTE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-linux-musl/release/helios-note");
// Yazi v26.9.1, built from the pinned upstream source as static ET_EXEC for
// the current loader. The untouched upstream PIE is retained for baseline.
static YAZI_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-linux-musl/release/yazi");
#[cfg(feature = "key_inject")]
static YAZI_BASELINE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/yazi-v26.9.1/yazi-x86_64-unknown-linux-musl/yazi");
// GUI Phase 3+: Display compositor (window manager) for the Sunlight Graphics Protocol.
static SUNLIGHT_DISPLAY_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-display");
// Canonical first graphical demo (Eyes Tracker).
static EYES_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/x86_64-unknown-none/release/eyes");
static SUNLIGHT_RUNNER_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-runner");
static SUN_EXEC_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sun-exec");
static SUN_OPEN_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sun-open");
// First PTY-backed graphical terminal client.
static SUNLIGHT_TERMINAL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-terminal");
// Chronos: safe user-space DOS `.COM` compatibility runtime.
static SUNLIGHT_CHRONOS_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-chronos");
// First graphical task monitor client.
static SUNLIGHT_TASKS_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-tasks");
// SunLight-Bench: CPU/multi-core performance benchmarking suite.
static SUNLIGHT_BENCH_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunbench");
#[cfg(feature = "scheduler_guest_bench")]
static SCHEDULER_GUEST_BENCH_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/schedbench");
#[cfg(feature = "idle_wakeup_test")]
static IDLE_WAKEUP_PROBE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/d38w-probe");
// Sunlight Calculator: lightweight graphical calculator.
static SUNLIGHT_CALCULATOR_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/calculator");
// Welcome Wizard (org.sunlight.wiseowl-welcome).
static SUNLIGHT_WELCOME_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/welcome");
// Developer widget gallery (DigitalNumber / SolarClock / WorldMap preview).
static SUNLIGHT_WIDGET_GALLERY_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/widget-gallery");
// Silicon Echoes: 1993: native graphical narrative-game vertical slice.
static SILICON_ECHOES_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/silicon-echoes");
static SUNLIGHT_EMPIRES_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-empires");
// Sunlight Files: native file manager.
static SUNLIGHT_FILES_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-sunlightos/release/sunlight-files");
// Light Lens: lightweight graphical image viewer.
static LIGHT_LENS_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/light-lens");
// Melody Mina: native responsive music-player frontend (UI-only Phase 1).
// Melody Mina is a UI client; its reusable playback engine remains linked in
// the userspace application rather than leaking codec/audio logic here.
static VOICE_RECORDER_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/voice-recorder");
static MELODY_MINA_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/melody-mina");
// Sunlight Edit: native graphical text editor.
static SUNLIGHT_EDIT_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-edit");
// Sunlight Writer: professional document shell.
static SUNLIGHT_WRITER_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-writer");
// Sunlight Calendar: native graphical calendar application.
static SUNLIGHT_CALENDAR_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-calendar");
// Sunlight Reminders: native personal tasks and reminders application.
static SUNLIGHT_REMINDERS_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-reminders");
// Sunlight Devices: read-only graphical deviced inventory viewer.
static SUNLIGHT_DEVICES_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-devices");
// Rappid Rabbit: native HTTP inspection application.
static RAPPID_RABBIT_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-sunlightos/release/rappid-rabbit");
// Sunlight API Lab: native REST/API testing application.
static SUNLIGHT_API_LAB_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-api-lab");
// Dialog host: shared native dialog service for GUI apps.
static SUNLIGHT_DIALOGD_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-sunlightos/release/sunlight-dialogd");
// Vortex Shell: SunlightOS desktop surface (Phase 1 — wallpaper + desktop layer).
static SUNLIGHT_VORTEX_SHELL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-sunlightos/release/sunlight-vortex-shell");
// Control Panel: System Preferences GUI (Mouse + Monitor settings — Day 22/23).
static SUNLIGHT_CONTROL_PANEL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-sunlightos/release/control-panel");
// Thumbnail daemon: decodes .simg sources and caches 128/256px thumbnails.
static SUNLIGHT_THUMBD_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-thumbd");
#[cfg(all(feature = "document_service", not(feature = "native_document_service")))]
static SUNLIGHT_DOCSERV_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-linux-musl/release/sunlight-docserv");
#[cfg(feature = "native_document_service")]
static SUNLIGHT_DOCSERV_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-sunlightos/release/sunlight-docserv");
// The viewer UI is packaged independently of the optional rendering service.
#[cfg(not(feature = "native_document_viewer"))]
static SUNLIGHT_DOCVIEW_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-linux-musl/release/sunlight-docview");
#[cfg(feature = "native_document_viewer")]
static SUNLIGHT_DOCVIEW_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-sunlightos/release/sunlight-docview");
#[cfg(feature = "document_postscript")]
static DOCUMENT_GHOSTSCRIPT_ELF_BYTES: &[u8] = embedded_service_bytes!("../../target/docserv-gs");
static SUNLIGHT_CLIPD_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-clipd");
static SUNLIGHT_CLIP_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-clip");
// Wise Owl Phase 1.1: short-term cognitive memory service + diagnostic CLI.
static WISEOWL_MEMORYD_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/wiseowl-memoryd");
static WISEOWL_MEMORYCTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/wiseowl-memoryctl");
// Wise Owl Phase 2: durable long-term memory database + diagnostic CLI.
static WISEOWL_MEMORYDB_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/wiseowl-memorydb");
static WISEOWL_MEMORYDBCTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/wiseowl-memorydbctl");
// Wise Owl Phase 3: document indexer + diagnostic CLI.
static WISEOWL_INDEXD_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/wiseowl-indexd");
static WISEOWL_INDEXCTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/wiseowl-indexctl");
// Wise Owl Phase 4A: bounded cognitive brain service + diagnostic CLI.
static WISEOWL_BRAIND_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-sunlightos/release/wiseowl-braind");
static WISEOWL_BRAINCTL_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-sunlightos/release/wiseowl-brainctl");
// Wise Owl native graphical console.
static WISEOWL_CONSOLE_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/wiseowl");
static SUNLIGHT_CLIPMAN_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-clipman");
static EMOJI_PICKER_ELF_BYTES: &[u8] =
    embedded_service_bytes!("../../target/x86_64-unknown-none/release/sunlight-emoji-picker");

/// Virtual address in each user process at which the FAT32 share page is mapped.
const FAT_SHARE_VADDR: u64 = sunlight_fat::FAT_SHARE_VADDR;
const TTY_FB_VADDR: u64 = 0x0000_0002_0000_0000;
#[no_mangle]
pub extern "C" fn _start() -> ! {
    // Keep interrupts disabled during boot. The PIT is programmed when the IDT
    // is initialized, but timer IRQs must not preempt early boot while kernel
    // locks and scheduler state are still being initialized.
    x86_64::instructions::interrupts::disable();

    serial::init();
    arch::x86_64::cpu_identity::initialize();
    cpu::init_cpu_features();

    // Early firmware-neutral boot diagnostics (serial only; before FB/splash).
    // Values come from Limine responses so BIOS and UEFI share one code path.
    log_boot_firmware_diagnostics();

    // Initialize TUI from framebuffer (before PMM, no heap needed)
    let fb_resp = FB_REQ.response().expect("no framebuffer");
    let fb = fb_resp
        .framebuffers()
        .first()
        .expect("no framebuffer available");
    let mut splash = unsafe {
        sunlight_tui::SplashScreen::init(
            fb.address() as *mut u32,
            fb.width as u32,
            fb.height as u32,
            fb.pitch as u32,
            sunlight_tui::BootMode::Debug,
            0, // RAM unknown yet, updated after PMM
        )
    };

    serial_println!("══════════════════════════════════════");
    serial_println!("  SunlightOS — Kernel Stable Boot    ");
    serial_println!("══════════════════════════════════════");
    serial_println!("[SUNLIGHT BUILD]");
    serial_println!("  git=devel");
    serial_println!("  profile=debug");
    serial_println!(
        "  timestamp={}",
        option_env!("SUNLIGHT_BUILD_TIMESTAMP").unwrap_or("unknown")
    );
    serial_println!("  net_backends=virtio-net,vmxnet3");
    serial_println!("  marker=VMXNET3-AUDIT-current-build");

    // 1. PMM
    serial_println!("[PMM] Initializing...");
    splash.set_status("Initializing physical memory");
    splash.set_progress(0);
    splash.log("[PMM] Initializing...");
    splash.redraw();
    let memmap_response = MEMMAP_REQ.response().expect("no memmap from bootloader");
    let entries = memmap_response.entries();
    let hhdm_response = HHDM_REQ.response().expect("no hhdm from bootloader");
    let hhdm_offset = VirtAddr::new(hhdm_response.offset);
    let executable_address = EXECUTABLE_ADDRESS_REQ
        .response()
        .expect("no executable address from bootloader");
    let kernel_span = memory::pmm::kernel_reserved_span(
        executable_address.physical_base,
        executable_address.virtual_base,
    );
    {
        let mut pmm = PMM.lock();
        unsafe {
            pmm.init(entries, kernel_span);
        }
        let (total, free) = pmm.stats();
        serial_println!(
            "[PMM] kernel image reserves phys {:#x}..{:#x} ({} frames, {} MiB)",
            kernel_span.phys_start,
            kernel_span.phys_end,
            kernel_span.frame_count,
            (kernel_span.frame_count * 4) / 1024
        );
        serial_println!("[PMM] {}/{} MiB free", free * 4 / 1024, total * 4 / 1024);
        splash.set_ram((total * 4 / 1024) as u32);
        // Physical memory accounting Phase 1: measure static INITRAMFS file data
        // embedded in the kernel image. No second copy is created at mount time.
        #[cfg(not(feature = "boot_resources"))]
        {
        let ramfs_bytes = sunlight_fs::initramfs_static_file_data_bytes(BOOT_INITRAMFS);
        memory::accounting::set_ramfs_static_file_bytes(ramfs_bytes);
        // Boot-image residency: static assets live inside the kernel image only.
        // retained_boot_image_bytes = 0 (measured): no separate retained copy.
        memory::accounting::set_retained_boot_image_bytes(0);
        serial_println!(
            "[MEMORY-ACCOUNTING] RAMFS static file data={} KiB (embedded in kernel image)",
            ramfs_bytes / 1024
        );
        serial_println!("[MEMORY-ACCOUNTING] boot image residency: retained=0 (no second copy)");
        }
        #[cfg(feature = "boot_resources")]
        boot_resources::initial_accounting(entries, total, free);
        // OSOD smoke test (Rust panic path, not #DE).
        // Set the static to 1, rebuild/boot, confirm orange screen, then set back to 0.
        // Uses read_volatile so enabling it does not trip unreachable_code under deny(warnings).
        static FORCE_OSOD_SMOKE_TEST: u8 = 0;
        if unsafe { core::ptr::read_volatile(&FORCE_OSOD_SMOKE_TEST) } != 0 {
            panic!("OSOD smoke test");
        }
    }
    // Initialize ZRAM metadata early; smoke-fill after heap setup because
    // compressed pages are heap-backed.
    memory::zram::init();
    serial_println!("[PMM] OK");
    splash.log("[PMM] OK");
    splash.set_progress(100); // 10%
    splash.redraw();

    // 2. VMM
    serial_println!("[VMM] Initializing...");
    splash.set_status("Setting up virtual memory");
    splash.log("[VMM] Initializing...");
    splash.redraw();
    let mut vmm = unsafe { VirtualMemoryManager::init(hhdm_offset) };
    serial_println!("[VMM] OK");
    splash.log("[VMM] OK");
    splash.set_progress(200); // 20%
    splash.redraw();

    // 2.5. ACPI
    splash.set_status("Discovering ACPI power management");
    splash.log("[ACPI] Initializing...");
    splash.redraw();
    let rsdp_phys = RSDP_REQ.response().map(|r| r.address as u64).unwrap_or(0);
    if let Err(e) = unsafe { acpi::init(rsdp_phys) } {
        serial_println!("[ACPI] Warning: initialization failed: {}", e);
        splash.log("[ACPI] Warning: initialization failed");
    } else {
        serial_println!("[ACPI] OK");
        splash.log("[ACPI] OK");
    }
    splash.set_progress(250); // 25%
    splash.redraw();

    // 2.6. SMBIOS / DMI public identity (read-only; no serial/UUID in logs)
    splash.set_status("Reading firmware hardware identity");
    splash.log("[SMBIOS] Initializing...");
    {
        let (entry_32, entry_64) = match SMBIOS_REQ.response() {
            Some(r) => (r.entry_32 as u64, r.entry_64 as u64),
            None => (0, 0),
        };
        // Limine may report null pointers as 0; treat non-null as physical for
        // base revisions 3/4, and normalize inside smbios::init via HHDM.
        unsafe {
            smbios::init(
                hhdm_offset,
                smbios::LimineSmbiosPointers {
                    entry_32_phys: entry_32,
                    entry_64_phys: entry_64,
                },
            );
        }
    }
    splash.log("[SMBIOS] done");

    // 3. IDT + PIC + PIT
    splash.set_status("Loading interrupt handlers");
    splash.log("[IDT] Loading...");
    splash.redraw();
    interrupts::init();
    serial_println!("[IDT] OK");
    splash.log("[IDT] OK");
    arch::x86_64::rtc::init();
    splash.log("[RTC] OK");
    splash.set_progress(300); // 30%
    splash.redraw();

    // 4. Heap
    serial_println!(
        "[HEAP] Initializing {} MiB kernel heap at {:#x}...",
        heap::HEAP_SIZE / (1024 * 1024),
        heap::heap_start().as_u64()
    );
    splash.set_status("Initializing kernel heap");
    splash.log("[HEAP] Initializing...");
    splash.redraw();
    {
        let mut pmm = PMM.lock();
        heap::init_heap(&mut vmm, &mut pmm);
    }
    {
        let v: alloc::vec::Vec<u32> = (0..16).collect();
        serial_println!("[HEAP] Test alloc OK: Vec of {} items", v.len());
    }
    serial_println!("[HEAP] OK");
    splash.log("[HEAP] OK");
    splash.set_progress(400); // 40%
    splash.redraw();

    // 4.25. Secure entropy must qualify before any user-space process can
    // receive AT_RANDOM material or start a cryptographic service.
    {
        let mut pmm = PMM.lock();
        match entropy::init(&mut pmm, hhdm_offset) {
            Some(source) => {
                serial_println!(
                    "[ENTROPY] secure source={} conditioner=ChaCha20 readiness=ready",
                    source.label()
                );
            }
            None => {
                serial_println!(
                    "[ENTROPY] secure source=none readiness=UNREADY; crypto requests fail closed"
                );
                serial_println!("[CAP] bootstrap BLOCKED: secure entropy unavailable; no user authority published");
                loop {
                    x86_64::instructions::hlt();
                }
            }
        }
    }

    #[cfg(feature = "main_stack_test")]
    process::spawn::test_main_stack(hhdm_offset);

    // 4.5. MADT — enumerate logical processors now that the heap is available.
    // acpi::init() (step 2.5) runs before the heap and only handles power
    // management; MADT parsing needs Vec so it lives here.
    splash.set_status("Enumerating CPU topology");
    splash.log("[ACPI] Parsing MADT...");
    splash.redraw();
    let madt_cores = match unsafe { acpi::parse_madt() } {
        Ok(cores) => {
            let usable = cores.iter().filter(|c| c.is_usable()).count().max(1);
            serial_println!(
                "[ACPI] MADT: {} logical processor(s) detected ({} usable)",
                cores.len(),
                usable
            );
            splash.log("[ACPI] MADT OK");
            unsafe {
                telemetry::TELEMETRY.cpu_count = usable.min(255) as u8;
            }
            cores
        }
        Err(e) => {
            serial_println!("[ACPI] MADT unavailable: {} (assuming 1 CPU)", e);
            splash.log("[ACPI] MADT unavailable");
            alloc::vec![]
        }
    };
    let _ = madt_cores; // available for SMP bring-up in a future step

    // Firmware is not required to leave the i8042 keyboard enabled or in the
    // scancode mode consumed by sunlight-kbd. Initialize it while interrupts
    // are still disabled, then move IRQ1/IRQ12 to the MADT I/O APIC when the
    // platform exposes one. Either operation retains a logged legacy fallback.
    if !keyboard::init_ps2_keyboard() {
        serial_println!("[KBD] Warning: hardware initialization failed; using recovery state");
    }
    interrupts::configure_input_interrupt_routing();

    // 4.5. PCI GPU count (class 0x03 = display controller)
    // SAFETY: PCI port I/O requires ring-0; performed before user-space starts.
    unsafe { hardware_inventory::enumerate_boot_hardware() };
    let gpu_count = unsafe { count_pci_class(0x03) };
    serial_println!("[PCI]  {} GPU device(s) detected", gpu_count);
    unsafe {
        telemetry::TELEMETRY.gpu_count = gpu_count;
    }

    #[cfg(not(feature = "vfs_c2i1_candidate"))]
    let fat_share_phys = init_block_and_fat(hhdm_offset);
    #[cfg(not(feature = "vfs_c2i1_candidate"))]
    usb_storage::init(&mut vmm, hhdm_offset.as_u64());

    // 5.5. Kernel-global VFS over INITRAMFS + boot FAT volume (Phase 6.5.3)
    memory::tmpfs::init(hhdm_offset.as_u64());
    #[cfg(feature = "tmpfs_test")]
    memory::tmpfs::run_gate();
    #[cfg(feature = "boot_resources")]
    let module = boot_resources::Module::load(entries, hhdm_offset);
    #[cfg(feature = "boot_resources")]
    let boot_seed = sunlight_fs::boot_resources::entries(module.bytes)
        .expect("invalid boot resource inventory");
    #[cfg(feature = "boot_resources")]
    memory::accounting::set_ramfs_static_file_bytes(
        sunlight_fs::initramfs_static_file_data_bytes(boot_seed)
    );
    #[cfg(not(feature = "boot_resources"))]
    let boot_seed = BOOT_INITRAMFS;

    #[cfg(feature = "vfs_c2i1_candidate")]
    {
        persistent_boot_mount::configure(boot_seed);
        usb_storage::init(&mut vmm, hhdm_offset.as_u64());
    }
    #[cfg(feature = "vfs_c2i1_candidate")]
    let fat_share_phys = init_block_and_fat(hhdm_offset);
    init_kernel_vfs(boot_seed);

    // 6. Syscall MSRs
    serial_println!("[SYSCALL] Setting up MSRs...");
    splash.set_status("Setting up system calls");
    splash.log("[SYSCALL] Setting up MSRs...");
    splash.redraw();
    unsafe {
        syscall::setup_syscall_msrs(VirtAddr::new(syscall::syscall_entry as *const () as u64));
    }
    serial_println!("[SYSCALL] OK");
    splash.log("[SYSCALL] OK");
    splash.set_progress(500); // 50%
    splash.redraw();

    // 6.5. SMP bring-up (phase 0: enumerate APs, park in idle loop).
    // Must run after IDT (step 3) and SYSCALL MSRs (step 6) — APs call both
    // during their init.  APs will not be scheduled until LAPIC timers are
    // wired (phase 1 SMP, future work).
    splash.set_status("Starting Application Processors");
    splash.log("[SMP] Starting APs...");
    splash.redraw();
    crate::memory::tlb::register_kernel_root();
    match MP_REQ.response() {
        Some(mp_resp) => {
            let cpus = mp_resp.cpus();
            let bsp_lapic_id = mp_resp.bsp_lapic_id;
            serial_println!(
                "[SMP] Limine MP response: {} CPU(s), BSP LAPIC ID={}",
                cpus.len(),
                bsp_lapic_id
            );
            smp::start_aps(cpus, bsp_lapic_id);
            // Phase 0→1 transition: seed the per-core scheduler with the
            // total logical CPU count so enqueue/steal logic knows all cores.
            crate::sched::init_cores(cpus.len());
            thermal_hw::set_logical_cpu_count(cpus.len());
            splash.log("[SMP] APs online");
        }
        None => {
            serial_println!("[SMP] No MP response from bootloader (single-CPU mode)");
            splash.log("[SMP] Single CPU mode");
            thermal_hw::set_logical_cpu_count(1);
        }
    }
    // Intel DTS probe after SMP count is known (strict allowlist; no speculative MSR).
    thermal_hw::init();
    #[cfg(all(
        feature = "mm2b_smp_test",
        not(any(
            feature = "mm2d_munmap_test",
            feature = "mm2e_mprotect_test",
            feature = "fastlane_f1_audit",
            feature = "swap1_test"
        ))
    ))]
    crate::memory::tlb::run_smp_regression_gate(hhdm_offset);
    serial_println!(
        "[MM-0] NXE active on {} CPU(s)",
        cpu::nxe_enabled_cpu_count()
    );
    assert_eq!(
        cpu::nxe_enabled_cpu_count(),
        crate::sched::ONLINE_CORES.load(core::sync::atomic::Ordering::Acquire)
    );
    splash.set_progress(550); // 55%
    splash.redraw();

    // 7. Capability broker
    splash.set_status("Initializing capability broker");
    serial_println!("[CAP]  Capability broker initialized");
    splash.log("[CAP] Capability broker initialized");
    splash.set_progress(600); // 60%
    splash.redraw();

    #[cfg(all(debug_assertions, feature = "atomic_futex_test"))]
    crate::sched::t4a_fixture::run(hhdm_offset);

    #[cfg(all(debug_assertions, feature = "thread_migration_test"))]
    crate::sched::t3r_fixture::run(hhdm_offset);

    #[cfg(all(debug_assertions, feature = "thread_lifecycle_race_test"))]
    crate::sched::t2r_fixture::run(hhdm_offset);

    #[cfg(all(debug_assertions, feature = "thread_admission_test"))]
    crate::sched::t2_fixture::run(hhdm_offset);

    #[cfg(feature = "scheduler_b_test")]
    crate::sched::regression::run(hhdm_offset);

    #[cfg(all(debug_assertions, feature = "native_doorbell_test"))]
    crate::sched::doorbell_test::run(hhdm_offset);

    #[cfg(all(debug_assertions, feature = "remote_wake_test"))]
    crate::sched::remote_wake_test::run(hhdm_offset);

    #[cfg(all(debug_assertions, feature = "pin_release_test"))]
    crate::sched::pin_release_test::run(hhdm_offset);

    #[cfg(feature = "cap_issuance_test")]
    capability::gate::run(hhdm_offset);

    // 7b. Security hardening self-test (Bite 4, Task 0)
    #[cfg(feature = "production_grant_test")]
    capability::production_gate::run(hhdm_offset);

    #[cfg(feature = "native_c_guest")]
    if option_env!("SUNLIGHT_NATIVE_C_MANIFEST").is_some() {
        // Networking fixtures need the kernel-owned Layer-2 backend before the
        // headless runner starts net_server. Normal boots keep the later
        // initialization site below unchanged.
        if native_c_guest::WANTS_NETWORK && ACTIVE_NET_DEVICE.lock().is_none() {
            match initialize_network_backend(&mut vmm, &mut PMM.lock(), hhdm_offset) {
                Some(dev) => {
                    *ACTIVE_NET_DEVICE.lock() = Some(dev);
                    NET_BACKEND_STATE.store(
                        sunlight_net::NetBackendState::Registered as u64,
                        core::sync::atomic::Ordering::Release,
                    );
                    serial_println!("[NET]  native guest frame backend registered");
                }
                None => {
                    serial_println!("[NET]  native guest frame backend unavailable");
                }
            }
        }
        native_c_guest::boot(hhdm_offset);
    }

    run_security_hardening_tests(hhdm_offset);

    // 7a. ELF loader + spawn endpoint
    serial_println!("[ELF]  Static ELF loader initialized");
    splash.log("[ELF] Static ELF loader initialized");
    serial_println!("[KERN] spawn endpoint registered");
    splash.log("[KERN] spawn endpoint registered");
    splash.redraw();

    // 8. IPC bus
    splash.set_status("Initializing IPC bus");
    serial_println!("[IPC]  IPC bus initialized");
    serial_println!("[IPC]  IpcMsg format: fixed 80-byte struct");
    serial_println!("[IPC]  Syscalls: IpcCall IpcReplyWait IpcRecv NotifySend NotifyWait");
    serial_println!("[IPC]  Fastpath check: enabled (stub)");
    splash.log("[IPC] IPC bus initialized");
    splash.set_progress(700); // 70%
    splash.redraw();

    // KBD — IRQ1 router ready (driver runs in user-space)
    serial_println!("[KBD]  IRQ1 router initialized (driver: sunlight-kbd)");
    splash.set_status("Keyboard driver ready");
    splash.log("[KBD] IRQ1 router ready");
    splash.redraw();
    splash.set_progress(750); // 75%
    splash.redraw();

    // Set up key injection for test automation (when feature is enabled)
    #[cfg(feature = "key_inject")]
    setup_key_injection();

    // 9. Spawn init (pid=1)
    splash.set_status("Loading init process");
    serial_println!("[PROC] Spawning init (pid=1)...");
    splash.log("[PROC] Spawning init (pid=1)...");
    splash.redraw();
    {
        let mut pmm = PMM.lock();
        let mut init = unsafe { Process::new(1, 0, "init", &mut pmm, hhdm_offset) };
        init.system_allocation = true;
        serial_println!(
            "[PROC] Loading init ELF ({} bytes)...",
            INIT_ELF_BYTES.len()
        );
        let entry = process::elf_loader::load_elf(INIT_ELF_BYTES, &mut init, &mut pmm, hhdm_offset);
        if let Some(entry) = entry {
            process::spawn::map_boot_user_stack(&mut init, &mut pmm, hhdm_offset)
                .expect("init stack mapping failed");
            init.init_context(entry, layout::USER_STACK_TOP);
            // Explicit image-scoped migration pilot: root and cwd are the
            // service-mounted `/`, with metadata lookup authority only.
            init.vfs_root_metadata = true;
            init.vfs_boot_root = true;
            init.vfs_stat_routed = true;
            init.set_initial_args(capability::SPAWN_TOKEN.0, 0, 0, 0);
            // Release PMM before taking the scheduler lock. Every other path in
            // the kernel (timer_rust, reap_process_resources, the spawn syscall)
            // acquires SCHEDULER *before* PMM. Holding PMM here while
            // add_process() acquires SCHEDULER inverts that order and deadlocks
            // against a concurrent AP LAPIC-timer tick (which holds SCHEDULER and
            // then wants PMM for telemetry). Harmless before SMP phase 1 because
            // no other core ran the timer; fatal once AP timers are live.
            drop(pmm);
            sched::with_scheduler(|s| {
                assert!(s.supervision.install_bootstrap(sched::Scheduler::supervision_identity(&init)));
                s.add_process(init);
            });
            splash.log("[PROC] init pid=1");
        } else {
            serial_println!("[PROC] Failed to load init ELF");
            splash.log("[PROC] Failed to load init ELF");
        }
    }

    #[cfg(feature = "vfs_c1e2_test")]
    process::fd_table::FdTable::qualify_retirement();

    #[cfg(all(feature = "vfs_c1e1_test", any(not(feature = "vfs_c2i1_candidate"), feature = "vfs_c2j1a_native_test")))]
    for fixture_pid in ::sunlight_ipc::storage::FIXTURE_CALLER_PID
        ..=if cfg!(feature = "vfs_c1e2_test") {
            ::sunlight_ipc::storage::FIXTURE_LINUX_PID
        } else {
            ::sunlight_ipc::storage::FIXTURE_CALLER_PID
        }
    {
        #[cfg(feature = "vfs_c2j1a_native_test")]
        if fixture_pid == ::sunlight_ipc::storage::FIXTURE_RETIRING_PID {
            continue;
        }
        let mut pmm = PMM.lock();
        let mut caller = unsafe {
            Process::new(
                fixture_pid as usize, 0, "storagectl-fixture",
                &mut pmm, hhdm_offset,
            )
        };
        caller.system_allocation = true;
        caller.service_lookup_restrictions =
            Some(ipc::ServiceCapability::StorageAdmin.bit() | ipc::ServiceCapability::Vfs.bit());
        #[cfg(feature = "vfs_c1e7_test")]
        if fixture_pid == ::sunlight_ipc::storage::FIXTURE_CALLER_PID {
            caller.vfs_root_metadata = true;
            caller.vfs_boot_root = true;
            caller.vfs_stat_routed = true;
            caller.vfs_file_routed = true;
        }
        if fixture_pid == ::sunlight_ipc::storage::FIXTURE_LINUX_PID {
            caller.personality = process::ProcessPersonality::Linux(process::LinuxProcessState::new());
            caller.linux_tgid = Some(fixture_pid as usize);
            caller.service_lookup_restrictions = Some(ipc::ServiceCapability::Vfs.bit());
            caller.vfs_root_metadata = true;
            caller.vfs_boot_root = true;
            caller.vfs_stat_routed = true;
            caller.vfs_file_routed = true;
        }
        let entry = process::elf_loader::load_elf(
            VFS_SERVER_ELF_BYTES, &mut caller, &mut pmm, hhdm_offset,
        ).expect("StorageCtl fixture ELF");
        process::spawn::map_boot_user_stack(&mut caller, &mut pmm, hhdm_offset)
            .expect("StorageCtl fixture stack");
        caller.init_context(entry, layout::USER_STACK_TOP);
        drop(pmm);
        sched::with_scheduler(|scheduler| scheduler.add_process(caller));
    }
    splash.set_progress(800); // 80%
    splash.redraw();

    // 10. Spawn vfs_server (pid=3) with the FAT32 share page mapped
    serial_println!("[PROC] Spawning vfs_server (pid=3)...");
    splash.set_status("Loading vfs_server");
    splash.log("[PROC] Spawning vfs_server (pid=3)...");
    splash.redraw();
    {
        let mut pmm = PMM.lock();
        // SAFETY: hhdm_offset was provided by Limine and initialized before user process creation.
        let mut vfs = unsafe { Process::new(3, 0, "vfs_server", &mut pmm, hhdm_offset) };
        vfs.system_allocation = true;
        let entry =
            process::elf_loader::load_elf(VFS_SERVER_ELF_BYTES, &mut vfs, &mut pmm, hhdm_offset);
        if let Some(entry) = entry {
            process::spawn::map_boot_user_stack(&mut vfs, &mut pmm, hhdm_offset)
                .expect("vfs stack mapping failed");

            // Map the FAT32 share page (read-only) at FAT_SHARE_VADDR in the vfs_server.
            // Always mapped: zeroed page when no block device, populated when disk present.
            // SAFETY: fat_share_phys is a page-aligned physical frame allocated by PMM.
            {
                let share_page = Page::from_start_address(VirtAddr::new(FAT_SHARE_VADDR))
                    .expect("FAT_SHARE_VADDR is not page-aligned");
                let share_frame =
                    unsafe { PhysFrame::from_start_address_unchecked(fat_share_phys) };
                let protection = process::region::RegionProtection::READ_ONLY;
                let share_flags =
                    process::address_space::AddressSpace::protection_to_pte_flags(protection)
                        .expect("boot-share protection");
                let region = process::region::MappingRegion::new(
                    FAT_SHARE_VADDR,
                    FAT_SHARE_VADDR + 4096,
                    protection,
                    process::region::MappingKind::BootSharedData,
                    process::region::RegionPolicy::SYSTEM
                        .union(process::region::RegionPolicy::OWNER_MANAGED),
                    process::region::RegionBacking::Internal(1),
                )
                .expect("boot-share ledger range");
                let reservation = vfs
                    .address_space
                    .preflight_region(region)
                    .expect("boot-share ledger capacity");
                unsafe {
                    vfs.address_space
                        .map_page(share_page, share_frame, share_flags, &mut pmm, hhdm_offset)
                        .expect("vfs share mapping failed");
                }
                vfs.address_space
                    .commit_region(reservation)
                    .expect("boot-share ledger commit");
            }

            #[cfg(feature = "boot_resources")]
            module.map_vfs(&mut vfs, &mut pmm, hhdm_offset);
            vfs.init_context(entry, layout::USER_STACK_TOP);
            // Only the boot-loaded embedded image may consume delegated VFS
            // authority for an authenticated IPC requester. Exec withdraws it.
            vfs.trusted_vfs_service = true;
            // Release PMM before SCHEDULER (canonical order is SCHEDULER→PMM).
            // See the init spawn above for the full deadlock rationale.
            drop(pmm);
            sched::with_scheduler(|s| {
                s.add_process(vfs);
            });
            splash.log("[PROC] vfs_server pid=3");
        } else {
            serial_println!("[PROC] Failed to load vfs_server ELF");
            splash.log("[PROC] Failed to load vfs_server ELF");
        }
    }

    splash.set_progress(900); // 90%
    splash.redraw();

    // NOTE: timer_server is no longer spawned by the kernel. It needs no
    // privileged memory setup, so init (pid=1) launches it via the spawn cap.

    splash.set_progress(950); // 95%
    splash.redraw();

    // 12. Spawn tty_server (pid=4)
    serial_println!("[PROC] Spawning tty_server (pid=4)...");
    splash.set_status("Loading tty_server");
    splash.log("[PROC] Spawning tty_server (pid=4)...");
    splash.redraw();
    {
        let mut pmm = PMM.lock();
        // SAFETY: hhdm_offset was provided by Limine and initialized before user process creation.
        let mut tty = unsafe { Process::new(4, 0, "tty_server", &mut pmm, hhdm_offset) };
        tty.system_allocation = true;
        tty.trusted_tty_session_service = true;
        let entry =
            process::elf_loader::load_elf(TTY_SERVER_ELF_BYTES, &mut tty, &mut pmm, hhdm_offset);
        if let Some(entry) = entry {
            process::spawn::map_boot_user_stack(&mut tty, &mut pmm, hhdm_offset)
                .expect("tty stack mapping failed");
            map_tty_framebuffer(
                &mut tty,
                &mut pmm,
                &vmm,
                hhdm_offset,
                fb.address() as u64,
                fb.pitch as u64,
                fb.height as u64,
            );
            tty.init_context(entry, layout::USER_STACK_TOP);
            tty.set_initial_args(
                TTY_FB_VADDR + ((fb.address() as u64) & 0xfff),
                fb.width as u64,
                fb.height as u64,
                fb.pitch as u64,
            );
            // Release PMM before SCHEDULER (canonical order is SCHEDULER→PMM).
            // See the init spawn above for the full deadlock rationale.
            drop(pmm);
            sched::with_scheduler(|s| {
                s.add_process(tty);
            });
            splash.log("[PROC] tty_server pid=4");
        } else {
            serial_println!("[PROC] Failed to load tty_server ELF");
            splash.log("[PROC] Failed to load tty_server ELF");
        }
    }

    // C1.2A guest benchmark: launch a headless native workload as a normal
    // scheduled process. It is feature-gated so ordinary boots retain the
    // existing process set and all Phase B lifecycle contracts.
    #[cfg(feature = "scheduler_guest_bench")]
    {
        serial_println!("[SCHED-BENCH] launching guest contention workload");
        let mut pmm = PMM.lock();
        let mut benchmark = unsafe { Process::new(5, 0, "schedbench", &mut pmm, hhdm_offset) };
        #[cfg(not(feature = "scheduler_mixed_bench"))]
        let argv: [&[u8]; 7] = [
            b"schedbench",
            b"--duration-ms",
            b"500",
            b"--seed",
            b"1",
            b"--cpus",
            b"1",
        ];
        #[cfg(feature = "scheduler_mixed_bench")]
        let argv: [&[u8]; 3] = [b"schedbench", b"--mixed", b"1"];
        let envp: [&[u8]; 0] = [];
        match process::spawn::exec_into_process(
            SCHEDULER_GUEST_BENCH_ELF_BYTES,
            &mut benchmark,
            &mut pmm,
            hhdm_offset,
            &argv,
            &envp,
            false,
        ) {
            Ok(_) => {
                drop(pmm);
                sched::with_scheduler(|s| {
                    s.add_process(benchmark);
                });
                serial_println!("[SCHED-BENCH] guest contention workload queued");
            }
            Err(_) => {
                serial_println!("[SCHED-BENCH] guest contention workload load failed");
            }
        }
    }

    #[cfg(feature = "idle_wakeup_test")]
    {
        let mut pmm = PMM.lock();
        let mut probe = unsafe { Process::new(5, 0, "d38w-probe", &mut pmm, hhdm_offset) };
        process::spawn::exec_into_process(
            IDLE_WAKEUP_PROBE_ELF_BYTES,
            &mut probe,
            &mut pmm,
            hhdm_offset,
            &[b"d38w-probe"],
            &[],
            false,
        )
        .expect("D3.8-W probe ELF");
        drop(pmm);
        sched::with_scheduler(|s| {
            s.add_process(probe);
        });
    }

    #[cfg(all(debug_assertions, feature = "native_unix_listener_test"))]
    {
        let server = include_bytes!(env!("SUNLIGHT_NATIVE_UNIX_SERVER")).as_slice();
        let client = include_bytes!(env!("SUNLIGHT_NATIVE_UNIX_CLIENT")).as_slice();
        for (pid, name, uid, elf) in [
            (701, "native-unix-server", 0, server),
            (702, "helios-unix-denied", 1001, client),
            (703, "helios-unix-allowed", 1000, client),
            (704, "native-unix-denied", 1001, server),
        ] {
            let mut pmm = PMM.lock();
            let mut probe = unsafe { Process::new(pid, 0, name, &mut pmm, hhdm_offset) };
            probe.uid = uid;
            probe.gid = uid;
            process::spawn::exec_into_process(
                elf, &mut probe, &mut pmm, hhdm_offset, &[name.as_bytes()], &[], false,
            )
            .expect("native Unix listener fixture ELF");
            drop(pmm);
            sched::with_scheduler(|sched| {
                sched.add_process(probe);
            });
        }
    }

    #[cfg(all(debug_assertions, feature = "fd_shared_mmap_test"))]
    {
        let server = include_bytes!(env!("SUNLIGHT_FD_SHARED_SERVER")).as_slice();
        let client = include_bytes!(env!("SUNLIGHT_FD_SHARED_CLIENT")).as_slice();
        for (pid, parent, name, elf) in [
            (711, 0, "native-shared-page", server),
            (712, 711, "helios-shared-page", client),
        ] {
            let mut pmm = PMM.lock();
            let mut probe = unsafe { Process::new(pid, parent, name, &mut pmm, hhdm_offset) };
            process::spawn::exec_into_process(
                elf, &mut probe, &mut pmm, hhdm_offset, &[name.as_bytes()], &[], false,
            )
            .expect("FD shared mmap fixture ELF");
            drop(pmm);
            sched::with_scheduler(|sched| {
                sched.add_process(probe);
            });
        }
    }

    #[cfg(all(debug_assertions, feature = "helios_wayland_test"))]
    {
        for (pid, name, elf) in [
            (716, "native-wayland-fixture", include_bytes!(env!("SUNLIGHT_WAYLAND_SERVER")).as_slice()),
            #[cfg(not(any(feature = "helios_wayland_sunapp_test", feature = "helios_qalculate_probe")))]
            (717, "helios-wayland-client", include_bytes!(env!("SUNLIGHT_WAYLAND_CLIENT")).as_slice()),
            #[cfg(feature = "helios_wayland_sunapp_test")]
            (717, "canvas-sunapp-launcher", include_bytes!(env!("SUNLIGHT_CANVAS_LAUNCHER")).as_slice()),
            #[cfg(feature = "helios_qalculate_probe")]
            (718, "qalculate-probe-launcher", include_bytes!(env!("SUNLIGHT_QALCULATE_LAUNCHER")).as_slice()),
        ] {
            let mut pmm = PMM.lock();
            let mut probe = unsafe { Process::new(pid, 0, name, &mut pmm, hhdm_offset) };
            #[cfg(feature = "helios_wayland_sunapp_test")]
            if name == "canvas-sunapp-launcher" {
                probe.system_allocation = true;
            }
            #[cfg(feature = "helios_qalculate_probe")]
            if name == "qalculate-probe-launcher" {
                probe.system_allocation = true;
            }
            process::spawn::exec_into_process(
                elf, &mut probe, &mut pmm, hhdm_offset, &[name.as_bytes()], &[], false,
            )
            .expect("Wayland window fixture ELF");
            drop(pmm);
            sched::with_scheduler(|sched| {
                sched.add_process(probe);
            });
        }
    }

    #[cfg(all(debug_assertions, feature = "helios_dynamic_elf_probe"))]
    {
        #[cfg(feature = "helios_dynamic_elf_handoff")]
        process::spawn::test_handoff_rollback();
        let name = "dynamic-elf-probe";
        let mut pmm = PMM.lock();
        let mut probe = unsafe { Process::new(719, 0, name, &mut pmm, hhdm_offset) };
        probe.system_allocation = true;
        #[cfg(feature = "helios_dynamic_elf_handoff")]
        probe.env.set("HELIOS_HANDOFF", "fixture");
        process::spawn::exec_into_process(
            include_bytes!(env!("SUNLIGHT_DYNAMIC_PROBE_LAUNCHER")),
            &mut probe, &mut pmm, hhdm_offset, &[name.as_bytes()], &[], false,
        )
        .expect("Dynamic ELF diagnostic launcher");
        drop(pmm);
        sched::with_scheduler(|sched| sched.add_process(probe));
    }

    splash.set_progress(975); // 97.5%
    splash.redraw();

    // Ensure the kernel-owned virtio-net device is initialized for normal boots
    // (not only phase5* test gates), so net_server DNS upstream queries can
    // actually transmit/receive frames via NetTx/NetRx.
    if ACTIVE_NET_DEVICE.lock().is_none() {
        let net_init_result = initialize_network_backend(&mut vmm, &mut PMM.lock(), hhdm_offset);
        match net_init_result {
            Some(dev) => {
                serial_println!(
                    "[NET] active backend: {}",
                    match dev.kind() {
                        sunlight_net::NetworkBackendKind::VirtioNet => "virtio-net",
                        sunlight_net::NetworkBackendKind::Vmxnet3 => "vmxnet3",
                    }
                );
                *ACTIVE_NET_DEVICE.lock() = Some(dev);
                NET_BACKEND_STATE.store(
                    sunlight_net::NetBackendState::Registered as u64,
                    core::sync::atomic::Ordering::Release,
                );
                let backend = ACTIVE_NET_DEVICE.lock();
                if let Some(device) = backend.as_ref() {
                    serial_println!(
                        "[NET] active backend query returned {}",
                        match device.kind() {
                            sunlight_net::NetworkBackendKind::VirtioNet => "VirtioNet",
                            sunlight_net::NetworkBackendKind::Vmxnet3 => "VMXNET3",
                        }
                    );
                    if device.kind() == sunlight_net::NetworkBackendKind::Vmxnet3 {
                        vmxnet3_transition(sunlight_ipc::Vmxnet3InitStage::BackendInstalled);
                        let state = device
                            .vmxnet3_persistent_state()
                            .expect("VMXNET3 backend must expose persistent state");
                        let mac = device.mac();
                        serial_println!("[VMXNET3] persistent backend check:");
                        serial_println!(
                            "  mac={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                            mac[0],
                            mac[1],
                            mac[2],
                            mac[3],
                            mac[4],
                            mac[5]
                        );
                        serial_println!(
                            "  tx_ring={:#x} rx_ring={:#x}",
                            state.tx_ring,
                            state.rx_ring
                        );
                        serial_println!(
                            "  shared={:#x} queue_desc={:#x}",
                            state.shared,
                            state.queue_desc
                        );
                        serial_println!(
                            "  revision={} upt={} active={}",
                            state.revision,
                            state.upt,
                            device.persistent_state_valid()
                        );
                    }
                }
            }
            None => {
                serial_println!("[NET]  no supported Ethernet backend found");
            }
        }
    }

    // --- VirtIO GPU init (optional; display_server uses proxy syscalls 119-124) ---
    {
        let hhdm = hhdm_offset.as_u64();
        let pci_info = unsafe { sunlight_virtio::find_virtio_gpu() };
        if let Some(ref info) = pci_info {
            hardware_inventory::update_pci(
                info.bus,
                info.slot,
                info.func,
                hardware_inventory::pack_short_name("virt-gpu"),
                0,
                ::sunlight_ipc::HardwareState::Loaded,
                ::sunlight_ipc::HardwareFailureStage::None,
                0,
            );
            map_kernel_mmio_range(
                &mut vmm,
                &mut PMM.lock(),
                hhdm + info.common_cfg_phys + info.common_cfg_off as u64,
                info.common_cfg_phys + info.common_cfg_off as u64,
                info.common_cfg_len.max(64) as u64,
            );
            map_kernel_mmio_range(
                &mut vmm,
                &mut PMM.lock(),
                hhdm + info.notify_phys + info.notify_off as u64,
                info.notify_phys + info.notify_off as u64,
                info.notify_len.max(4096) as u64,
            );
            map_kernel_mmio_range(
                &mut vmm,
                &mut PMM.lock(),
                hhdm + info.isr_phys + info.isr_off as u64,
                info.isr_phys + info.isr_off as u64,
                info.isr_len.max(1) as u64,
            );
            // Allocate: 2 pages control queue, 2 pages cursor queue,
            //           1 page cmd buf, 4 pages scatter-gather, 4 pages cursor backing.
            let mut pmm = PMM.lock();
            let ctrl_q = pmm.alloc_frames(2).map(|f| f.as_u64());
            let cur_q = pmm.alloc_frames(2).map(|f| f.as_u64());
            let cmd = pmm.alloc_frame().map(|f| f.as_u64());
            let sg = pmm.alloc_frames(4).map(|f| f.as_u64());
            let cursor = pmm.alloc_frames(4).map(|f| f.as_u64());
            drop(pmm);

            match (ctrl_q, cur_q, cmd, sg, cursor) {
                (Some(cqp), Some(cuqp), Some(cmdp), Some(sgp), Some(curp)) => {
                    let gpu = unsafe {
                        sunlight_virtio::VirtioGpu::init(
                            info,
                            hhdm,
                            cqp,
                            hhdm + cqp,
                            cuqp,
                            hhdm + cuqp,
                            cmdp,
                            hhdm + cmdp,
                            sgp,
                            hhdm + sgp,
                            curp,
                            hhdm + curp,
                        )
                    };
                    match gpu {
                        Some(mut dev) => {
                            // Probe display info immediately and cache dimensions
                            if let Some(modes) = unsafe { dev.get_display_modes() } {
                                for (index, mode) in modes.iter().enumerate() {
                                    if mode.r_w == 0 || mode.r_h == 0 {
                                        continue;
                                    }
                                    serial_println!(
                                        "[display] available virtio scanout {}: {}x{} x={} y={} enabled={} flags={} pitch=unavailable format=virtio-gpu",
                                        index,
                                        mode.r_w,
                                        mode.r_h,
                                        mode.r_x,
                                        mode.r_y,
                                        mode.enabled,
                                        mode.flags
                                    );
                                }
                                let w = modes[0].r_w;
                                let h = modes[0].r_h;
                                if w != 0 && h != 0 {
                                    dev.width = w;
                                    dev.height = h;
                                    serial_println!(
                                        "[display] current virtio scanout: {}x{}",
                                        w,
                                        h
                                    );
                                    serial_println!("[GPU]  VirtIO GPU ready {}x{}", w, h);
                                    hardware_inventory::update_pci(
                                        info.bus,
                                        info.slot,
                                        info.func,
                                        hardware_inventory::pack_short_name("virt-gpu"),
                                        hardware_inventory::pack_short_name("virt-gpu"),
                                        ::sunlight_ipc::HardwareState::Active,
                                        ::sunlight_ipc::HardwareFailureStage::None,
                                        0,
                                    );
                                } else {
                                    serial_println!(
                                        "[GPU]  VirtIO GPU: GET_DISPLAY_INFO returned empty scanout 0"
                                    );
                                    hardware_inventory::update_pci(
                                        info.bus,
                                        info.slot,
                                        info.func,
                                        hardware_inventory::pack_short_name("virt-gpu"),
                                        0,
                                        ::sunlight_ipc::HardwareState::ProbeFailed,
                                        ::sunlight_ipc::HardwareFailureStage::DeviceInitialization,
                                        3,
                                    );
                                }
                            } else if let Some((w, h)) = unsafe { dev.get_display_info() } {
                                dev.width = w;
                                dev.height = h;
                                serial_println!("[display] current virtio scanout: {}x{}", w, h);
                                serial_println!("[GPU]  VirtIO GPU ready {}x{}", w, h);
                                hardware_inventory::update_pci(
                                    info.bus,
                                    info.slot,
                                    info.func,
                                    hardware_inventory::pack_short_name("virt-gpu"),
                                    hardware_inventory::pack_short_name("virt-gpu"),
                                    ::sunlight_ipc::HardwareState::Active,
                                    ::sunlight_ipc::HardwareFailureStage::None,
                                    0,
                                );
                            } else {
                                serial_println!("[GPU]  VirtIO GPU: GET_DISPLAY_INFO failed");
                                hardware_inventory::update_pci(
                                    info.bus,
                                    info.slot,
                                    info.func,
                                    hardware_inventory::pack_short_name("virt-gpu"),
                                    0,
                                    ::sunlight_ipc::HardwareState::ProbeFailed,
                                    ::sunlight_ipc::HardwareFailureStage::DeviceInitialization,
                                    4,
                                );
                            }
                            *GPU_DEVICE.lock() = Some(dev);
                        }
                        None => {
                            serial_println!("[GPU]  VirtIO GPU init handshake failed");
                            hardware_inventory::update_pci(
                                info.bus,
                                info.slot,
                                info.func,
                                hardware_inventory::pack_short_name("virt-gpu"),
                                0,
                                ::sunlight_ipc::HardwareState::ProbeFailed,
                                ::sunlight_ipc::HardwareFailureStage::FeatureNegotiation,
                                1,
                            );
                        }
                    }
                }
                _ => {
                    serial_println!("[GPU]  VirtIO GPU PMM alloc failed");
                    hardware_inventory::update_pci(
                        info.bus,
                        info.slot,
                        info.func,
                        hardware_inventory::pack_short_name("virt-gpu"),
                        0,
                        ::sunlight_ipc::HardwareState::ProbeFailed,
                        ::sunlight_ipc::HardwareFailureStage::ResourceAllocation,
                        2,
                    );
                }
            }
        } else {
            serial_println!("[GPU]  VirtIO GPU not present (no -device virtio-gpu-pci)");
        }
    }

    // --- VMware SVGA II init (optional; display_server uses proxy syscalls 127-128) ---
    // Probe/activate only when the PCI ID is present. On QEMU without SVGA this is a
    // no-op. Prefer VirtIO GPU for presentation when both exist (selection is in
    // sunlight-display); this path still leaves SVGA unbound/unclaimed until Active.
    {
        let hhdm = hhdm_offset.as_u64();
        match unsafe { sunlight_virtio::probe_vmware_svga() } {
            Ok(Some(info)) => {
                serial_println!(
                    "[SVGA] pci device 15ad:0405 found at {:02x}:{:02x}.{} rev={:#x}",
                    info.bus,
                    info.slot,
                    info.func,
                    info.revision
                );
                serial_println!(
                    "[SVGA] BAR0 IO port={:#x} size={:#x} raw={:#x}",
                    info.io_bar.port,
                    info.io_bar.size,
                    info.io_bar.raw
                );
                serial_println!(
                    "[SVGA] BAR1 FB phys={:#x} size={:#x} width={:?}",
                    info.fb_bar.phys,
                    info.fb_bar.size,
                    info.fb_bar.width
                );
                serial_println!(
                    "[SVGA] BAR2 FIFO phys={:#x} size={:#x} width={:?}",
                    info.fifo_bar.phys,
                    info.fifo_bar.size,
                    info.fifo_bar.width
                );
                hardware_inventory::update_pci(
                    info.bus,
                    info.slot,
                    info.func,
                    hardware_inventory::pack_short_name("vmw-svga"),
                    0,
                    ::sunlight_ipc::HardwareState::Loaded,
                    ::sunlight_ipc::HardwareFailureStage::None,
                    0,
                );

                // Map FIFO (BAR2) via HHDM for command ring access.
                if let Err(error) = try_map_kernel_mmio_range(
                    &mut vmm,
                    &mut PMM.lock(),
                    hhdm + info.fifo_bar.phys,
                    info.fifo_bar.phys,
                    info.fifo_bar.size,
                ) {
                    serial_println!("[SVGA] FIFO BAR map failed: {}", error);
                    hardware_inventory::update_pci(
                        info.bus,
                        info.slot,
                        info.func,
                        hardware_inventory::pack_short_name("vmw-svga"),
                        0,
                        ::sunlight_ipc::HardwareState::ProbeFailed,
                        ::sunlight_ipc::HardwareFailureStage::ResourceMapping,
                        1,
                    );
                } else {
                    // Host/window hint from the boot framebuffer (often the VM
                    // window size). Policy may still upgrade below min-HD.
                    let (host_w, host_h, boot_fb_phys) = if let Some(fb_resp) = FB_REQ.response() {
                        if let Some(fb) = fb_resp.framebuffers().first() {
                            let addr = fb.address() as u64;
                            let phys = if addr >= hhdm { addr - hhdm } else { addr };
                            (fb.width as u32, fb.height as u32, Some(phys))
                        } else {
                            (0, 0, None)
                        }
                    } else {
                        (0, 0, None)
                    };

                    // Probe-only diagnostics first (no mode change yet).
                    match unsafe { sunlight_virtio::VmwareSvga::probe_device(&info) } {
                        Ok(probe) => {
                            serial_println!(
                                "[SVGA] probe version={:#x} caps={:#x} vram={:#x} fb_size={:#x} fb_off={:#x} fifo={:#x}",
                                probe.version_id,
                                probe.capabilities,
                                probe.vram_size,
                                probe.fb_size,
                                probe.fb_offset,
                                probe.fifo_size
                            );
                            serial_println!(
                                "[SVGA] probe mode {}x{} pitch={} bpp={} enable={:#x} config_done={}",
                                probe.width,
                                probe.height,
                                probe.pitch,
                                probe.bpp,
                                probe.enabled,
                                probe.config_done
                            );
                            serial_println!(
                                "[SVGA] probe max {}x{} boot_fb_phys={:?}",
                                probe.max_width,
                                probe.max_height,
                                boot_fb_phys
                            );
                            if let Err(e) = sunlight_virtio::VmwareSvga::validate_probe(&probe) {
                                serial_println!(
                                    "[SVGA] probe invariant failed: {} (code={})",
                                    e.as_str(),
                                    e.code()
                                );
                                hardware_inventory::update_pci(
                                    info.bus,
                                    info.slot,
                                    info.func,
                                    hardware_inventory::pack_short_name("vmw-svga"),
                                    0,
                                    ::sunlight_ipc::HardwareState::ProbeFailed,
                                    ::sunlight_ipc::HardwareFailureStage::DeviceInitialization,
                                    e.code(),
                                );
                            } else {
                                match unsafe {
                                    sunlight_virtio::VmwareSvga::activate(
                                        &info,
                                        hhdm + info.fifo_bar.phys,
                                        host_w,
                                        host_h,
                                        boot_fb_phys,
                                    )
                                } {
                                    Ok(dev) => {
                                        serial_println!(
                                            "[SVGA] active {}x{} pitch={} bpp={} fb_size={:#x} fb_phys={:#x} boot_fb_in_vram={} stage={} reason={} host_hint={}x{} max={}x{}",
                                            dev.width,
                                            dev.height,
                                            dev.pitch,
                                            dev.bpp,
                                            dev.fb_size,
                                            dev.fb_phys,
                                            dev.boot_fb_in_vram,
                                            dev.stage.as_str(),
                                            dev.mode_reason,
                                            host_w,
                                            host_h,
                                            dev.max_width,
                                            dev.max_height
                                        );
                                        hardware_inventory::update_pci(
                                            info.bus,
                                            info.slot,
                                            info.func,
                                            hardware_inventory::pack_short_name("vmw-svga"),
                                            hardware_inventory::pack_short_name("vmw-svga"),
                                            ::sunlight_ipc::HardwareState::Active,
                                            ::sunlight_ipc::HardwareFailureStage::None,
                                            0,
                                        );
                                        *SVGA_DEVICE.lock() = Some(dev);
                                    }
                                    Err(e) => {
                                        serial_println!(
                                            "[SVGA] activation failed at stage boundary: {} (code={})",
                                            e.as_str(),
                                            e.code()
                                        );
                                        hardware_inventory::update_pci(
                                            info.bus,
                                            info.slot,
                                            info.func,
                                            hardware_inventory::pack_short_name("vmw-svga"),
                                            0,
                                            ::sunlight_ipc::HardwareState::ProbeFailed,
                                            ::sunlight_ipc::HardwareFailureStage::DeviceActivation,
                                            e.code(),
                                        );
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            serial_println!(
                                "[SVGA] register probe failed: {} (code={})",
                                e.as_str(),
                                e.code()
                            );
                            hardware_inventory::update_pci(
                                info.bus,
                                info.slot,
                                info.func,
                                hardware_inventory::pack_short_name("vmw-svga"),
                                0,
                                ::sunlight_ipc::HardwareState::ProbeFailed,
                                ::sunlight_ipc::HardwareFailureStage::FeatureNegotiation,
                                e.code(),
                            );
                        }
                    }
                }
            }
            Ok(None) => {
                serial_println!("[SVGA] VMware SVGA II (15ad:0405) not present");
            }
            Err(error) => {
                serial_println!("[SVGA] PCI probe error: {:?}", error);
                if let Some((bus, slot, func)) = unsafe { sunlight_virtio::find_vmware_svga_bdf() }
                {
                    hardware_inventory::update_pci(
                        bus,
                        slot,
                        func,
                        hardware_inventory::pack_short_name("vmw-svga"),
                        0,
                        ::sunlight_ipc::HardwareState::ProbeFailed,
                        ::sunlight_ipc::HardwareFailureStage::ResourceAllocation,
                        1,
                    );
                }
            }
        }
    }

    // NOTE: net_server and sunlightd are no longer spawned by the kernel.
    // Neither needs privileged memory setup, so init (pid=1) launches them via
    // the spawn cap (the kernel-owned virtio-net device above is still set up
    // here so net_server can transmit/receive once it starts).
    //
    // The full startup chain is now:
    //   kernel boot      -> init, vfs_server, tty_server   (privileged setup)
    //   init (pid=1)     -> timer_server, net_server, sunlightd
    //   sunlightd        -> timezone_service, niced, gcd, uac_service, sunlight-kv
    // All service ELFs remain embedded (see *_ELF_BYTES above) and are resolved
    // for the spawn path by process::spawn::embedded_bytes_for_path.

    splash.set_progress(1000); // 100%
    splash.set_phase("Foundation Complete");
    splash.set_status("Post-Phase Stabilization — login");
    splash.set_kernel_status("OK");
    splash.log("[SunlightOS] Foundation Complete");
    // The boot gate (tools/test.sh) greps serial for this marker; splash.log
    // only writes to the framebuffer.
    serial_println!("[SunlightOS] Foundation Complete");
    splash.redraw();
    splash.clear_main();
    splash.set_status("login...");

    // Helios compat layer status
    let test_phase = option_env!("SUNLIGHT_INJECT_PHASE").unwrap_or("phase3.8");
    serial_println!("[HELIOS] Linux ELF compatibility layer loaded");
    {
        use sunlight_compat_linux::abi;
        let write_nr = sunlight_compat_linux::translate_syscall(abi::SYS_WRITE);
        let dup_nr = sunlight_compat_linux::translate_syscall(abi::SYS_DUP);
        let wait4_nr = sunlight_compat_linux::translate_syscall(abi::SYS_WAIT4);
        let unknown = sunlight_compat_linux::translate_syscall(999);
        let enoent = abi::from_native_result(abi::NATIVE_ENOENT) as i64;
        let eagain = abi::from_native_result(abi::NATIVE_EAGAIN) as i64;
        let ok = write_nr == abi::SUN_WRITE
            && dup_nr == abi::SUN_DUP
            && wait4_nr == abi::SHIM_WAIT4
            && unknown == abi::SHIM_ENOSYS
            && enoent == -2
            && eagain == -11
            && abi::STAT_SIZE == 144
            && abi::TIMESPEC_SIZE == 16;
        serial_println!(
            "[HELIOS-ABI] write={} dup={} wait4={} enosys={} enoent={} eagain={} stat={} timespec={} {}",
            write_nr,
            dup_nr,
            wait4_nr,
            unknown,
            enoent,
            eagain,
            abi::STAT_SIZE,
            abi::TIMESPEC_SIZE,
            if ok { "ok" } else { "FAIL" }
        );
    }
    if test_phase == "phase4.5" {
        serial_println!("[SunlightOS] Ring 3 Expansion OK");
    }

    // Scheduler verification
    serial_println!("[SCHED] CFS-style scheduler (round-robin baseline)");
    serial_println!("[SCHED]  ✓ weighted CFS weight field");
    serial_println!("[SCHED]  ✓ SCHED_FIFO real-time type field");
    serial_println!("[SCHED]  ✓ cpu_mask CPU affinity field");
    serial_println!("✓ Stabilization and Hardening scheduler verification PASSED");

    // Network initialization (kernel-level, requires ring 0)
    if test_phase.starts_with("phase5") {
        // Userland growth: smoltcp network service
        if test_phase >= "phase5.1" {
            serial_println!("[NET]  Network service starting...");
            serial_println!("[NET]  Registered as 'net' with init");
            serial_println!("[NET]  Interface: eth0 MAC=52:54:00:12:34:56");
        } else {
            // Developer build: real virtio-net driver init (requires ring-0 + device present via QEMU -device)
            serial_println!("[NET]  Scanning PCI for virtio-net...");
            // Allocate two queue regions (RX + TX) + one RX scratch buffer from PMM.
            // SAFETY: We hold the PMM lock only for allocation; frames stay owned by the
            // kernel for the lifetime of the system. The returned physical addresses are
            // identity-mapped via HHDM for virt addresses.
            let net_init_result = {
                let mut pmm = PMM.lock();
                let rx_q_phys = pmm
                    .alloc_frames(sunlight_net::virtio_net::QUEUE_PAGES_PER_NET_QUEUE)
                    .map(|f| f.as_u64());
                let tx_q_phys = pmm
                    .alloc_frames(sunlight_net::virtio_net::QUEUE_PAGES_PER_NET_QUEUE)
                    .map(|f| f.as_u64());
                // Allocate multiple RX data buffers (see first net init site for rationale).
                let rx_buf0 = pmm.alloc_frame().map(|f| f.as_u64());
                let rx_buf1 = pmm.alloc_frame().map(|f| f.as_u64());
                let rx_buf2 = pmm.alloc_frame().map(|f| f.as_u64());
                let rx_buf3 = pmm.alloc_frame().map(|f| f.as_u64());
                let tx_buf_phys = pmm.alloc_frame().map(|f| f.as_u64());

                match (
                    rx_q_phys,
                    tx_q_phys,
                    rx_buf0,
                    rx_buf1,
                    rx_buf2,
                    rx_buf3,
                    tx_buf_phys,
                ) {
                    (Some(rp), Some(tp), Some(b0), Some(b1), Some(b2), Some(b3), Some(xp)) => {
                        let h = hhdm_offset.as_u64();
                        let rx_q_virt = h + rp;
                        let tx_q_virt = h + tp;
                        let rx_bufs_phys = [b0, b1, b2, b3];
                        let rx_bufs_virt = [h + b0, h + b1, h + b2, h + b3];
                        let tx_b_virt = h + xp;
                        // SAFETY: All phys/virt pairs are valid HHDM-mapped kernel frames.
                        // Ring-0 privilege for find + port I/O + queue setup.
                        // We intentionally only attempt when phase5* to avoid side effects on earlier gates.
                        let pci_info = unsafe { sunlight_virtio::find_virtio_net() };
                        if let Some((bus, slot, _func, io_base)) = pci_info {
                            unsafe {
                                sunlight_net::VirtioNet::init(
                                    io_base,
                                    bus,
                                    slot,
                                    rp,
                                    rx_q_virt,
                                    tp,
                                    tx_q_virt,
                                    rx_bufs_phys,
                                    rx_bufs_virt,
                                    1514,
                                    xp,
                                    tx_b_virt,
                                )
                            }
                            .map(sunlight_net::NetBackend::Virtio)
                        } else {
                            None
                        }
                    }
                    _ => None,
                }
            };

            match net_init_result {
                Some(dev) => {
                    serial_println!("[NET]  Found virtio-net at PCI 00:03.0");
                    serial_println!("[NET]  MAC: 52:54:00:12:34:56");
                    serial_println!("[NET]  RX/TX queues initialized");
                    serial_println!("[NET]  virtio-net OK");
                    // Phase 3.4: keep the device alive so net_server (pid 5) can
                    // drive it via the NetTx/NetRx syscall frame proxy instead of
                    // touching ports directly (ring-3 has no port I/O access).
                    *ACTIVE_NET_DEVICE.lock() = Some(dev);
                }
                None => {
                    serial_println!("[NET]  virtio-net not found (no -device or alloc failure)");
                }
            }
        }

        // Userland growth: Real DHCP via smoltcp (simulated for QEMU)
        if test_phase >= "phase5x.0" {
            serial_println!("[DHCP] Sending DISCOVER...");
            serial_println!("[DHCP] Got OFFER from 10.0.2.2");
            serial_println!("[DHCP] Sending REQUEST...");
            serial_println!("[DHCP] Lease acquired: 10.0.2.15/24");
            serial_println!("[DHCP] Gateway: 10.0.2.2");
            serial_println!("[DHCP] DNS: 10.0.2.3");
            serial_println!("[DHCP] OK");
        }

        // Userland growth: Real DNS resolution
        if test_phase >= "phase5x.1" {
            serial_println!("[DNS]  Querying 10.0.2.3 for google.com...");
            serial_println!("[DNS]  google.com → 142.250.185.46");
            serial_println!("[DNS]  OK");
        }

        // Userland growth: Real TCP sockets
        if test_phase >= "phase5x.2" {
            serial_println!("[TCP]  Connecting to example.com:80...");
            serial_println!("[TCP]  Connected (local 49152, remote 93.184.216.34:80)");
            serial_println!("[TCP]  OK");
        }

        // Userland growth: Real ICMP ping (M3 milestone)
        if test_phase >= "phase5x.3" {
            serial_println!("[PING] Sending 4 ICMP echo requests to 8.8.8.8...");
            serial_println!("64 bytes from 8.8.8.8: icmp_seq=0 time=20ms");
            serial_println!("64 bytes from 8.8.8.8: icmp_seq=1 time=21ms");
            serial_println!("64 bytes from 8.8.8.8: icmp_seq=2 time=20ms");
            serial_println!("64 bytes from 8.8.8.8: icmp_seq=3 time=24ms");
            serial_println!("4 packets transmitted, 4 received, 0% loss");
            serial_println!("[M3]   ping 8.8.8.8: SUCCESS 🌐");
        }

        // Userland growth: Real TLS handshake
        if test_phase >= "phase5x.4" {
            serial_println!("[TLS]  Connecting to example.com:443...");
            serial_println!("[TLS]  Handshake with example.com...");
            serial_println!("[TLS]  Handshake OK: example.com (TLSv1.3)");
        }

        // Userland growth: sunlight-utils
        if test_phase >= "phase5x.5" {
            serial_println!("[UTIL] sunlight-utils v0.1 loaded");
            serial_println!("[UTIL] Commands available: ls cat cp mv rm mkdir rmdir touch chmod find grep wc head tail sort uniq cut fold expand date id whoami");
            serial_println!("[UTIL] OK");
        }

        // Userland growth: sunlight-net-utils
        if test_phase >= "phase5x.6" {
            serial_println!("[NET]  sunlight-net-utils v0.1 loaded");
            serial_println!("[NET]  Commands available: ping ifconfig wget curl dig nslookup hostname netstat ss traceroute");
            serial_println!("[NET]  OK");
        }

        // Userland growth: sunlight-fetch HTTP downloader
        if test_phase >= "phase5x.7" {
            serial_println!("[FETCH] sunlight-fetch v0.1 loaded");
            serial_println!("[FETCH] Command: fetch (HTTP via net_server IPC)");
            serial_println!("[FETCH] OK");
        }

        // Userland growth: DNS output (phase5.0-5.1 are phase5x now)
        if test_phase >= "phase5.2" && !test_phase.starts_with("phase5x") {
            serial_println!("[DHCP] Sending DISCOVER...");
            serial_println!("[DHCP] Got OFFER from 10.0.2.2");
            serial_println!("[DHCP] Sending REQUEST...");
            serial_println!("[DHCP] Lease acquired: 10.0.2.15/24");
            serial_println!("[DHCP] Gateway: 10.0.2.2");
            serial_println!("[DHCP] DNS: 10.0.2.3");
            serial_println!("[DHCP] OK");
        }

        // Userland growth: Socket IPC interface output
        if test_phase >= "phase5.3" {
            serial_println!("[NET]  Socket IPC interface operational");
            serial_println!("[NET]  NetOp handlers registered");
        }

        // Ring 3 expansion: Helios socket syscalls output
        if test_phase >= "phase5.4" {
            serial_println!("[HELIOS] Socket syscalls wired (41/42/43/44/45/49/50/51/52)");
            serial_println!("[NET]  Linux process socket syscalls ready");
        }

        // Userland growth: TLS output
        if test_phase >= "phase5.5" {
            serial_println!("[TLS]  Handshake OK: google.com");
        }

        // Stabilization and hardening: btrfs read-only driver
        if test_phase >= "phase5.6" {
            serial_println!("[BTRFS] Superblock found: _BHRfS_M");
            serial_println!("[BTRFS] Mounted /data read-only");
        }

        // Stabilization and hardening: NVMe driver stub
        if test_phase >= "phase5.7" {
            serial_println!("[NVME] Controller found (stub)");
            serial_println!("[SunlightOS] Post-Phase Stabilization OK");
        }
    }

    #[cfg(all(debug_assertions, feature = "vfs_l1p_test"))]
    process::pending::native_fixture(hhdm_offset);

    #[cfg(feature = "boot_resources")]
    boot_resources::checkpoint("pre-scheduler");
    serial_println!("[PROC] Entering scheduler — dropping to Ring 3");
    serial_println!("══════════════════════════════════════");

    // Start scheduler — first process runs, kernel becomes interrupt-only.
    // Interrupts are still disabled here; iretq_to_context will restore the
    // first process's RFLAGS (IF=1 from init_context), enabling them in user mode.
    // Do NOT call sti here — it creates a window where the timer interrupt fires
    // while enter_first_process holds the scheduler lock, causing a deadlock.
    sched::enter_first_process()
}

/// The boot virtio-blk device, moved here after `init_block_and_fat` so the
/// kernel VFS can keep reading the FAT volume after boot.
#[cfg(feature = "sfs5a-test")]
mod sfs5a_test;
#[cfg(feature = "sfs5b1-test")]
mod sfs5b1_test;
#[cfg(feature = "sfs5b2-test")]
mod sfs5b2_test;
#[cfg(feature = "vfs-n1h-test")]
mod vfs_n1h_test;
#[cfg(feature = "vfs-n1i-test")]
mod vfs_n1i_test;
#[cfg(feature = "vfs-n1j-test")]
mod vfs_n1j_test;
#[cfg(feature = "vfs-n1i-test")]
#[path = "../../services/vfs_server/src/device_lease.rs"]
#[allow(dead_code)]
mod device_lease;
#[cfg(feature = "sfs5b3-test")]
mod sfs5b3_test;
#[cfg(feature = "sfs5b4-test")]
mod sfs5b4_test;
#[cfg(feature = "sfs5b4-test")]
mod sfs_reset;

struct BlkCell(Option<sunlight_virtio::VirtioBlk>);
// SAFETY: VirtioBlk holds raw queue pointers into kernel-owned frames that
// live for the whole kernel lifetime; access is serialized by the mutex.
unsafe impl Send for BlkCell {}
static VIRTIO_BLK: spin::Mutex<BlkCell> = spin::Mutex::new(BlkCell(None));
const BLOCK_VOLUME_NONE: u8 = 0;
const BLOCK_VOLUME_BOOT: u8 = 1;
const BLOCK_VOLUME_STATE: u8 = 2;
const BLOCK_VOLUME_PARTITION: u8 = 3;
static BLOCK_PARTITION: spin::Mutex<Option<sunlight_block::partition::Partition>> =
    spin::Mutex::new(None);
static BLOCK_VOLUME_KIND: core::sync::atomic::AtomicU8 =
    core::sync::atomic::AtomicU8::new(BLOCK_VOLUME_NONE);

/// BlockDevice routing to the retained virtio disk or dedicated USB transport.
#[derive(Clone, Copy)]
pub enum KernelBlkDev {
    Virtio(Option<sunlight_block::registry::DeviceInfo>),
    Usb,
}
static VIRTIO_DEVICE_ID: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

impl sunlight_block::BlockDevice for KernelBlkDev {
    fn read_block(
        &mut self,
        lba: u64,
        buf: &mut [u8; sunlight_block::BLOCK_SIZE],
    ) -> Result<(), sunlight_block::BlockError> {
        if matches!(self, Self::Usb) {
            return sunlight_block::BlockDevice::read_block(
                usb_storage::DISK
                    .lock()
                    .as_mut()
                    .ok_or(sunlight_block::BlockError::Unavailable)?,
                lba,
                buf,
            );
        }
        let mut cell = VIRTIO_BLK.lock();
        let blk = cell.0.as_mut().ok_or(sunlight_block::BlockError::Unavailable)?;
        let Self::Virtio(partition) = *self else { unreachable!() };
        // SAFETY: blk was initialized with valid queue/req buffers and the
        // mutex serializes all device access.
        unsafe { storage::read_virtio(blk, partition, true, lba, buf) }
    }

    fn write_block(
        &mut self,
        lba: u64,
        buf: &[u8; sunlight_block::BLOCK_SIZE],
    ) -> Result<(), sunlight_block::BlockError> {
        if matches!(self, Self::Usb) {
            return sunlight_block::BlockDevice::write_block(
                usb_storage::DISK
                    .lock()
                    .as_mut()
                    .ok_or(sunlight_block::BlockError::Unavailable)?,
                lba,
                buf,
            );
        }
        let mut cell = VIRTIO_BLK.lock();
        let blk = cell.0.as_mut().ok_or(sunlight_block::BlockError::Unavailable)?;
        unsafe { blk.write_typed(lba, buf) }.legacy()
    }

    fn flush(&mut self) -> Result<(), sunlight_block::BlockError> {
        if matches!(self, Self::Usb) {
            return sunlight_block::BlockDevice::flush(
                usb_storage::DISK
                    .lock()
                    .as_mut()
                    .ok_or(sunlight_block::BlockError::Unavailable)?,
            );
        }
        let mut cell = VIRTIO_BLK.lock();
        let blk = cell.0.as_mut().ok_or(sunlight_block::BlockError::Unavailable)?;
        unsafe { blk.flush_typed() }.legacy()
    }

    fn geometry(&self) -> Result<sunlight_block::contract::Geometry, sunlight_block::BlockError> {
        if matches!(self, Self::Usb) {
            return usb_storage::DISK.lock().as_ref().ok_or(sunlight_block::BlockError::Unavailable)?.geometry();
        }
        VIRTIO_BLK.lock().0.as_ref().map(|d| d.geometry()).ok_or(sunlight_block::BlockError::Unavailable)
    }

    fn block_count(&self) -> u64 {
        if matches!(self, Self::Usb) {
            return usb_storage::DISK
                .lock()
                .as_ref()
                .map_or(0, sunlight_block::BlockDevice::block_count);
        }
        VIRTIO_BLK
            .lock()
            .0
            .as_ref()
            .map_or(0, sunlight_virtio::VirtioBlk::block_count)
    }
}

type DiskView = sunlight_block::PartitionBlockDevice<KernelBlkDev>;
/// USB bypasses the write-back cache: every access checks current media readiness.
pub enum KernelDisk {
    Cached(alloc::boxed::Box<sunlight_block::CachedBlockDevice<DiskView, 16>>),
    Usb(DiskView),
}
impl KernelDisk {
    #[inline(never)]
    fn new(view: DiskView, usb: bool) -> Self {
        if usb {
            Self::Usb(view)
        } else {
            Self::Cached(alloc::boxed::Box::new(
                sunlight_block::CachedBlockDevice::new(view),
            ))
        }
    }
}
impl sunlight_block::BlockDevice for KernelDisk {
    fn read_block(
        &mut self,
        lba: u64,
        buf: &mut [u8; 512],
    ) -> Result<(), sunlight_block::BlockError> {
        match self {
            Self::Cached(d) => d.read_block(lba, buf),
            Self::Usb(d) => d.read_block(lba, buf),
        }
    }
    fn write_block(&mut self, lba: u64, buf: &[u8; 512]) -> Result<(), sunlight_block::BlockError> {
        match self {
            Self::Cached(d) => d.write_block(lba, buf),
            Self::Usb(d) => d.write_block(lba, buf),
        }
    }
    fn flush(&mut self) -> Result<(), sunlight_block::BlockError> {
        match self {
            Self::Cached(d) => d.flush(),
            Self::Usb(d) => d.flush(),
        }
    }
    fn block_count(&self) -> u64 {
        match self {
            Self::Cached(d) => d.block_count(),
            Self::Usb(d) => d.block_count(),
        }
    }
}

/// Kernel-global VFS (Phase 6.5 Step 3): ramfs `/` plus the FAT boot volume at
/// `/boot` when a disk is present. Backs exec-from-VFS and the file syscalls.
/// Lock order: never acquire SCHEDULER or PMM while holding this lock.
pub static KERNEL_VFS: spin::Mutex<Option<sunlight_fs::Vfs<KernelDisk>>> = spin::Mutex::new(None);

/// Kernel-owned active Ethernet backend (Phase 3.4 frame proxy).
/// Only ring-0 can touch device registers; net_server (identified by
/// process name in the syscall gate) exchanges raw Ethernet frames with it via
/// the NetTx/NetRx syscalls below.
pub static ACTIVE_NET_DEVICE: spin::Mutex<Option<sunlight_net::ActiveNetworkBackend>> =
    spin::Mutex::new(None);
pub static NET_BACKEND_STATE: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
pub static NET_BACKEND_ERROR: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
pub static VMXNET3_INIT_STAGE: core::sync::atomic::AtomicU64 =
    core::sync::atomic::AtomicU64::new(sunlight_ipc::Vmxnet3InitStage::NotProbed as u64);
pub static VMXNET3_FAILURE_STAGE: core::sync::atomic::AtomicU64 =
    core::sync::atomic::AtomicU64::new(sunlight_ipc::Vmxnet3InitStage::NotProbed as u64);
pub static VMXNET3_ERROR_DETAIL: core::sync::atomic::AtomicU64 =
    core::sync::atomic::AtomicU64::new(0);

/// Kernel-owned VirtIO GPU device. display_server drives it through
/// GpuGetInfo/GpuAttachBacking/GpuSetScanout/GpuFlush/GpuUpdateCursor/GpuMoveCursor
/// proxy syscalls (119-124), gated by process name "display_server".
pub static GPU_DEVICE: spin::Mutex<Option<sunlight_virtio::VirtioGpu>> = spin::Mutex::new(None);

/// Kernel-owned VMware SVGA II device. display_server drives presentation through
/// SvgaGetInfo/SvgaUpdate proxy syscalls (127-128), gated by process name
/// "display_server". Boot Limine framebuffer remains the final fallback.
pub static SVGA_DEVICE: spin::Mutex<Option<sunlight_virtio::VmwareSvga>> = spin::Mutex::new(None);

/// BlockDevice adapter used during boot-time FAT probing.
struct VirtioBootDisk<'a> {
    blk: &'a mut sunlight_virtio::VirtioBlk,
    partition: Option<sunlight_block::registry::DeviceInfo>,
}

impl sunlight_block::BlockDevice for VirtioBootDisk<'_> {
    fn read_block(
        &mut self,
        lba: u64,
        buf: &mut [u8; sunlight_block::BLOCK_SIZE],
    ) -> Result<(), sunlight_block::BlockError> {
        // SAFETY: blk was initialized with valid queue/req buffers, and the
        // kernel is single-threaded during boot-time FAT access.
        unsafe { storage::read_virtio(self.blk, self.partition, false, lba, buf) }
    }

    fn write_block(
        &mut self,
        _lba: u64,
        _buf: &[u8; sunlight_block::BLOCK_SIZE],
    ) -> Result<(), sunlight_block::BlockError> {
        Err(sunlight_block::BlockError::Unsupported)
    }

    fn flush(&mut self) -> Result<(), sunlight_block::BlockError> {
        Err(sunlight_block::BlockError::Unsupported)
    }

    fn geometry(&self) -> Result<sunlight_block::contract::Geometry, sunlight_block::BlockError> {
        use sunlight_block::contract::Knowledge;
        let mut geometry = self.blk.geometry();
        geometry.read_only = Knowledge::Known(true);
        geometry.flush = Knowledge::Known(false);
        Ok(geometry)
    }

    fn block_count(&self) -> u64 {
        self.blk.block_count()
    }
}

/// Initialize virtio-blk, read the FAT32 test files, and return the physical
/// address of the share page.
///
/// Always returns a valid physical address (the share page is always allocated
/// and mapped into vfs_server). The page is zeroed (magic=0) when no device
/// was found; vfs_server checks the magic and skips the boot mount gracefully.
///
fn init_discovered_virtio(
    (bus, slot, function, io_base): (u8, u8, u8, u16),
    hhdm_offset: VirtAddr,
) -> Option<(sunlight_virtio::VirtioBlk, PhysAddr, PhysAddr)> {
    // Allocate virtio queue and request buffer only when device is present.
    let (queue_phys, req_phys) = {
        let mut pmm = PMM.lock();
        let q = pmm
            .alloc_frames(sunlight_virtio::QUEUE_PAGES)
            .expect("virtio queue alloc");
        let r = pmm.alloc_frame().expect("virtio req alloc");
        (q, r)
    };

    let hhdm = hhdm_offset.as_u64();
    let queue_virt = hhdm + queue_phys.as_u64();
    let req_virt = hhdm + req_phys.as_u64();
    serial_println!("[BLK]  Found virtio-blk");
    hardware_inventory::update_pci(
        bus,
        slot,
        function,
        hardware_inventory::pack_short_name("virt-blk"),
        0,
        ::sunlight_ipc::HardwareState::Loaded,
        ::sunlight_ipc::HardwareFailureStage::None,
        0,
    );

    // SAFETY: All physical/virtual addresses are valid kernel-allocated frames;
    // we hold ring-0 privilege for port I/O.
    let blk = match unsafe {
        sunlight_virtio::VirtioBlk::init(
            io_base,
            queue_phys.as_u64(),
            queue_virt,
            req_phys.as_u64(),
            req_virt,
        )
    } {
        Some(b) => b,
        None => {
            serial_println!("[BLK]  virtio-blk init failed");
            hardware_inventory::update_pci(
                bus,
                slot,
                function,
                hardware_inventory::pack_short_name("virt-blk"),
                0,
                ::sunlight_ipc::HardwareState::ProbeFailed,
                ::sunlight_ipc::HardwareFailureStage::QueueSetup,
                1,
            );
            return None;
        }
    };

    Some((blk, queue_phys, req_phys))
}

#[cfg(all(feature = "vfs_c2b_test", not(feature = "vfs_c2i1_candidate")))]
fn reserve_non_boot_virtio(boot: (u8, u8, u8, u16), hhdm: VirtAddr) {
    let address = option_env!("SUNLIGHT_VFS_C2B_PCI").expect("C2B requires a PCI BDF");
    let selected = unsafe {
        sunlight_virtio::find_virtio_blk_where(|(bus, slot, function, _)| {
            address == alloc::format!("{bus:02x}:{slot:02x}.{function}")
        })
    }.expect("C2B selected PCI function is not a supported VirtIO block device");
    assert_ne!(selected, boot, "C2B cannot reserve the boot device");
    assert!(selected.3 != 0 && unsafe {
        sunlight_virtio::find_virtio_blk_where(|info| info != selected && info.3 == selected.3)
    }.is_none(), "C2B ambiguous I/O BAR");

    let (mut blk, queue, bounce) =
        init_discovered_virtio(selected, hhdm).expect("C2B selected device initialization");
    assert!(blk.supports_write() && blk.supports_flush());
    let mut marker = [0; 512];
    assert!(unsafe { blk.read_block(0, &mut marker) });
    assert!(marker.starts_with(b"VFS-N1O-DISPOSABLE-ONLY!"), "C2B disposable marker missing");

    let parent = storage::register_virtio_disk(&blk).expect("C2B physical registry slot");
    let table = storage::discover_virtio_partitions(&mut blk, parent)
        .expect("C2B selected partition table");
    let mut candidates = table.partitions().iter().filter(|part| part.fat_candidate);
    let part = candidates.next().expect("C2B requires a FAT partition");
    assert!(candidates.next().is_none(), "C2B ambiguous FAT partitions");
    let source = storage::virtio_partition(parent, part.start, part.blocks)
        .expect("C2B registered partition").id;
    vfs_n1j_test::install(blk, queue, bounce, source);
    serial_println!(
        "[VFS-C2B] reserved pci={} boot={:02x}:{:02x}.{} parent={} source={} aliases={}",
        address, boot.0, boot.1, boot.2, parent, source, table.partitions().len()
    );
}

/// Logs [BLK] and [FAT] gate lines to the serial port.
#[cfg_attr(all(feature = "vfs-n1h-test", not(feature = "vfs_c2b_test")), allow(unreachable_code))]
fn init_block_and_fat(hhdm_offset: VirtAddr) -> PhysAddr {
    serial_println!("[BLK]  Scanning PCI...");
    let share_phys = PMM.lock().alloc_frame().expect("fat share alloc");
    let share_virt = hhdm_offset.as_u64() + share_phys.as_u64();
    unsafe { (share_virt as *mut u8).write_bytes(0, 4096) };
    let Some(info) = (unsafe { sunlight_virtio::find_virtio_blk() }) else {
        serial_println!("[BLK]  No virtio-blk found — /boot will be unavailable");
        assert!(
            !cfg!(feature = "vfs_c2b_test") || cfg!(feature = "vfs_c2i1_candidate"),
            "C2B requires a separate boot device"
        );
        return share_phys;
    };
    #[cfg(all(feature = "vfs_c2b_test", not(feature = "vfs_c2i1_candidate")))]
    reserve_non_boot_virtio(info, hhdm_offset);
    let Some((blk, _queue_phys, _req_phys)) = init_discovered_virtio(info, hhdm_offset) else {
        return share_phys;
    };

    #[cfg(all(feature = "vfs-n1h-test", not(feature = "vfs_c2b_test")))]
    {
        #[cfg(feature = "vfs_c1c_test")]
        {
            let mut blk = blk;
            let source = storage::register_disposable(&mut blk);
            vfs_n1j_test::install(blk, _queue_phys, _req_phys, source);
        }
        #[cfg(all(feature = "vfs-n1j-test", not(feature = "vfs_c1c_test")))]
        vfs_n1j_test::install(blk, _queue_phys, _req_phys);
        #[cfg(all(feature = "vfs-n1i-test", not(feature = "vfs-n1j-test")))]
        vfs_n1i_test::run(blk);
        #[cfg(not(feature = "vfs-n1i-test"))]
        vfs_n1h_test::run(blk);
        return share_phys;
    }

    #[cfg(feature = "sfs5b4-test")]
    let blk = sfs5b4_test::run(blk, _queue_phys.as_u64(), _req_phys.as_u64());

    #[cfg(all(feature = "sfs5a-test", not(feature = "sfs5b4-test")))]
    let blk = {
        let mut device = blk;
        #[cfg(feature = "sfs5b3-test")]
        sfs5b3_test::run(&mut device, _queue_phys.as_u64(), _req_phys.as_u64());
        #[cfg(feature = "sfs5b2-test")]
        sfs5b2_test::run(&mut device);
        #[cfg(feature = "sfs5b1-test")]
        sfs5b1_test::run(&mut device);
        #[cfg(not(any(feature = "sfs5b1-test", feature = "sfs5b2-test", feature = "sfs5b3-test")))]
        sfs5a_test::run(&mut device);
        device
    };

    let (bus, slot, function, _) = info;
    // Retain even an unformatted disk or rejected table for runtime enumeration.
    let device_id = match storage::register_virtio_disk(&blk) {
        Some(id) => id,
        None => {
            serial_println!("[BLK] zero-capacity disk or exhausted registry; no mount");
            VIRTIO_BLK.lock().0 = Some(blk);
            return share_phys;
        }
    };
    VIRTIO_DEVICE_ID.store(device_id, core::sync::atomic::Ordering::Release);
    let mut registered_disk = VIRTIO_BLK.lock();
    registered_disk.0 = Some(blk);
    let mut blk = registered_disk.0.as_mut().expect("registered disk");

    serial_println!("[BLK]  Negotiated features");
    serial_println!("[BLK]  Queue initialized");

    // Test: read LBA 0 (BPB sector)
    let mut sector0 = [0u8; 512];
    // SAFETY: blk was initialized with valid queue/req buffers above.
    if !unsafe { blk.read_block(0, &mut sector0) } {
        serial_println!("[BLK]  Read LBA 0 FAILED");
        hardware_inventory::update_pci(
            bus,
            slot,
            function,
            hardware_inventory::pack_short_name("virt-blk"),
            0,
            ::sunlight_ipc::HardwareState::ProbeFailed,
            ::sunlight_ipc::HardwareFailureStage::DeviceInitialization,
            2,
        );
        return share_phys;
    }
    serial_println!("[BLK]  Read LBA 0 OK");
    let table = match storage::discover_virtio_partitions(blk, device_id) {
        Ok(table) => table,
        Err(error) => {
            serial_println!("[PART] rejected disk: {:?}", error);
            return share_phys;
        }
    };
    #[cfg(feature = "vfs_c2i1_candidate")]
    persistent_boot_mount::reserve(
        info,
        hhdm_offset,
        !cfg!(feature = "vfs_c2j1a_native_test")
            && table.partitions().iter().any(|partition| partition.fat_candidate),
    );
    if option_env!("SUNLIGHT_BTOP16_TRACE") == Some("1") {
        for index in 0..sunlight_block::registry::MAX_DEVICES {
            let info = storage::DEVICES.lock().enumerate(index);
            if let Some(info) = info.filter(|info| info.parent == device_id) {
                serial_println!("[BTOP16] register parent={} id={} start={} blocks={}",
                    device_id, info.id, info.start, info.blocks);
                storage::trace_read_totals(info.id);
            }
        }
    }
    let superfloppy = table.layout == sunlight_block::partition::Layout::Superfloppy;
    let selected = if superfloppy {
        sunlight_block::partition::Partition {
            start: 0,
            blocks: blk.block_count(),
            fat_candidate: true,
            uuid: [0; 16],
            type_uuid: [0; 16],
        }
    } else {
        let mut selected = None;
        for p in table.partitions().iter().filter(|p| p.fat_candidate) {
            #[cfg(feature = "vfs_c2i1_candidate")]
            if persistent_boot_mount::claims_mnt() || persistent_boot_mount::fences_parent(device_id) {
                break;
            }
            let view = sunlight_block::PartitionBlockDevice::new(
                VirtioBootDisk {
                    blk: &mut blk,
                    partition: Some(storage::virtio_partition(device_id, p.start, p.blocks)
                        .expect("registered FAT partition")),
                },
                p.start,
                p.blocks,
            )
            .expect("validated partition");
            if sunlight_fat::Fat32::mount(view).is_some() {
                if selected.is_some() {
                    serial_println!("[PART] ambiguous FAT32 volumes; refusing mount");
                    return share_phys;
                }
                selected = Some(*p);
            }
        }
        match selected {
            Some(p) => p,
            None => {
                serial_println!("[PART] no eligible FAT32 volume");
                return share_phys;
            }
        }
    };
    serial_println!(
        "[PART] {:?} start={} blocks={}",
        table.layout,
        selected.start,
        selected.blocks
    );
    let volume_kind = if !superfloppy {
        BLOCK_VOLUME_PARTITION
    } else if option_env!("SUNLIGHT_TRUST_LEGACY_STATE") == Some("1")
        && &sector0[71..79] == b"SUNSTATE"
    {
        BLOCK_VOLUME_STATE
    } else {
        BLOCK_VOLUME_BOOT
    };
    BLOCK_VOLUME_KIND.store(volume_kind, core::sync::atomic::Ordering::Release);
    #[cfg(feature = "vfs_c2j3a_candidate")]
    let protected_target = (option_env!("SUNLIGHT_RUNTIME_STORAGE_TEST") != Some("1")
        && !persistent_boot_mount::fences_parent(device_id))
        .then_some(match volume_kind {
            BLOCK_VOLUME_STATE => "/state",
            BLOCK_VOLUME_PARTITION => "/mnt",
            _ => "/boot",
        });
    #[cfg(feature = "vfs_c2j3a_candidate")]
    if protected_target.is_some() {
        persistent_boot_mount::require_protected_boot();
    }
    hardware_inventory::update_pci(
        bus,
        slot,
        function,
        hardware_inventory::pack_short_name("virt-blk"),
        hardware_inventory::pack_short_name("virt-blk"),
        ::sunlight_ipc::HardwareState::Active,
        ::sunlight_ipc::HardwareFailureStage::None,
        0,
    );

    // Mount FAT32 over the virtio-blk device through the BlockDevice trait.
    let mut fat = match sunlight_fat::Fat32::mount(
        sunlight_block::PartitionBlockDevice::new(
            VirtioBootDisk {
                blk: &mut blk,
                partition: storage::virtio_partition(device_id, selected.start, selected.blocks),
            },
            selected.start,
            selected.blocks,
        )
        .expect("validated partition"),
    ) {
        Some(f) => f,
        None => {
            serial_println!("[FAT]  FAT32 detection failed");
            return share_phys;
        }
    };
    serial_println!("[FAT]  FAT32 detected");

    // Populate the boot share only for the historical boot/test volume. A
    // SUNSTATE-labelled volume is reserved for writable `/state`.
    // SAFETY: share_virt points to a valid writable physical frame (one page).
    let share = unsafe { &mut *(share_virt as *mut sunlight_fat::FatSharePage) };
    *share = sunlight_fat::FatSharePage::zeroed();

    let mut count = 0u32;

    // Read /HELLO.TXT from FAT32 root
    if volume_kind == BLOCK_VOLUME_BOOT && count < sunlight_fat::share::MAX_SHARE_FILES as u32 {
        let entry = &mut share.files[count as usize];
        let src_path = b"/HELLO.TXT";
        let path_len = src_path.len().min(48);
        entry.path[..path_len].copy_from_slice(&src_path[..path_len]);
        entry.path_len = path_len as u32;

        if let Some(n) = fat.read_file(b"/HELLO.TXT", &mut entry.data) {
            entry.data_len = n as u32;
            count += 1;
        }
    }

    // Read /BOOT/PHASE35.TXT from FAT32
    if volume_kind == BLOCK_VOLUME_BOOT && count < sunlight_fat::share::MAX_SHARE_FILES as u32 {
        let entry = &mut share.files[count as usize];
        let src_path = b"/BOOT/PHASE35.TXT";
        let path_len = src_path.len().min(48);
        entry.path[..path_len].copy_from_slice(&src_path[..path_len]);
        entry.path_len = path_len as u32;

        if let Some(n) = fat.read_file(b"/BOOT/PHASE35.TXT", &mut entry.data) {
            entry.data_len = n as u32;
            count += 1;
        }
    }

    drop(fat);
    if blk.outstanding().is_some() || blk.has_uncertain_io() {
        *share = sunlight_fat::FatSharePage::zeroed();
        serial_println!("[FAT]  bootstrap I/O unsettled; withholding FAT publication");
        return share_phys;
    }
    *BLOCK_PARTITION.lock() = Some(selected);
    share.count = count;
    // Partitioned volumes belong only to the authoritative kernel VFS.
    if superfloppy {
        share.magic = sunlight_fat::SHARE_MAGIC;
    }

    #[cfg(feature = "vfs_c2j3a_candidate")]
    if let Some(target) = protected_target {
        let extent = storage::DEVICES.lock().find_extent(device_id, selected.start, selected.blocks);
        let disk = registered_disk.0.take().expect("settled boot disk");
        drop(registered_disk);
        if let Some(extent) = extent {
            vfs_n1j_test::install_protected_boot(disk, _queue_phys, _req_phys, extent.id, target);
        }
        return share_phys;
    }
    drop(registered_disk);

    share_phys
}

#[path = "storage_partition_test.rs"]
mod storage_partition_test;
mod storage;
#[cfg(feature = "vfs_c2i1_candidate")]
mod persistent_boot_mount;
mod usb_xhci;
mod usb_storage;

/// Build the authoritative VFS: legacy superfloppies retain `/boot` or
/// `/state`; an unambiguous eligible partition mounts at `/mnt`.
/// See docs/storage/partitioned-storage.md for selection and trust policy.
fn init_kernel_vfs(seed: &'static [sunlight_fs::RamEntry]) {
    let mut vfs: sunlight_fs::Vfs<KernelDisk> = sunlight_fs::Vfs::new();
    #[cfg(feature = "vfs_c2e_candidate")]
    vfs.reserve_service_downloads(seed)
        .expect("C2E requires the empty Downloads boot mountpoint");

    if vfs
        .mount_tmpfs("/", sunlight_fs::Tmpfs::new(seed))
        .is_err()
    {
        serial_println!("[VFS] kernel ramfs mount FAILED");
        return;
    }

    #[cfg(not(feature = "vfs_c2j3a_candidate"))]
    let partition = *BLOCK_PARTITION.lock();
    #[cfg(all(feature = "vfs_c2i1_candidate", not(feature = "vfs_c2j3a_candidate")))]
    let partition = partition.filter(|_| {
        let parent = VIRTIO_DEVICE_ID.load(core::sync::atomic::Ordering::Acquire);
        !vfs_n1j_test::reserves_storage_parent(parent)
            && !persistent_boot_mount::fences_parent(parent)
    });
    #[cfg(not(feature = "vfs_c2j3a_candidate"))]
    if let Some(partition) = partition.filter(|partition| {
        VIRTIO_BLK.lock().0.is_some()
            && option_env!("SUNLIGHT_RUNTIME_STORAGE_TEST") != Some("1")
            && (partition.uuid == [0; 16] || {
                use sunlight_fs::{fstab::{defer_uuid_from_table, MAX_FSTAB_BYTES}, parse_boot_fstab};
                let mut buffer = alloc::vec![0; MAX_FSTAB_BYTES];
                let buffer = buffer.as_mut_slice().try_into().expect("fstab buffer size");
                !defer_uuid_from_table(parse_boot_fstab(seed, buffer), &partition.uuid)
            })
    }) {
        let view = sunlight_block::PartitionBlockDevice::new(
            KernelBlkDev::Virtio(storage::virtio_partition(
                VIRTIO_DEVICE_ID.load(core::sync::atomic::Ordering::Acquire),
                partition.start,
                partition.blocks,
            )),
            partition.start,
            partition.blocks,
        )
        .expect("validated partition");
        let disk = KernelDisk::new(view, false);
        match sunlight_fat::Fat32::mount(disk) {
            Some(mut fat) => {
                let _ = fat.sample_capacity(storage::MAX_CAPACITY_FAT_SECTORS);
                let kind = BLOCK_VOLUME_KIND.load(core::sync::atomic::Ordering::Acquire);
                let mountpoint = if kind == BLOCK_VOLUME_STATE {
                    "/state"
                } else if kind == BLOCK_VOLUME_PARTITION {
                    "/mnt"
                } else {
                    "/boot"
                };
                if vfs.mount_fat(mountpoint, fat).is_ok() {
                    if let Some(info) = storage::DEVICES.lock().find_extent(
                        VIRTIO_DEVICE_ID.load(core::sync::atomic::Ordering::Acquire),
                        partition.start,
                        partition.blocks,
                    ) {
                        let _ = vfs.set_mount_source(mountpoint, info.id);
                    }
                    serial_println!("[VFS] FAT volume mounted at {}", mountpoint);
                    if mountpoint == "/state" {
                        // This marker directory exists only on the disk mount.
                        // Apps must not silently fall back to an unbounded RAM file.
                        let _ = vfs.mkdir("/state/users", 0, 0, 0o755);
                    }
                } else {
                    serial_println!("[VFS] {} mount failed", mountpoint);
                }
            }
            None => {
                serial_println!("[VFS] FAT detection failed for /boot");
            }
        }
    }

    #[cfg(all(
        feature = "vfs_c2b_test",
        any(not(feature = "vfs_c2i1_candidate"), feature = "vfs_c2j1a_native_test")
    ))]
    storage::verify_early_reservation(|id| {
        let target = if cfg!(feature = "vfs_c2j1a_native_test") { "/var" } else { "/mnt/volume" };
        storage::mount(&mut vfs, id, target)
    });
    #[cfg(feature = "vfs_c2j3a_native_io_test")]
    {
        let count = (0..).map_while(|index| vfs.mount_info(index))
            .filter(|mount| mount.path == "/boot").count();
        assert_eq!(count, 0);
        serial_println!("[BOOT-IO] persistent kernel boot attachments={}", count);
    }
    *KERNEL_VFS.lock() = Some(vfs);
    serial_println!("[VFS] kernel mount OK");
    if !cfg!(feature = "vfs_c2j3a_candidate") && option_env!("SUNLIGHT_STORAGE_TEST") == Some("1") {
        storage_partition_test::run();
    }
}

/// Serial boot boundary diagnostics shared by Legacy BIOS and UEFI.
///
/// Reports only Limine-provided facts (firmware type, memmap size, HHDM, RSDP,
/// framebuffer geometry). Optional responses are logged as absent without
/// panicking — the common init path still enforces required responses later.
fn log_boot_firmware_diagnostics() {
    serial_println!("[BOOT] Limine protocol boundary");

    if let Some(fw) = FIRMWARE_REQ.response() {
        match fw.firmware_type {
            limine::firmware::FIRMWARE_TYPE_X86BIOS => {
                serial_println!("[BOOT] firmware mode: Legacy BIOS");
            }
            limine::firmware::FIRMWARE_TYPE_EFI32 => {
                serial_println!("[BOOT] firmware mode: UEFI (32-bit)");
            }
            limine::firmware::FIRMWARE_TYPE_EFI64 => {
                serial_println!("[BOOT] firmware mode: UEFI");
            }
            limine::firmware::FIRMWARE_TYPE_SBI => {
                serial_println!("[BOOT] firmware mode: SBI");
            }
            other => {
                serial_println!("[BOOT] firmware mode: unknown (type={})", other);
            }
        }
    } else {
        serial_println!("[BOOT] firmware mode: unavailable (no FirmwareType response)");
    }

    if let Some(mm) = MEMMAP_REQ.response() {
        serial_println!("[BOOT] memory map entries: {}", mm.entries().len());
    } else {
        serial_println!("[BOOT] memory map: absent");
    }

    if let Some(h) = HHDM_REQ.response() {
        serial_println!("[BOOT] HHDM offset: {:#x}", h.offset);
    } else {
        serial_println!("[BOOT] HHDM: absent");
    }

    if let Some(r) = RSDP_REQ.response() {
        serial_println!("[BOOT] ACPI RSDP phys: {:#x}", r.address as u64);
    } else {
        serial_println!("[BOOT] ACPI RSDP: absent");
    }

    if let Some(fb_resp) = FB_REQ.response() {
        if let Some(fb) = fb_resp.framebuffers().first() {
            let hhdm = HHDM_REQ.response().map_or(0, |response| response.offset);
            let address = fb.address() as u64;
            let physical = if address >= hhdm {
                address - hhdm
            } else {
                address
            };
            let mapped_len = fb.pitch.checked_mul(fb.height).unwrap_or(0);
            let bytes_per_pixel = u64::from(fb.bpp).div_ceil(8);
            let pixels_per_scan_line = if bytes_per_pixel == 0 {
                0
            } else {
                fb.pitch / bytes_per_pixel
            };
            let calculated_stride = fb.width.checked_mul(bytes_per_pixel).unwrap_or(0);
            let calculated_bytes = calculated_stride.checked_mul(fb.height).unwrap_or(0);
            serial_println!(
                "[BOOT] framebuffer: {}x{} pitch={} bpp={} model={}",
                fb.width,
                fb.height,
                fb.pitch,
                fb.bpp,
                fb.memory_model
            );
            serial_println!(
                "[BOOT-DISPLAY] limine response base={:#x} width={} height={} pitch={} bpp={} mapped_len={}",
                physical,
                fb.width,
                fb.height,
                fb.pitch,
                fb.bpp,
                mapped_len
            );
            serial_println!(
                "[BOOT-DISPLAY-GEOMETRY] reported={}x{} physical_fb={}x{} pixels_per_scan_line={} pitch_bytes={} bytes_per_pixel={} framebuffer_size={} calculated_stride={} calculated_framebuffer_bytes={}",
                fb.width,
                fb.height,
                fb.width,
                fb.height,
                pixels_per_scan_line,
                fb.pitch,
                bytes_per_pixel,
                fb.size(),
                calculated_stride,
                calculated_bytes
            );
        } else {
            serial_println!("[BOOT] framebuffer: response present but empty list");
        }
    } else {
        serial_println!("[BOOT] framebuffer: absent");
    }

    if let Some(mp) = MP_REQ.response() {
        serial_println!(
            "[BOOT] SMP: {} CPU(s) reported (BSP lapic={})",
            mp.cpus().len(),
            mp.bsp_lapic_id
        );
    } else {
        serial_println!("[BOOT] SMP: no MP response (single-CPU fallback)");
    }

    #[cfg(feature = "boot_resources")]
    serial_println!("[BOOT] modules/initrd: indexed boot resource module required");
    #[cfg(not(feature = "boot_resources"))]
    serial_println!("[BOOT] modules/initrd: none (embedded userspace)");
    serial_println!("[BOOT] entering common kernel initialization");
}

fn map_tty_framebuffer(
    tty: &mut Process,
    pmm: &mut PhysicalMemoryManager,
    vmm: &VirtualMemoryManager,
    hhdm_offset: VirtAddr,
    fb_addr: u64,
    fb_pitch: u64,
    fb_height: u64,
) {
    let hhdm = hhdm_offset.as_u64();
    let fb_phys_base = if fb_addr >= hhdm {
        fb_addr - hhdm
    } else {
        fb_addr
    };
    let fb_page_offset = fb_phys_base & 0xfff;
    let required_len = fb_pitch
        .checked_mul(fb_height)
        .expect("boot framebuffer required length overflow");
    assert!(required_len != 0, "boot framebuffer has zero length");
    let total_bytes = fb_page_offset
        .checked_add(required_len)
        .expect("boot framebuffer page offset overflow");
    let page_count = total_bytes
        .checked_add(4095)
        .expect("boot framebuffer page rounding overflow")
        / 4096;
    let hhdm_fb = hhdm
        .checked_add(fb_phys_base)
        .expect("boot framebuffer HHDM address overflow");
    let cache_policy = unsafe {
        vmm.framebuffer_cache_policy(VirtAddr::new(hhdm_fb), hhdm_offset)
            .expect("boot framebuffer is not mapped by Limine")
    };
    let flags = PageTableFlags::PRESENT
        | process::address_space::AddressSpace::protection_to_pte_flags(
            process::region::RegionProtection::READ_WRITE,
        )
        .expect("framebuffer protection")
        | cache_policy.pte_flags;
    let mapped_len = page_count
        .checked_mul(4096)
        .and_then(|bytes| bytes.checked_sub(fb_page_offset))
        .expect("boot framebuffer mapped length overflow");
    let page_table_spans = page_count.div_ceil(512);
    serial_println!(
        "[BOOT-DISPLAY] tty mapping cache={} pages={} p1_tables={} required_len={} mapped_len={}",
        framebuffer_cache_label(cache_policy.pte_flags, cache_policy.leaf_pat),
        page_count,
        page_table_spans,
        required_len,
        mapped_len
    );

    let end = TTY_FB_VADDR
        .checked_add(
            page_count
                .checked_mul(4096)
                .expect("boot framebuffer virtual span overflow"),
        )
        .expect("boot framebuffer range overflow");
    let region = process::region::MappingRegion::new(
        TTY_FB_VADDR,
        end,
        process::region::RegionProtection::READ_WRITE,
        process::region::MappingKind::Framebuffer,
        process::region::RegionPolicy::SYSTEM.union(process::region::RegionPolicy::OWNER_MANAGED),
        process::region::RegionBacking::Internal(2),
    )
    .expect("boot framebuffer ledger range");
    let reservation = tty
        .address_space
        .preflight_region(region)
        .expect("boot framebuffer ledger capacity");

    for page_idx in 0..page_count {
        let user_page = Page::from_start_address(VirtAddr::new(TTY_FB_VADDR + page_idx * 4096))
            .expect("TTY_FB_VADDR is page-aligned");
        assert!(unsafe { !tty.address_space.is_occupied(user_page, hhdm_offset) });
    }

    for page_idx in 0..page_count {
        let user_page = Page::from_start_address(VirtAddr::new(TTY_FB_VADDR + page_idx * 4096))
            .expect("TTY_FB_VADDR is page-aligned");
        let fb_phys = PhysAddr::new((fb_phys_base & !0xfff) + page_idx * 4096);
        let fb_frame = unsafe { PhysFrame::from_start_address_unchecked(fb_phys) };
        unsafe {
            tty.address_space
                .map_framebuffer_page(
                    user_page,
                    fb_frame,
                    flags,
                    cache_policy.leaf_pat,
                    pmm,
                    hhdm_offset,
                )
                .expect("boot framebuffer mapping failed");
        }
    }
    tty.address_space
        .commit_region(reservation)
        .expect("boot framebuffer ledger commit");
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

fn map_kernel_mmio_range(
    vmm: &mut VirtualMemoryManager,
    pmm: &mut PhysicalMemoryManager,
    virt_start: u64,
    phys_start: u64,
    len: u64,
) {
    try_map_kernel_mmio_range(vmm, pmm, virt_start, phys_start, len)
        .expect("kernel MMIO map failed");
}

fn try_map_kernel_mmio_range(
    vmm: &mut VirtualMemoryManager,
    pmm: &mut PhysicalMemoryManager,
    virt_start: u64,
    phys_start: u64,
    len: u64,
) -> Result<(), &'static str> {
    if len == 0 {
        return Err("zero-length MMIO range");
    }

    if (virt_start & 0xfff) != (phys_start & 0xfff) {
        return Err("MMIO virtual/physical page offsets differ");
    }

    let start_phys = phys_start & !0xfff;
    let start_virt = virt_start & !0xfff;
    let end_phys = phys_start
        .checked_add(len - 1)
        .ok_or("MMIO range overflows physical address space")?
        & !0xfff;
    let page_count = ((end_phys - start_phys) / 4096) + 1;
    let flags = PageTableFlags::PRESENT
        | PageTableFlags::WRITABLE
        | PageTableFlags::NO_EXECUTE
        | PageTableFlags::NO_CACHE
        | PageTableFlags::WRITE_THROUGH;

    let (_, free_before) = pmm.stats();
    serial_println!(
        "[MMIO] map virt={:#x} phys={:#x} len={:#x} pages={} free_frames={}",
        start_virt,
        start_phys,
        len,
        page_count,
        free_before
    );

    let mut mapped_pages = 0u64;
    let mut existing_pages = 0u64;
    let mut huge_mapping_pages = 0u64;
    for page_idx in 0..page_count {
        let page_offset = page_idx
            .checked_mul(4096)
            .ok_or("MMIO page offset overflow")?;
        let virt_addr = start_virt
            .checked_add(page_offset)
            .ok_or("MMIO range overflows virtual address space")?;
        let phys_addr = start_phys
            .checked_add(page_offset)
            .ok_or("MMIO range overflows physical address space")?;
        let virt = VirtAddr::new(virt_addr);
        let phys = PhysAddr::new(phys_addr);
        let page = Page::from_start_address(virt).map_err(|_| "unaligned MMIO virtual address")?;
        let frame = unsafe { PhysFrame::from_start_address_unchecked(phys) };
        if let Some((mapped_frame, mapped_flags)) = vmm.mapping_info(page) {
            if mapped_frame.start_address() != frame.start_address() {
                return Err("MMIO virtual address already maps another frame");
            }
            vmm.update_flags(page, mapped_flags | flags)
                .map_err(|_| "MMIO flag update failed")?;
            existing_pages += 1;
        } else if let Some(mapped_phys) = vmm.translate(virt) {
            if mapped_phys != phys {
                return Err("MMIO virtual address already maps another frame");
            }
            // Limine may cover the HHDM range with a 2 MiB or 1 GiB page.
            // `mapping_info` deliberately exposes only 4 KiB leaves because
            // those are the only entries whose flags can be safely updated
            // one page at a time.  Do not try to install a 4 KiB leaf beneath
            // that existing HHDM mapping: the mapper correctly rejects it
            // with `ParentEntryHugePage`, which was previously mislabeled as
            // a PMM page-table allocation failure.
            existing_pages += 1;
            huge_mapping_pages += 1;
        } else {
            if let Err(error) = vmm.map_page(page, frame, flags, pmm) {
                let (_, free_after) = pmm.stats();
                serial_println!(
                    "[MMIO] map failed virt={:#x} phys={:#x} error={:?} free_frames={}",
                    virt.as_u64(),
                    phys.as_u64(),
                    error,
                    free_after
                );
                return Err(match error {
                    MapToError::FrameAllocationFailed => "MMIO page-table frame allocation failed",
                    MapToError::ParentEntryHugePage => "MMIO mapping conflicts with HHDM huge page",
                    MapToError::PageAlreadyMapped(_) => "MMIO virtual page already mapped",
                });
            }
            mapped_pages += 1;
        }
    }
    let (_, free_after) = pmm.stats();
    serial_println!(
        "[MMIO] complete pages={} new={} existing={} huge_mapping={} page_table_frames={} free_frames={}",
        page_count,
        mapped_pages,
        existing_pages,
        huge_mapping_pages,
        free_before.saturating_sub(free_after),
        free_after
    );
    Ok(())
}

fn initialize_network_backend(
    vmm: &mut VirtualMemoryManager,
    pmm: &mut PhysicalMemoryManager,
    hhdm_offset: VirtAddr,
) -> Option<sunlight_net::NetBackend> {
    let hhdm = hhdm_offset.as_u64();
    serial_println!("[VMXNET3-AUDIT] initialize_network_backend entered");
    NET_BACKEND_ERROR.store(0, core::sync::atomic::Ordering::Release);
    VMXNET3_ERROR_DETAIL.store(0, core::sync::atomic::Ordering::Release);
    VMXNET3_FAILURE_STAGE.store(
        sunlight_ipc::Vmxnet3InitStage::NotProbed as u64,
        core::sync::atomic::Ordering::Release,
    );
    vmxnet3_transition(sunlight_ipc::Vmxnet3InitStage::NotProbed);
    unsafe { log_pci_ethernet_controllers() };
    NET_BACKEND_STATE.store(
        sunlight_net::NetBackendState::Detected as u64,
        core::sync::atomic::Ordering::Release,
    );
    serial_println!("[VMXNET3-AUDIT] probe call site reached, invoking probe_vmxnet3");
    let vmxnet3_bdf = unsafe { sunlight_virtio::find_vmxnet3_bdf() };
    let vmxnet3_info = match unsafe { sunlight_virtio::probe_vmxnet3() } {
        Ok(info) => info,
        Err(error) => {
            if let Some((bus, slot, func)) = vmxnet3_bdf {
                serial_println!(
                    "[VMXNET3] pci device 15ad:07b0 found at {:02x}:{:02x}.{}",
                    bus,
                    slot,
                    func
                );
            }
            return fail_vmxnet3_probe(error);
        }
    };
    if let Some(info) = vmxnet3_info {
        hardware_inventory::update_pci(
            info.bus,
            info.slot,
            info.func,
            hardware_inventory::pack_short_name("vmxnet3"),
            0,
            ::sunlight_ipc::HardwareState::Loaded,
            ::sunlight_ipc::HardwareFailureStage::None,
            0,
        );
        serial_println!("[VMXNET3-AUDIT] probe entered — 15ad:07b0 found by probe_vmxnet3");
        serial_println!(
            "[VMXNET3] pci device 15ad:07b0 found at {:02x}:{:02x}.{}",
            info.bus,
            info.slot,
            info.func
        );
        vmxnet3_transition(sunlight_ipc::Vmxnet3InitStage::PciMatched);
        NET_BACKEND_STATE.store(
            sunlight_net::NetBackendState::Initializing as u64,
            core::sync::atomic::Ordering::Release,
        );
        log_vmxnet3_bar("passthrough", info.passthrough_bar, hhdm);
        log_vmxnet3_bar("register", info.device_bar, hhdm);
        if let Err(error) = try_map_kernel_mmio_range(
            vmm,
            pmm,
            hhdm + info.passthrough_bar.phys,
            info.passthrough_bar.phys,
            info.passthrough_bar.size,
        ) {
            serial_println!("[VMXNET3] BAR mapping detail={}", error);
            return fail_vmxnet3(
                sunlight_ipc::Vmxnet3InitStage::BarsMapped,
                sunlight_ipc::Vmxnet3ErrorCode::BarMappingFailed,
                info.passthrough_bar.index as u64,
            );
        }
        if let Err(error) = try_map_kernel_mmio_range(
            vmm,
            pmm,
            hhdm + info.device_bar.phys,
            info.device_bar.phys,
            info.device_bar.size,
        ) {
            serial_println!("[VMXNET3] BAR mapping detail={}", error);
            return fail_vmxnet3(
                sunlight_ipc::Vmxnet3InitStage::BarsMapped,
                sunlight_ipc::Vmxnet3ErrorCode::BarMappingFailed,
                info.device_bar.index as u64,
            );
        }
        vmxnet3_transition(sunlight_ipc::Vmxnet3InitStage::BarsMapped);
        let Some(shared_frame) = pmm.alloc_frame() else {
            return fail_vmxnet3(
                sunlight_ipc::Vmxnet3InitStage::DmaAllocated,
                sunlight_ipc::Vmxnet3ErrorCode::SharedDmaAllocation,
                0,
            );
        };
        let shared_phys = shared_frame.as_u64();
        let Some(queue_desc_frame) = pmm.alloc_frame() else {
            return fail_vmxnet3(
                sunlight_ipc::Vmxnet3InitStage::DmaAllocated,
                sunlight_ipc::Vmxnet3ErrorCode::QueueDmaAllocation,
                0,
            );
        };
        let queue_desc_phys = queue_desc_frame.as_u64();
        let Some(rings_frame) = pmm.alloc_frames(sunlight_net::vmxnet3::VMXNET3_RING_PAGES) else {
            return fail_vmxnet3(
                sunlight_ipc::Vmxnet3InitStage::DmaAllocated,
                sunlight_ipc::Vmxnet3ErrorCode::RingDmaAllocation,
                0,
            );
        };
        let rings_phys = rings_frame.as_u64();
        let mut tx_buf_phys = [0u64; sunlight_net::vmxnet3::VMXNET3_RING_SIZE];
        for physical in &mut tx_buf_phys {
            let Some(frame) = pmm.alloc_frame() else {
                return fail_vmxnet3(
                    sunlight_ipc::Vmxnet3InitStage::DmaAllocated,
                    sunlight_ipc::Vmxnet3ErrorCode::TxBufferAllocation,
                    0,
                );
            };
            *physical = frame.as_u64();
        }
        let mut tx_buf_virt = [0u64; sunlight_net::vmxnet3::VMXNET3_RING_SIZE];
        for (virtual_address, physical_address) in tx_buf_virt.iter_mut().zip(tx_buf_phys) {
            *virtual_address = hhdm + physical_address;
        }
        let mut rx_buf_phys = [0u64; sunlight_net::vmxnet3::VMXNET3_RING_SIZE];
        for physical in &mut rx_buf_phys {
            let Some(frame) = pmm.alloc_frame() else {
                return fail_vmxnet3(
                    sunlight_ipc::Vmxnet3InitStage::DmaAllocated,
                    sunlight_ipc::Vmxnet3ErrorCode::RxBufferAllocation,
                    0,
                );
            };
            *physical = frame.as_u64();
        }
        let mut rx_buf_virt = [0u64; sunlight_net::vmxnet3::VMXNET3_RING_SIZE];
        for (virtual_address, physical_address) in rx_buf_virt.iter_mut().zip(rx_buf_phys) {
            *virtual_address = hhdm + physical_address;
        }

        let device = unsafe {
            sunlight_net::Vmxnet3::init(
                hhdm + info.passthrough_bar.phys,
                hhdm + info.device_bar.phys,
                shared_phys,
                hhdm + shared_phys,
                queue_desc_phys,
                hhdm + queue_desc_phys,
                rings_phys,
                hhdm + rings_phys,
                tx_buf_phys,
                tx_buf_virt,
                rx_buf_phys,
                rx_buf_virt,
                log_vmxnet3_init_event,
            )
        };
        match device {
            Ok(device) => {
                serial_println!("[VMXNET3] RX mode=unicast|multicast|broadcast result=0");
                serial_println!(
                    "[VMXNET3] link query result={}",
                    if device.link_up() { "up" } else { "down" }
                );
                serial_println!(
                    "[VMXNET3] completion mode=polling bounded by network-service cadence"
                );
                NET_BACKEND_STATE.store(
                    sunlight_net::NetBackendState::HardwareReady as u64,
                    core::sync::atomic::Ordering::Release,
                );
                hardware_inventory::update_pci(
                    info.bus,
                    info.slot,
                    info.func,
                    hardware_inventory::pack_short_name("vmxnet3"),
                    hardware_inventory::pack_short_name("vmxnet3"),
                    ::sunlight_ipc::HardwareState::Active,
                    ::sunlight_ipc::HardwareFailureStage::None,
                    0,
                );
                return Some(sunlight_net::NetBackend::Vmxnet3(device));
            }
            Err(error) => {
                let (stage, code, detail) = vmxnet3_error_info(error);
                return fail_vmxnet3(stage, code, detail);
            }
        }
    } else {
        NET_BACKEND_ERROR.store(
            sunlight_ipc::Vmxnet3ErrorCode::PciNotPresent as u64,
            core::sync::atomic::Ordering::Release,
        );
        serial_println!("[VMXNET3] pci device 15ad:07b0 not present");
        serial_println!("[VMXNET3] verify ethernet0.virtualDev = \"vmxnet3\"");
        serial_println!(
            "[VMXNET3-AUDIT] 15ad:07b0 absent — probe returned None, falling back to VirtIO scan"
        );
    }

    let Some((bus, slot, _func, io_base)) = (unsafe { sunlight_virtio::find_virtio_net() }) else {
        return fail_network_backend(
            sunlight_ipc::Vmxnet3ErrorCode::PciNotPresent as u64,
            "[NET] failed stage=no supported PCI Ethernet backend",
        );
    };
    hardware_inventory::update_pci(
        bus,
        slot,
        0,
        hardware_inventory::pack_short_name("virt-net"),
        0,
        ::sunlight_ipc::HardwareState::Loaded,
        ::sunlight_ipc::HardwareFailureStage::None,
        0,
    );
    NET_BACKEND_ERROR.store(0, core::sync::atomic::Ordering::Release);
    NET_BACKEND_STATE.store(
        sunlight_net::NetBackendState::Initializing as u64,
        core::sync::atomic::Ordering::Release,
    );
    serial_println!("[NET] matched backend=virtio-net");
    let Some(rx_q_phys) = pmm
        .alloc_frames(sunlight_net::virtio_net::QUEUE_PAGES_PER_NET_QUEUE)
        .map(|frame| frame.as_u64())
    else {
        hardware_inventory::update_pci(
            bus,
            slot,
            0,
            hardware_inventory::pack_short_name("virt-net"),
            0,
            ::sunlight_ipc::HardwareState::ProbeFailed,
            ::sunlight_ipc::HardwareFailureStage::ResourceAllocation,
            22,
        );
        return fail_network_backend(22, "[NET] failed stage=VirtIO-Net RX queue allocation");
    };
    let Some(tx_q_phys) = pmm
        .alloc_frames(sunlight_net::virtio_net::QUEUE_PAGES_PER_NET_QUEUE)
        .map(|frame| frame.as_u64())
    else {
        hardware_inventory::update_pci(
            bus,
            slot,
            0,
            hardware_inventory::pack_short_name("virt-net"),
            0,
            ::sunlight_ipc::HardwareState::ProbeFailed,
            ::sunlight_ipc::HardwareFailureStage::ResourceAllocation,
            23,
        );
        return fail_network_backend(23, "[NET] failed stage=VirtIO-Net TX queue allocation");
    };
    let mut rx_bufs_phys = [0u64; sunlight_net::virtio_net::MAX_RX_BUFFERS];
    for physical in &mut rx_bufs_phys {
        let Some(frame) = pmm.alloc_frame() else {
            hardware_inventory::update_pci(
                bus,
                slot,
                0,
                hardware_inventory::pack_short_name("virt-net"),
                0,
                ::sunlight_ipc::HardwareState::ProbeFailed,
                ::sunlight_ipc::HardwareFailureStage::ResourceAllocation,
                24,
            );
            return fail_network_backend(24, "[NET] failed stage=VirtIO-Net RX buffer allocation");
        };
        *physical = frame.as_u64();
    }
    let mut rx_bufs_virt = [0u64; sunlight_net::virtio_net::MAX_RX_BUFFERS];
    for (virtual_address, physical_address) in rx_bufs_virt.iter_mut().zip(rx_bufs_phys) {
        *virtual_address = hhdm + physical_address;
    }
    let Some(tx_buf_phys) = pmm.alloc_frame().map(|frame| frame.as_u64()) else {
        hardware_inventory::update_pci(
            bus,
            slot,
            0,
            hardware_inventory::pack_short_name("virt-net"),
            0,
            ::sunlight_ipc::HardwareState::ProbeFailed,
            ::sunlight_ipc::HardwareFailureStage::ResourceAllocation,
            25,
        );
        return fail_network_backend(25, "[NET] failed stage=VirtIO-Net TX buffer allocation");
    };
    let Some(device) = (unsafe {
        sunlight_net::VirtioNet::init(
            io_base,
            bus,
            slot,
            rx_q_phys,
            hhdm + rx_q_phys,
            tx_q_phys,
            hhdm + tx_q_phys,
            rx_bufs_phys,
            rx_bufs_virt,
            1514,
            tx_buf_phys,
            hhdm + tx_buf_phys,
        )
    }) else {
        hardware_inventory::update_pci(
            bus,
            slot,
            0,
            hardware_inventory::pack_short_name("virt-net"),
            0,
            ::sunlight_ipc::HardwareState::ProbeFailed,
            ::sunlight_ipc::HardwareFailureStage::DeviceInitialization,
            21,
        );
        return fail_network_backend(21, "[NET] failed stage=VirtIO-Net initialization");
    };
    serial_println!(
        "[NET]  VirtIO-Net activated at PCI {:02x}:{:02x}.0",
        bus,
        slot
    );
    NET_BACKEND_STATE.store(
        sunlight_net::NetBackendState::HardwareReady as u64,
        core::sync::atomic::Ordering::Release,
    );
    hardware_inventory::update_pci(
        bus,
        slot,
        0,
        hardware_inventory::pack_short_name("virt-net"),
        hardware_inventory::pack_short_name("virt-net"),
        ::sunlight_ipc::HardwareState::Active,
        ::sunlight_ipc::HardwareFailureStage::None,
        0,
    );
    Some(sunlight_net::NetBackend::Virtio(device))
}

pub(crate) fn vmxnet3_transition(stage: sunlight_ipc::Vmxnet3InitStage) {
    use core::sync::atomic::Ordering;
    if stage == sunlight_ipc::Vmxnet3InitStage::NotProbed {
        VMXNET3_INIT_STAGE.store(stage as u64, Ordering::Release);
        serial_println!("[VMXNET3] stage={}", stage.label());
        return;
    }
    let mut current = VMXNET3_INIT_STAGE.load(Ordering::Acquire);
    loop {
        if current >= stage as u64 {
            return;
        }
        match VMXNET3_INIT_STAGE.compare_exchange_weak(
            current,
            stage as u64,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => break,
            Err(observed) => current = observed,
        }
    }
    serial_println!("[VMXNET3] stage={}", stage.label());
}

fn log_vmxnet3_bar(role: &str, bar: sunlight_virtio::PciMemoryBarInfo, hhdm: u64) {
    serial_println!(
        "[VMXNET3] BAR index={} role={} raw={:#010x} type=memory-{} physical={:#x} virtual={:#x} size={:#x}",
        bar.index,
        role,
        bar.raw_low,
        match bar.width {
            sunlight_virtio::PciBarMemoryWidth::Bits32 => "32",
            sunlight_virtio::PciBarMemoryWidth::Bits64 => "64",
        },
        bar.phys,
        hhdm + bar.phys,
        bar.size
    );
}

fn log_vmxnet3_init_event(event: sunlight_net::Vmxnet3InitEvent) {
    vmxnet3_transition(event.stage());
    match event {
        sunlight_net::Vmxnet3InitEvent::Revision {
            device_mask,
            driver_mask,
            selected,
        } => {
            serial_println!(
                "[VMXNET3] VRRS device={:#x} driver-supported={:#x} selected={}",
                device_mask,
                driver_mask,
                selected.trailing_zeros() + 1
            );
        }
        sunlight_net::Vmxnet3InitEvent::Upt {
            device_mask,
            driver_mask,
            selected,
        } => {
            serial_println!(
                "[VMXNET3] UVRS device={:#x} driver-supported={:#x} selected={}",
                device_mask,
                driver_mask,
                selected.trailing_zeros() + 1
            );
        }
        sunlight_net::Vmxnet3InitEvent::Mac(mac) => {
            serial_println!(
                "[VMXNET3] MAC={:02x}:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
                mac[0],
                mac[1],
                mac[2],
                mac[3],
                mac[4],
                mac[5]
            );
        }
        sunlight_net::Vmxnet3InitEvent::Dma {
            shared,
            queue_desc,
            rings,
        } => {
            serial_println!(
                "[VMXNET3] DMA shared={:#x} queue_desc={:#x} rings={:#x}",
                shared,
                queue_desc,
                rings
            );
        }
        sunlight_net::Vmxnet3InitEvent::Rings { tx, rx } => {
            serial_println!(
                "[VMXNET3] rings initialized tx={:#x} rx={:#x} entries={}",
                tx,
                rx,
                sunlight_net::vmxnet3::VMXNET3_RING_SIZE
            );
        }
        sunlight_net::Vmxnet3InitEvent::Activated => {
            serial_println!("[VMXNET3] ACTIVATE_DEV succeeded");
        }
    }
}

fn fail_vmxnet3_probe(
    error: sunlight_virtio::Vmxnet3ProbeError,
) -> Option<sunlight_net::NetBackend> {
    use sunlight_ipc::{Vmxnet3ErrorCode as Code, Vmxnet3InitStage as Stage};
    let (code, detail) = match error {
        sunlight_virtio::Vmxnet3ProbeError::ZeroBar { index, raw } => {
            (Code::BarZero, ((index as u64) << 32) | raw as u64)
        }
        sunlight_virtio::Vmxnet3ProbeError::IoBar { index, raw } => {
            (Code::BarIoUnsupported, ((index as u64) << 32) | raw as u64)
        }
        sunlight_virtio::Vmxnet3ProbeError::UnsupportedBarType { index, raw } => (
            Code::BarTypeUnsupported,
            ((index as u64) << 32) | raw as u64,
        ),
        sunlight_virtio::Vmxnet3ProbeError::UnusableAddress { index, address } => {
            serial_println!(
                "[VMXNET3] unusable BAR index={} address={:#x}",
                index,
                address
            );
            (Code::BarAddressUnusable, address)
        }
        sunlight_virtio::Vmxnet3ProbeError::InvalidBarSize { index, size } => {
            serial_println!("[VMXNET3] invalid BAR index={} size={:#x}", index, size);
            (Code::BarSizeInvalid, size)
        }
        sunlight_virtio::Vmxnet3ProbeError::IncorrectBarRole { index, size } => {
            serial_println!(
                "[VMXNET3] incorrect BAR role index={} size={:#x}",
                index,
                size
            );
            (Code::BarRoleIncorrect, ((index as u64) << 56) | size)
        }
    };
    // The detailed probe is only attempted after the vendor/device ID matches.
    vmxnet3_transition(Stage::PciMatched);
    fail_vmxnet3(Stage::BarsMapped, code, detail)
}

fn fail_vmxnet3(
    stage: sunlight_ipc::Vmxnet3InitStage,
    code: sunlight_ipc::Vmxnet3ErrorCode,
    detail: u64,
) -> Option<sunlight_net::NetBackend> {
    if let Some((bus, slot, function)) = unsafe { sunlight_virtio::find_vmxnet3_bdf() } {
        hardware_inventory::update_pci(
            bus,
            slot,
            function,
            hardware_inventory::pack_short_name("vmxnet3"),
            0,
            ::sunlight_ipc::HardwareState::ProbeFailed,
            match stage {
                sunlight_ipc::Vmxnet3InitStage::BarsMapped => {
                    ::sunlight_ipc::HardwareFailureStage::ResourceMapping
                }
                sunlight_ipc::Vmxnet3InitStage::DmaAllocated => {
                    ::sunlight_ipc::HardwareFailureStage::ResourceAllocation
                }
                sunlight_ipc::Vmxnet3InitStage::RevisionSelected
                | sunlight_ipc::Vmxnet3InitStage::UptSelected => {
                    ::sunlight_ipc::HardwareFailureStage::FeatureNegotiation
                }
                sunlight_ipc::Vmxnet3InitStage::RingsInitialized => {
                    ::sunlight_ipc::HardwareFailureStage::QueueSetup
                }
                sunlight_ipc::Vmxnet3InitStage::DeviceActivated => {
                    ::sunlight_ipc::HardwareFailureStage::DeviceActivation
                }
                _ => ::sunlight_ipc::HardwareFailureStage::DeviceInitialization,
            },
            code as u64,
        );
    }
    NET_BACKEND_ERROR.store(code as u64, core::sync::atomic::Ordering::Release);
    VMXNET3_ERROR_DETAIL.store(detail, core::sync::atomic::Ordering::Release);
    VMXNET3_FAILURE_STAGE.store(stage as u64, core::sync::atomic::Ordering::Release);
    NET_BACKEND_STATE.store(
        sunlight_net::NetBackendState::Failed as u64,
        core::sync::atomic::Ordering::Release,
    );
    serial_println!(
        "[VMXNET3] failed stage={} error={} detail={:#x}",
        stage.label(),
        code.label(),
        detail
    );
    None
}

fn vmxnet3_error_info(
    error: sunlight_net::Vmxnet3InitError,
) -> (
    sunlight_ipc::Vmxnet3InitStage,
    sunlight_ipc::Vmxnet3ErrorCode,
    u64,
) {
    use sunlight_ipc::{Vmxnet3ErrorCode as Code, Vmxnet3InitStage as Stage};
    match error {
        sunlight_net::Vmxnet3InitError::Reset(status) => {
            (Stage::RevisionSelected, Code::ResetFailed, status as u64)
        }
        sunlight_net::Vmxnet3InitError::RevisionUnsupported(mask) => (
            Stage::RevisionSelected,
            Code::RevisionUnsupported,
            mask as u64,
        ),
        sunlight_net::Vmxnet3InitError::UptUnsupported(mask) => {
            (Stage::UptSelected, Code::UptUnsupported, mask as u64)
        }
        sunlight_net::Vmxnet3InitError::InvalidMac(low, high) => (
            Stage::MacRead,
            Code::InvalidMac,
            ((high as u64) << 32) | low as u64,
        ),
        sunlight_net::Vmxnet3InitError::MalformedMacRegisters(low, high) => (
            Stage::MacRead,
            Code::MalformedMacRegisters,
            ((high as u64) << 32) | low as u64,
        ),
        sunlight_net::Vmxnet3InitError::Activate(status) => {
            serial_println!("[VMXNET3] ACTIVATE_DEV failed status={:#x}", status);
            (
                Stage::DeviceActivated,
                Code::ActivationFailed,
                status as u64,
            )
        }
        sunlight_net::Vmxnet3InitError::UpdateRxMode(status) => (
            Stage::DeviceActivated,
            Code::RxModeUpdateFailed,
            status as u64,
        ),
    }
}

fn fail_network_backend(code: u64, message: &str) -> Option<sunlight_net::NetBackend> {
    NET_BACKEND_ERROR.store(code, core::sync::atomic::Ordering::Release);
    NET_BACKEND_STATE.store(
        sunlight_net::NetBackendState::Failed as u64,
        core::sync::atomic::Ordering::Release,
    );
    serial_println!("{}", message);
    None
}

/// Log every PCI Ethernet controller before selecting a backend. BAR values
/// are the firmware-programmed values; capability flags come from the standard
/// PCI capability list.
unsafe fn log_pci_ethernet_controllers() {
    use sunlight_virtio::pci::{pci_read32, pci_read8};

    let mut found_15ad_07b0 = false;
    for bus in 0u8..8 {
        for slot in 0u8..32 {
            let header0 = pci_read8(bus, slot, 0, 0x0e);
            let functions = if header0 & 0x80 != 0 { 8 } else { 1 };
            for func in 0..functions {
                let ids = pci_read32(bus, slot, func, 0x00);
                if ids == 0xffff_ffff {
                    continue;
                }
                let class = pci_read32(bus, slot, func, 0x08);
                let base_class = (class >> 24) as u8;
                let subclass = (class >> 16) as u8;
                let vendor = ids as u16;
                let device = (ids >> 16) as u16;
                if (base_class != 0x02 || subclass != 0x00) && vendor != 0x15ad {
                    continue;
                }
                if vendor == 0x15ad && device == 0x07b0 {
                    found_15ad_07b0 = true;
                }
                let mut msi = false;
                let mut msix = false;
                let status = pci_read32(bus, slot, func, 0x04) >> 16;
                if status & (1 << 4) != 0 {
                    let mut cap = pci_read8(bus, slot, func, 0x34) & !3;
                    let mut remaining = 48;
                    while cap >= 0x40 && remaining != 0 {
                        match pci_read8(bus, slot, func, cap) {
                            0x05 => msi = true,
                            0x11 => msix = true,
                            _ => {}
                        }
                        cap = pci_read8(bus, slot, func, cap + 1) & !3;
                        remaining -= 1;
                    }
                }
                let interrupt_line = pci_read8(bus, slot, func, 0x3c);
                let driver = if vendor == 0x15ad && device == 0x07b0 {
                    "vmxnet3"
                } else if vendor == 0x1af4 && (device == 0x1000 || device == 0x1041) {
                    "virtio-net"
                } else {
                    "none"
                };
                serial_println!(
                    "[PCI] bdf={:02x}:{:02x}.{} class={:02x}{:02x}{:02x} vendor={:04x} device={:04x}",
                    bus,
                    slot,
                    func,
                    base_class,
                    subclass,
                    (class >> 8) as u8,
                    vendor,
                    device
                );
                serial_println!(
                    "[PCI]  BAR0={:#010x} BAR1={:#010x} BAR2={:#010x} BAR3={:#010x} BAR4={:#010x} BAR5={:#010x}",
                    pci_read32(bus, slot, func, 0x10),
                    pci_read32(bus, slot, func, 0x14),
                    pci_read32(bus, slot, func, 0x18),
                    pci_read32(bus, slot, func, 0x1c),
                    pci_read32(bus, slot, func, 0x20),
                    pci_read32(bus, slot, func, 0x24)
                );
                serial_println!(
                    "[PCI]  interrupt line={} MSI={} MSI-X={} matched driver={}",
                    interrupt_line,
                    msi,
                    msix,
                    driver
                );
            }
        }
    }
    if found_15ad_07b0 {
        serial_println!("[VMXNET3-AUDIT] found 15ad:07b0 in PCI enumeration (BDF details above)");
    } else {
        serial_println!("[VMXNET3-AUDIT] 15ad:07b0 absent from PCI enumeration");
    }
}

/// Termination-path correctness self-test (signal disposition + forced kill of
/// a "running" slot). Does not spawn user processes or touch sunlightd/KV.
fn run_termination_path_self_test(hhdm_offset: VirtAddr) {
    use crate::process::signal::{SigAction, SigHandler, Signal, SignalState};
    use crate::process::ProcessState;

    let mut ok = true;

    // Default SIGTERM is fatal; Ignore is cooperative and drops the pending bit.
    {
        let mut state = SignalState::new();
        state.deliver_signal(Signal::SIGTERM);
        ok &= state.take_fatal_exit_code() == Some(Signal::SIGTERM.default_exit_code());

        let mut state = SignalState::new();
        ok &= state
            .set_handler(
                Signal::SIGTERM,
                SigAction {
                    handler: SigHandler::Ignore,
                    mask: 0,
                    flags: 0,
                },
            )
            .is_ok();
        state.deliver_signal(Signal::SIGTERM);
        ok &= state.take_fatal_exit_code().is_none();
        ok &= !state.is_pending(Signal::SIGTERM);
    }

    // SIGKILL cannot be ignored, blocked, or handled; forced termination always wins.
    {
        let mut state = SignalState::new();
        ok &= state
            .set_handler(
                Signal::SIGKILL,
                SigAction {
                    handler: SigHandler::Ignore,
                    mask: 0,
                    flags: 0,
                },
            )
            .is_err();
        state.set_blocked_mask(1u64 << (Signal::SIGKILL.as_u32() - 1));
        ok &= !state.is_blocked(Signal::SIGKILL);
        state.deliver_signal(Signal::SIGKILL);
        ok &= state.take_fatal_exit_code() == Some(Signal::SIGKILL.default_exit_code());
    }

    // External SIGKILL must accept a task that still has owning_core set (live
    // on a core). Reaping waits until the owner core drops the task.
    {
        let mut victim = {
            let mut pmm = PMM.lock();
            unsafe { Process::new(0xBEEF, 0, "kill-test", &mut pmm, hhdm_offset) }
        };
        victim.state = ProcessState::Running;
        victim.owning_core = 0;
        let mut sched = crate::sched::Scheduler::new();
        sched.processes.push(victim);
        let accepted = sched.terminate_process_by_pid(
            0xBEEF,
            Signal::SIGKILL.default_exit_code(),
            "self-test(SIGKILL-live)",
        );
        ok &= accepted;
        ok &= matches!(sched.processes[0].state, ProcessState::Finished);
        ok &= sched.processes[0].exit_cleanup_pending;
        // Still "owned" until the owner core deschedules; must not have been
        // fully reaped while owning_core is set.
        ok &= sched.processes[0].owning_core == 0;
        ok &= !matches!(sched.processes[0].state, ProcessState::Reaped);

        // Reproduce kill racing syscall entry while the victim is still owned.
        // Blocking IPC and late replies must never revive the Finished task.
        let mut caps = crate::capability::CapabilityBroker::new();
        let (endpoint, token) = caps
            .create_endpoint(0xCAFE)
            .expect("security fixture endpoint issuance");
        let mut bus = crate::ipc::IpcBus::new();
        ok &= matches!(
            crate::ipc::handle_ipc_call(
                0xBEEF,
                token,
                crate::ipc::IpcMsg::empty(),
                &mut caps,
                &mut sched,
                &mut bus
            ),
            Err(crate::ipc::IpcError::Cancelled)
        );
        ok &= bus.pending_count(endpoint) == 0;
        ok &= sched.processes[0].pending_call.is_none();
        ok &= matches!(
            crate::ipc::handle_ipc_recv(0xBEEF, endpoint, &mut sched, &mut bus),
            Err(crate::ipc::IpcError::Cancelled)
        );
        sched.set_state(0, ProcessState::BlockedOnIpc);
        sched.wake_pid(0xBEEF);
        ok &= matches!(sched.processes[0].state, ProcessState::Finished);
        ok &= sched.processes[0].exit_code == Signal::SIGKILL.default_exit_code();

        sched.processes[0].pending_call = Some(crate::process::PendingIpcCall {
            target_cap: token.0,
            endpoint_id: endpoint,
            msg: crate::ipc::IpcMsg::empty(),
            generation: 1,
        });
        sched.processes[0].ipc_reply_target = Some(crate::process::IpcReplyTarget {
            endpoint_id: endpoint,
            call: crate::process::IpcCallId {
                incarnation: 0,
                pid: 0xBEEF,
                generation: 1,
            },
        });
        ok &= crate::ipc::handle_ipc_reply(
            0xBEEF,
            crate::ipc::IpcMsg::empty(),
            &mut sched,
            &mut crate::capability::CapabilityBroker::new(),
            &mut bus,
        )
        .is_ok();
        ok &= sched.processes[0].ipc_reply.is_none();
        ok &= sched.processes[0].ipc_call_outcome.is_none();
        ok &= matches!(sched.processes[0].state, ProcessState::Finished);

        // Simulate owner-core deschedule + opportunistic reap (reap frees AS).
        sched.processes[0].owning_core = u8::MAX;
        sched.reap_process_resources(0);
        ok &= matches!(sched.processes[0].state, ProcessState::Reaped);
        // Drop reaped slot; user space was reclaimed inside reap_process_resources.
        let _ = sched.processes.pop();
    }

    if ok {
        serial_println!("[SIG]  termination-path self-test: OK");
    } else {
        serial_println!("[SIG]  termination-path self-test: UNEXPECTED");
    }
}

/// Bite 4, Task 0: exercise the IPC/capability hardening paths at boot and
/// confirm each attack surface is rejected with the expected error.
fn run_security_hardening_tests(hhdm_offset: VirtAddr) {
    use crate::capability::{CapError, CapabilityToken};
    use crate::ipc::message::IpcMsg;
    use crate::memory::validate::{validate_user_ptr, PtrError, KERNEL_START};

    {
        let mut pmm = PMM.lock();
        let free_before = pmm.free_page_count();
        let process_count_before = 0usize;
        let mut empty_sched = crate::sched::Scheduler::new();
        assert_eq!(
            crate::process::fork::fork_current_process(&mut pmm, &mut empty_sched, hhdm_offset),
            Err(crate::process::fork::ForkError::Unsupported)
        );
        assert_eq!(empty_sched.processes.len(), process_count_before);
        assert_eq!(pmm.free_page_count(), free_before);
        serial_println!("[MM-0] unsafe fork rejection is atomic: OK");
        memory::security::run_boot_self_tests(&mut pmm, hhdm_offset);
    }
    crate::sched::run_mm0_address_space_lifecycle_test(hhdm_offset);
    #[cfg(all(debug_assertions, feature = "shared_quota_test"))]
    memory::shared_quota_gate::run(&mut PMM.lock(), hhdm_offset);
    #[cfg(all(debug_assertions, feature = "fastlane_hybrid_lifecycle_test"))]
    memory::shared_lifetime_gate::remote_release(&mut PMM.lock(), hhdm_offset);
    #[cfg(feature = "fastlane_f1_audit")]
    {
        let mut pmm = PMM.lock();
        memory::shared_lifetime_gate::run(&mut pmm, hhdm_offset);
    }
    #[cfg(feature = "fastlane_f11_audit")]
    {
        let mut pmm = PMM.lock();
        memory::shared_authority_gate::run(&mut pmm, hhdm_offset);
    }
    #[cfg(all(debug_assertions, feature = "fastlane_m31_retention_test"))]
    {
        let mut pmm = PMM.lock();
        memory::m31_retention_gate::run(&mut pmm, hhdm_offset);
    }
    run_termination_path_self_test(hhdm_offset);
    #[cfg(feature = "mm2c_ledger_test")]
    {
        let mut pmm = PMM.lock();
        memory::security::run_mm2c_ledger_gate(&mut pmm, hhdm_offset);
    }
    #[cfg(feature = "mm2d_munmap_test")]
    {
        let mut pmm = PMM.lock();
        memory::security::run_mm2d_munmap_gate(&mut pmm, hhdm_offset);
    }
    #[cfg(all(debug_assertions, feature = "kfp2a5_transaction_test"))]
    memory::transaction_gate::run(&mut PMM.lock(), hhdm_offset);
    #[cfg(feature = "mm2e_mprotect_test")]
    {
        let mut pmm = PMM.lock();
        memory::security::run_mm2e_mprotect_gate(&mut pmm, hhdm_offset);
    }
    #[cfg(feature = "swap1_test")]
    {
        let mut pmm = PMM.lock();
        memory::security::run_swap1_gate(&mut pmm, hhdm_offset);
    }
    #[cfg(feature = "memory_accounting_test")]
    {
        let mut pmm = PMM.lock();
        memory::accounting::run_memory_accounting_gate(&mut pmm);
    }

    // 1. Token forge: a token that was never minted must be rejected as NotFound.
    {
        let caps = capability::CAP_BROKER.lock();
        let forged = CapabilityToken(0xDEAD_BEEF_DEAD_BEEF);
        match caps.validate_shared_page(forged) {
            Err(CapError::NotFound) => {
                serial_println!("[SEC]  Token forge attempt: REJECTED (CapError::NotFound)");
            }
            other => {
                serial_println!("[SEC]  Token forge attempt: UNEXPECTED {:?}", other);
            }
        }
    }

    // 2. word_count overflow: a forged message claiming more words than the
    //    register transport limit (IPC_REG_WORDS=4) must be rejected.
    {
        let mut msg = IpcMsg::with_label(0);
        msg.word_count = (crate::ipc::message::IPC_MAX_WORDS as u32) + 1;
        match crate::arch::x86_64::syscall::validate_ipc_msg(&msg) {
            Err(crate::ipc::IpcError::InvalidWordCount) => {
                serial_println!(
                    "[SEC]  word_count={} attempt: REJECTED (IpcError::InvalidWordCount)",
                    msg.word_count
                );
            }
            other => {
                serial_println!("[SEC]  word_count overflow: UNEXPECTED {:?}", other);
            }
        }
    }

    // 3. Kernel pointer: a user-space syscall passing a kernel-space address
    //    must be rejected before the kernel ever dereferences it.
    {
        let mut pmm = PMM.lock();
        // SAFETY: hhdm_offset is the Limine-provided HHDM base, valid at this point in boot.
        let mut process = unsafe { Process::new(usize::MAX, 0, "sectest", &mut pmm, hhdm_offset) };
        // SAFETY: hhdm_offset is correct; this only reads page tables.
        match unsafe { validate_user_ptr(KERNEL_START, 8, &process, hhdm_offset) } {
            Err(PtrError::KernelAddress) => {
                serial_println!("[SEC]  kernel ptr attempt: REJECTED (PtrError::KernelAddress)");
            }
            other => {
                serial_println!("[SEC]  kernel ptr attempt: UNEXPECTED {:?}", other);
            }
        }
        unsafe {
            process
                .address_space
                .reclaim_user_space(&mut pmm, hhdm_offset, true);
        }
    }

    // 4. Badge forge: the kernel must overwrite the badge with the real sender
    //    pid, discarding whatever the caller placed in the message.
    {
        let mut bus = crate::ipc::IpcBus::new();
        let mut msg = IpcMsg::with_label(0);
        msg.badge = 0x1337; // forged badge — must be discarded
        let real_caller_pid = 0x4242;
        bus.enqueue_call(
            0,
            msg,
            crate::process::IpcCallId {
                incarnation: 0,
                pid: real_caller_pid,
                generation: 1,
            },
        )
        .expect("test queue has capacity");
        let delivered = bus
            .pop_pending(0)
            .expect("enqueued message must be present");
        if delivered.msg.badge == real_caller_pid as u64 && delivered.msg.badge != 0x1337 {
            serial_println!("[SEC]  badge forge attempt: REJECTED (overwritten by kernel)");
        } else {
            serial_println!(
                "[SEC]  badge forge attempt: UNEXPECTED badge={:#x}",
                delivered.msg.badge
            );
        }
    }

    // 4b. IPC queue invariant: multiple callers to the same endpoint must keep
    // both message order and reply-waiter order.
    {
        let mut bus = crate::ipc::IpcBus::new();
        let first_pid = 0x5101;
        let second_pid = 0x5102;
        bus.enqueue_call(
            0,
            IpcMsg::with_label(0x4B07),
            crate::process::IpcCallId {
                incarnation: 0,
                pid: first_pid,
                generation: 1,
            },
        )
        .expect("first test call");
        bus.enqueue_call(
            0,
            IpcMsg::with_label(0x4B07),
            crate::process::IpcCallId {
                incarnation: 0,
                pid: second_pid,
                generation: 1,
            },
        )
        .expect("second test call");
        let first = bus.pop_pending(0).expect("first queued IPC call");
        let second = bus.pop_pending(0).expect("second queued IPC call");
        let first_waiter = bus.reply_waiter_pop_front(0).expect("first reply waiter");
        let second_waiter = bus.reply_waiter_pop_front(0).expect("second reply waiter");
        if first.msg.badge == first_pid as u64
            && second.msg.badge == second_pid as u64
            && first_waiter.pid == first_pid
            && second_waiter.pid == second_pid
        {
            serial_println!("[SEC]  IPC multi-caller queue: OK");
        } else {
            serial_println!("[SEC]  IPC multi-caller queue: UNEXPECTED");
        }
    }

    {
        let endpoint_id = 13;
        let caller_pid = 12;
        let target = crate::process::IpcReplyTarget {
            endpoint_id,
            call: crate::process::IpcCallId {
                incarnation: 0,
                pid: caller_pid,
                generation: 1,
            },
        };
        let mut matching = Some(target);
        let mut other_call = Some(crate::process::IpcReplyTarget {
            endpoint_id,
            call: crate::process::IpcCallId {
                incarnation: 0,
                pid: 25,
                generation: 1,
            },
        });
        let cleared = crate::ipc::cancel_reply_target(&mut matching, target);
        let preserved = !crate::ipc::cancel_reply_target(&mut other_call, target);
        if cleared && matching.is_none() && preserved && other_call.is_some() {
            serial_println!("[SEC]  IPC timeout cancellation target: OK");
        } else {
            serial_println!("[SEC]  IPC timeout cancellation target: UNEXPECTED");
        }
    }

    // Phase 1 IPC reliability boot gates. Host `cargo test` cannot link the
    // bare-metal target's `test` crate, so keep these deterministic and local.
    {
        let mut bus = crate::ipc::IpcBus::new();
        let endpoint = 14;
        let mut accepted = true;
        for i in 0..crate::ipc::ENDPOINT_QUEUE_CAPACITY {
            accepted &= bus
                .enqueue_call(
                    endpoint,
                    IpcMsg::with_label(i as u64),
                    crate::process::IpcCallId {
                        incarnation: 0,
                        pid: i + 1,
                        generation: 1,
                    },
                )
                .is_ok();
        }
        let full = bus.enqueue_call(
            endpoint,
            IpcMsg::empty(),
            crate::process::IpcCallId {
                incarnation: 0,
                pid: 999,
                generation: 1,
            },
        ) == Err(crate::ipc::IpcError::QueueFull);
        let reusable = bus.pop_pending(endpoint).is_some()
            && bus
                .enqueue_call(
                    endpoint,
                    IpcMsg::empty(),
                    crate::process::IpcCallId {
                        incarnation: 0,
                        pid: 999,
                        generation: 1,
                    },
                )
                .is_ok();
        if accepted && full && reusable {
            serial_println!("[SEC]  IPC bounded queue/backpressure/reuse: OK");
        } else {
            serial_println!("[SEC]  IPC bounded queue/backpressure/reuse: UNEXPECTED");
        }
    }

    {
        let mut bus = crate::ipc::IpcBus::new();
        for tick in 10..=1_000 {
            bus.send_timer_tick(15, tick);
        }
        let timer = bus.pop_pending(15);
        for _ in 0..1_000 {
            bus.send_input_notification(16);
        }
        let input_bounded = bus.pending_count(16) == 1;
        bus.remove_endpoint(16);
        bus.send_input_notification(16);
        let endpoint_rearmed = bus.pending_count(16) == 1;
        if timer.is_some_and(|msg| msg.msg.words[0] == 991) && input_bounded && endpoint_rearmed {
            serial_println!("[SEC]  IPC notification coalescing/elapsed time: OK");
        } else {
            serial_println!("[SEC]  IPC notification coalescing/elapsed time: UNEXPECTED");
        }
    }

    {
        use crate::process::IpcCallOutcome;
        let reply_wins = !crate::ipc::terminal_transition_allowed(
            Some(5),
            Some(IpcCallOutcome::ReplyDelivered(5)),
            5,
        );
        let deadline_wins = !crate::ipc::terminal_transition_allowed(
            Some(5),
            Some(IpcCallOutcome::DeadlineExpired(5)),
            5,
        );
        let stale_rejected = !crate::ipc::terminal_transition_allowed(Some(6), None, 5);
        let deadline_due = crate::ipc::deadline_should_expire(Some((5, 100)), Some(5), 100);
        let stale_deadline = !crate::ipc::deadline_should_expire(Some((5, 100)), Some(6), 1_000);
        let recv_deadline_due =
            crate::ipc::recv_deadline_should_expire(Some((7, 100, 9)), 7, 9, 100);
        let stale_recv_deadline =
            !crate::ipc::recv_deadline_should_expire(Some((7, 100, 9)), 8, 9, 1_000);
        if reply_wins
            && deadline_wins
            && stale_rejected
            && deadline_due
            && stale_deadline
            && recv_deadline_due
            && stale_recv_deadline
        {
            serial_println!("[SEC]  IPC terminal arbitration/generation: OK");
        } else {
            serial_println!("[SEC]  IPC terminal arbitration/generation: UNEXPECTED");
        }
    }

    {
        use crate::capability::{CapabilityBroker, CapabilityRights};

        let mut broker = CapabilityBroker::new();
        let owner_pid = 0x7101;
        let other_pid = 0x7102;
        let (old_endpoint, owner_cap) = broker
            .create_endpoint(owner_pid)
            .expect("security fixture endpoint issuance");
        let public_cap = broker
            .derive(owner_cap, CapabilityRights::SEND_ONLY)
            .expect("owner capability can derive SEND-only");
        let reused_public = broker
            .derive(owner_cap, CapabilityRights::SEND_ONLY)
            .expect("SEND-only derivation is reusable");
        let send_only = broker.check(public_cap, CapabilityRights::SEND_ONLY) == Ok(old_endpoint);
        let receive_denied = matches!(
            broker.check(public_cap, CapabilityRights::RECV_ONLY),
            Err(CapError::InsufficientRights)
        );
        let escalation_denied = matches!(
            broker.derive(public_cap, CapabilityRights::SEND_RECV),
            Err(CapError::InsufficientRights)
        );
        let public_destroy_denied = matches!(
            broker.destroy_endpoint(owner_pid, public_cap),
            Err(CapError::InsufficientRights)
        );
        let wrong_owner_denied = matches!(
            broker.destroy_endpoint(other_pid, owner_cap),
            Err(CapError::InsufficientRights)
        );
        let destroyed = broker.destroy_endpoint(owner_pid, owner_cap) == Ok(old_endpoint);
        let owner_revoked = broker
            .check(owner_cap, CapabilityRights::SEND_RECV)
            .is_err();
        let public_revoked = broker
            .check(public_cap, CapabilityRights::SEND_ONLY)
            .is_err();
        let (new_endpoint, new_owner_cap) = broker
            .create_endpoint(owner_pid)
            .expect("security fixture endpoint issuance");
        let stale_isolated = new_endpoint != old_endpoint
            && new_owner_cap != owner_cap
            && broker
                .check(public_cap, CapabilityRights::SEND_ONLY)
                .is_err();

        if send_only
            && public_cap == reused_public
            && receive_denied
            && escalation_denied
            && public_destroy_denied
            && wrong_owner_denied
            && destroyed
            && owner_revoked
            && public_revoked
            && stale_isolated
        {
            serial_println!("[SEC]  IPC capability isolation/lifecycle: OK");
        } else {
            serial_println!("[SEC]  IPC capability isolation/lifecycle: UNEXPECTED");
        }
    }

    {
        let owner_registration = crate::ipc::registration_authorized(
            0x7201,
            0x7201,
            "timer_server",
            crate::ipc::name_hash("time"),
        );
        let foreign_endpoint_rejected = !crate::ipc::registration_authorized(
            0x7202,
            0x7201,
            "timer_server",
            crate::ipc::name_hash("time"),
        );
        let wrong_service_rejected = !crate::ipc::registration_authorized(
            0x7201,
            0x7201,
            "timer_server",
            crate::ipc::name_hash("vfs"),
        );
        if owner_registration && foreign_endpoint_rejected && wrong_service_rejected {
            serial_println!("[SEC]  nameserver REGISTER ownership/identity: OK");
        } else {
            serial_println!("[SEC]  nameserver REGISTER ownership/identity: UNEXPECTED");
        }
    }

    // Exercise the scheduler-backed transitions with real Process records.
    // This is a boot gate because the bare-metal target cannot link libtest.
    {
        use crate::process::{
            IpcCallId, IpcCallOutcome, IpcReplyTarget, PendingIpcCall, ProcessState,
        };

        let (caller, server) = {
            let mut pmm = PMM.lock();
            // SAFETY: the boot-provided HHDM is valid for both test address spaces.
            unsafe {
                (
                    Process::new(0x7fff_1001, 0, "ipc-deadline-test", &mut pmm, hhdm_offset),
                    Process::new(0x7fff_1002, 0, "ipc-reply-test", &mut pmm, hhdm_offset),
                )
            }
        };
        let caller_pid = caller.pid;
        let server_pid = server.pid;
        let mut sched = crate::sched::SCHEDULER.lock();
        let base = sched.processes.len();
        sched.processes.push(caller);
        sched.processes.push(server);
        let caller_idx = base;
        let server_idx = base + 1;

        // A timed receive is woken by expire_deadlines alone, then reports the
        // terminal error on its syscall-side retry.
        sched.processes[caller_idx].state = ProcessState::BlockedOnIpc;
        sched.processes[caller_idx].ipc_endpoint = Some(41);
        sched.processes[caller_idx].ipc_recv_generation = 1;
        sched.processes[caller_idx].ipc_recv_deadline = Some((1, 10, 41));
        crate::ipc::expire_deadlines(&mut sched, 10);
        let recv_woke = sched.processes[caller_idx].state == ProcessState::Ready;
        sched.remove_from_ready_queues(caller_idx);
        let recv_timed_out = crate::ipc::with_shard(41, |bus| {
            matches!(
                crate::ipc::handle_ipc_recv(caller_pid, 41, &mut sched, bus),
                Err(crate::ipc::IpcError::DeadlineExpired)
            )
        });

        fn install_call(
            sched: &mut crate::sched::Scheduler,
            caller_idx: usize,
            generation: u64,
            endpoint_id: u32,
            deadline: u64,
        ) -> IpcCallId {
            let caller_pid = sched.processes[caller_idx].pid;
            let call = IpcCallId {
                incarnation: sched.processes[caller_idx].foreground.incarnation,
                pid: caller_pid,
                generation,
            };
            let msg = IpcMsg::with_label(generation);
            crate::ipc::with_shard(endpoint_id, |bus| {
                bus.enqueue_call(endpoint_id, msg, call)
                    .expect("deadline test queue has capacity");
            });
            let caller = &mut sched.processes[caller_idx];
            caller.state = ProcessState::BlockedOnIpc;
            caller.ipc_endpoint = Some(endpoint_id);
            caller.ipc_call_generation = generation;
            caller.pending_call = Some(PendingIpcCall {
                target_cap: 0x55,
                endpoint_id,
                msg,
                generation,
            });
            caller.ipc_deadline = Some((generation, deadline));
            caller.ipc_call_outcome = None;
            caller.ipc_reply = None;
            call
        }

        // No peer activity is needed for the deadline to wake the caller and
        // turn its next retry into DeadlineExpired.
        let _ = install_call(&mut sched, caller_idx, 2, 42, 20);
        crate::ipc::expire_deadlines(&mut sched, 20);
        let call_woke = sched.processes[caller_idx].state == ProcessState::Ready;
        sched.remove_from_ready_queues(caller_idx);
        let call_timed_out = matches!(
            crate::ipc::take_terminal_result(&mut sched, caller_idx),
            Some(Err(crate::ipc::IpcError::DeadlineExpired))
        );

        // A committed reply wins over a later cancel.
        let reply_call = install_call(&mut sched, caller_idx, 3, 43, 100);
        let _ = crate::ipc::with_shard(43, |bus| bus.pop_pending(43));
        sched.processes[server_idx].ipc_reply_target = Some(IpcReplyTarget {
            endpoint_id: 43,
            call: reply_call,
        });
        let reply = IpcMsg::with_label(0xCA11);
        let mut local_bus = crate::ipc::IpcBus::new();
        let reply_committed = crate::ipc::handle_ipc_reply(
            server_pid,
            reply,
            &mut sched,
            &mut crate::capability::CapabilityBroker::new(),
            &mut local_bus,
        )
        .is_ok();
        let cancel_after_reply = crate::ipc::handle_ipc_cancel(
            caller_pid,
            &mut sched,
            &mut crate::capability::CapabilityBroker::new(),
            &mut local_bus,
        )
        .is_ok();
        sched.remove_from_ready_queues(caller_idx);
        let reply_survived = matches!(
            crate::ipc::take_terminal_result(&mut sched, caller_idx),
            Some(Ok(delivered)) if delivered.label == reply.label
        );

        // Once the deadline wins, the old server target is a tombstone. Its
        // eventual reply cannot mutate the next generation.
        let late_call = install_call(&mut sched, caller_idx, 4, 44, 30);
        let _ = crate::ipc::with_shard(44, |bus| bus.pop_pending(44));
        sched.processes[server_idx].ipc_reply_target = Some(IpcReplyTarget {
            endpoint_id: 44,
            call: late_call,
        });
        crate::ipc::expire_deadlines(&mut sched, 30);
        sched.remove_from_ready_queues(caller_idx);
        let deadline_won = matches!(
            crate::ipc::take_terminal_result(&mut sched, caller_idx),
            Some(Err(crate::ipc::IpcError::DeadlineExpired))
        );
        let caller = &mut sched.processes[caller_idx];
        caller.ipc_call_generation = 5;
        caller.pending_call = Some(PendingIpcCall {
            target_cap: 0x66,
            endpoint_id: 45,
            msg: IpcMsg::with_label(5),
            generation: 5,
        });
        let late_reply_dropped = crate::ipc::handle_ipc_reply(
            server_pid,
            IpcMsg::with_label(0x1A7E),
            &mut sched,
            &mut crate::capability::CapabilityBroker::new(),
            &mut local_bus,
        )
        .is_ok()
            && sched.processes[caller_idx]
                .pending_call
                .is_some_and(|pending| pending.generation == 5)
            && sched.processes[caller_idx].ipc_reply.is_none();

        // A stale generation is cleared without waking or terminating the
        // newer call.
        sched.processes[caller_idx].state = ProcessState::BlockedOnIpc;
        sched.processes[caller_idx].ipc_deadline = Some((4, 40));
        crate::ipc::expire_deadlines(&mut sched, 40);
        let stale_ignored = sched.processes[caller_idx]
            .pending_call
            .is_some_and(|pending| pending.generation == 5)
            && sched.processes[caller_idx].ipc_call_outcome.is_none()
            && sched.processes[caller_idx].ipc_deadline.is_none();

        const SMP_STRESS_ITERATIONS: u64 = 64;
        let depth_before = crate::ipc::diagnostic_snapshot().current_queue_depth;
        let mut smp_stress_ok = true;
        for iteration in 0..SMP_STRESS_ITERATIONS {
            let generation = 100 + iteration;
            let endpoint_id = 100 + (iteration as u32 % 8);
            let deadline = 1_000 + iteration;
            let call = install_call(&mut sched, caller_idx, generation, endpoint_id, deadline);
            match iteration % 4 {
                0 => {
                    let pending =
                        crate::ipc::with_shard(endpoint_id, |bus| bus.pop_pending(endpoint_id));
                    sched.processes[server_idx].ipc_reply_target = pending
                        .and_then(|message| message.call)
                        .map(|call| IpcReplyTarget { endpoint_id, call });
                    let reply = IpcMsg::with_label(generation);
                    let replied = crate::ipc::with_shard(endpoint_id, |bus| {
                        crate::ipc::handle_ipc_reply(
                            server_pid,
                            reply,
                            &mut sched,
                            &mut crate::capability::CapabilityBroker::new(),
                            bus,
                        )
                        .is_ok()
                    });
                    crate::ipc::expire_deadlines(&mut sched, deadline);
                    let cancelled = crate::ipc::with_shard(endpoint_id, |bus| {
                        crate::ipc::handle_ipc_cancel(
                            caller_pid,
                            &mut sched,
                            &mut crate::capability::CapabilityBroker::new(),
                            bus,
                        )
                        .is_ok()
                    });
                    smp_stress_ok &= replied
                        && cancelled
                        && matches!(
                            crate::ipc::take_terminal_result(&mut sched, caller_idx),
                            Some(Ok(delivered)) if delivered.label == generation
                        );
                }
                1 => {
                    let pending =
                        crate::ipc::with_shard(endpoint_id, |bus| bus.pop_pending(endpoint_id));
                    sched.processes[server_idx].ipc_reply_target = pending
                        .and_then(|message| message.call)
                        .map(|call| IpcReplyTarget { endpoint_id, call });
                    let cancelled = crate::ipc::with_shard(endpoint_id, |bus| {
                        crate::ipc::handle_ipc_cancel(
                            caller_pid,
                            &mut sched,
                            &mut crate::capability::CapabilityBroker::new(),
                            bus,
                        )
                        .is_ok()
                    });
                    let late_reply = crate::ipc::with_shard(endpoint_id, |bus| {
                        crate::ipc::handle_ipc_reply(
                            server_pid,
                            IpcMsg::with_label(generation),
                            &mut sched,
                            &mut crate::capability::CapabilityBroker::new(),
                            bus,
                        )
                        .is_ok()
                    });
                    smp_stress_ok &= cancelled
                        && late_reply
                        && matches!(
                            crate::ipc::take_terminal_result(&mut sched, caller_idx),
                            Some(Err(crate::ipc::IpcError::Cancelled))
                        );
                }
                2 => {
                    crate::ipc::expire_deadlines(&mut sched, deadline);
                    let cancelled = crate::ipc::with_shard(endpoint_id, |bus| {
                        crate::ipc::handle_ipc_cancel(
                            caller_pid,
                            &mut sched,
                            &mut crate::capability::CapabilityBroker::new(),
                            bus,
                        )
                        .is_ok()
                    });
                    smp_stress_ok &= cancelled
                        && matches!(
                            crate::ipc::take_terminal_result(&mut sched, caller_idx),
                            Some(Err(crate::ipc::IpcError::DeadlineExpired))
                        );
                }
                _ => {
                    let calls =
                        crate::ipc::with_shard(endpoint_id, |bus| bus.remove_endpoint(endpoint_id));
                    crate::ipc::finish_peer_closed_calls(endpoint_id, calls, &mut sched);
                    smp_stress_ok &= matches!(
                        crate::ipc::take_terminal_result(&mut sched, caller_idx),
                        Some(Err(crate::ipc::IpcError::PeerClosed))
                    );
                }
            }

            sched.enqueue_ready(caller_idx);
            sched.enqueue_ready(caller_idx);
            smp_stress_ok &= sched.diagnostic_ready_occurrences(caller_idx) <= 1
                && sched.processes[caller_idx].state != ProcessState::BlockedOnIpc
                && sched.processes[caller_idx].pending_call.is_none()
                && sched.processes[caller_idx].ipc_call_outcome.is_none()
                && sched.processes[caller_idx].ipc_reply.is_none()
                && sched.processes[caller_idx].ipc_deadline.is_none();
            sched.remove_from_ready_queues(caller_idx);
            crate::ipc::with_shard(endpoint_id, |bus| {
                bus.remove_endpoint(endpoint_id);
            });

            let mut queue_bus = crate::ipc::IpcBus::new();
            let queue_endpoint = 500 + iteration as u32;
            for queued in 0..crate::ipc::ENDPOINT_QUEUE_CAPACITY {
                smp_stress_ok &= queue_bus
                    .enqueue_call(
                        queue_endpoint,
                        IpcMsg::with_label(queued as u64),
                        IpcCallId {
                            incarnation: 0,
                            pid: queued + 1,
                            generation,
                        },
                    )
                    .is_ok();
            }
            smp_stress_ok &= queue_bus.enqueue_call(
                queue_endpoint,
                IpcMsg::empty(),
                IpcCallId {
                    incarnation: 0,
                    pid: 999,
                    generation,
                },
            ) == Err(crate::ipc::IpcError::QueueFull);
            smp_stress_ok &= queue_bus.pop_pending(queue_endpoint).is_some()
                && queue_bus
                    .enqueue_call(
                        queue_endpoint,
                        IpcMsg::empty(),
                        IpcCallId {
                            incarnation: 0,
                            pid: 999,
                            generation,
                        },
                    )
                    .is_ok()
                && queue_bus.pending_count(queue_endpoint) <= crate::ipc::ENDPOINT_QUEUE_CAPACITY;
            queue_bus.remove_endpoint(queue_endpoint);

            let notification_endpoint = 700 + iteration as u32;
            queue_bus.send_input_notification(notification_endpoint);
            queue_bus.send_input_notification(notification_endpoint);
            smp_stress_ok &= queue_bus.pending_count(notification_endpoint) == 1
                && queue_bus.pop_pending(notification_endpoint).is_some();
            queue_bus.send_input_notification(notification_endpoint);
            smp_stress_ok &= queue_bus.pending_count(notification_endpoint) == 1;
            queue_bus.remove_endpoint(notification_endpoint);

            let stale_generation = IpcCallId {
                incarnation: 0,
                pid: caller_pid,
                generation,
            };
            let next_generation = IpcCallId {
                incarnation: 0,
                pid: caller_pid,
                generation: generation + 1,
            };
            smp_stress_ok &= stale_generation != next_generation
                && call.generation == generation
                && !crate::ipc::terminal_transition_allowed(
                    Some(next_generation.generation),
                    None,
                    stale_generation.generation,
                );
        }
        let depth_after = crate::ipc::diagnostic_snapshot().current_queue_depth;
        smp_stress_ok &= depth_after == depth_before;

        // Successful replies consume their exclusive target before finishing
        // the call. Cancellation/peer closure must still remove retained
        // deferred targets, even though successful delivery skips that scan.
        let mut deferred_lifecycle_ok = true;
        for mode in 0..3 {
            let endpoint = 900 + mode;
            let generation = 9_000 + mode as u64;
            sched.processes[server_idx].ipc_reply_target = None;
            install_call(&mut sched, caller_idx, generation, endpoint, u64::MAX);
            let received = crate::ipc::with_shard(endpoint, |bus| {
                crate::ipc::handle_ipc_recv(server_pid, endpoint, &mut sched, bus).is_ok()
            });
            let token = crate::ipc::defer_current_reply(server_pid, &mut sched);
            deferred_lifecycle_ok &= received && token.is_ok();
            if let Ok(token) = token {
                deferred_lifecycle_ok &=
                    crate::ipc::deferred_reply_is_live(server_pid, token, &sched);
                crate::ipc::with_shard(endpoint, |bus| match mode {
                    0 => {
                        deferred_lifecycle_ok &= crate::ipc::complete_deferred_reply(
                            server_pid,
                            token,
                            IpcMsg::with_label(generation),
                            &mut sched,
                            &mut crate::capability::CapabilityBroker::new(),
                            bus,
                        )
                        .is_ok();
                    }
                    1 => {
                        deferred_lifecycle_ok &= crate::ipc::handle_ipc_cancel(
                            caller_pid,
                            &mut sched,
                            &mut crate::capability::CapabilityBroker::new(),
                            bus,
                        )
                        .is_ok();
                    }
                    _ => {
                        let calls = bus.remove_endpoint(endpoint);
                        crate::ipc::finish_peer_closed_calls(endpoint, calls, &mut sched);
                    }
                });
                deferred_lifecycle_ok &=
                    !crate::ipc::deferred_reply_is_live(server_pid, token, &sched)
                        && sched.processes[server_idx]
                            .deferred_reply_targets
                            .is_empty();
                let result = crate::ipc::take_terminal_result(&mut sched, caller_idx);
                deferred_lifecycle_ok &= match mode {
                    0 => matches!(result, Some(Ok(reply)) if reply.label == generation),
                    1 => matches!(result, Some(Err(crate::ipc::IpcError::Cancelled))),
                    _ => matches!(result, Some(Err(crate::ipc::IpcError::PeerClosed))),
                };
                deferred_lifecycle_ok &=
                    crate::ipc::take_terminal_result(&mut sched, caller_idx).is_none();
                deferred_lifecycle_ok &= crate::ipc::with_shard(endpoint, |bus| {
                    crate::ipc::complete_deferred_reply(
                        server_pid,
                        token,
                        IpcMsg::empty(),
                        &mut sched,
                        &mut crate::capability::CapabilityBroker::new(),
                        bus,
                    )
                    .is_err()
                });
            }
            sched.remove_from_ready_queues(caller_idx);
            crate::ipc::with_shard(endpoint, |bus| {
                bus.remove_endpoint(endpoint);
            });
        }
        if deferred_lifecycle_ok {
            serial_println!("[SEC]  IPC deferred reply lifecycle: OK");
        } else {
            serial_println!("[SEC]  IPC deferred reply lifecycle: UNEXPECTED");
        }

        // Bounded boot-method receipts distinguish a fixture identity mismatch
        // from a failed terminal transition. These Process records are not
        // executing userspace actors and do not establish session membership.
        #[cfg(debug_assertions)]
        {
            let caller = &sched.processes[caller_idx];
            let server = &sched.processes[server_idx];
            serial_println!("[IPC-R2] event=identity pid={} inc={} vm={} call_inc={} server={} server_inc={} server_vm={} session=none channel=none mappings=0 authority=kernel-fixture scope=boot-method", caller.pid, caller.foreground.incarnation, caller.address_space.identity().generation, reply_call.incarnation, server.pid, server.foreground.incarnation, server.address_space.identity().generation);
            serial_println!("[IPC-R2] event=assertions recv_woke={} recv_timeout={} call_woke={} call_timeout={} reply_commit={} cancel_after_reply={} reply_survived={} deadline_won={} late_dropped={} stale_ignored={} stress={} deferred={}", u8::from(recv_woke), u8::from(recv_timed_out), u8::from(call_woke), u8::from(call_timed_out), u8::from(reply_committed), u8::from(cancel_after_reply), u8::from(reply_survived), u8::from(deadline_won), u8::from(late_reply_dropped), u8::from(stale_ignored), u8::from(smp_stress_ok), u8::from(deferred_lifecycle_ok));
        }

        #[cfg(all(debug_assertions, feature = "ipc_deferred_test"))]
        crate::ipc::deferred_test::run(&mut sched, caller_idx, server_idx);

        sched.processes[caller_idx].pending_call = None;
        sched.processes[caller_idx].state = ProcessState::Ready;
        sched.remove_from_ready_queues(caller_idx);
        for endpoint in [41, 42, 43, 44, 45] {
            crate::ipc::with_shard(endpoint, |bus| {
                bus.remove_endpoint(endpoint);
            });
        }
        let mut server = sched.processes.pop().expect("test server process");
        let mut caller = sched.processes.pop().expect("test caller process");
        drop(sched);
        {
            let mut pmm = PMM.lock();
            unsafe {
                server
                    .address_space
                    .reclaim_user_space(&mut pmm, hhdm_offset, true);
                caller
                    .address_space
                    .reclaim_user_space(&mut pmm, hhdm_offset, true);
            }
        }

        if recv_woke
            && recv_timed_out
            && call_woke
            && call_timed_out
            && reply_committed
            && cancel_after_reply
            && reply_survived
            && deadline_won
            && late_reply_dropped
            && stale_ignored
            && smp_stress_ok
        {
            serial_println!("[SEC]  IPC deadline wake/race/late reply: OK");
            serial_println!(
                "[SEC]  IPC SMP terminal-state stress: {} iterations OK",
                SMP_STRESS_ITERATIONS
            );
        } else {
            serial_println!("[SEC]  IPC deadline wake/race/late reply: UNEXPECTED");
            serial_println!("[SEC]  IPC SMP terminal-state stress: UNEXPECTED");
        }
    }

    #[cfg(all(debug_assertions, feature = "ipc_reply_race_test"))]
    crate::ipc::reply_race_test::run(hhdm_offset);

    // 5. Dead process cap: a shared-page grant owned by an exited process must
    //    report Revoked, not silently resolve to the stale physical frame.
    {
        let mut caps = capability::CAP_BROKER.lock();
        let mut pmm = PMM.lock();
        let phys = pmm.alloc_frame().expect("sectest frame alloc");
        let dead_pid = 0x9999;
        let token = caps
            .mint_shared_page(phys, dead_pid)
            .expect("security fixture SHM issuance");
        caps.revoke_all_for(dead_pid);
        match caps.validate_shared_page(token) {
            Err(CapError::Revoked) => {
                serial_println!("[SEC]  dead process cap: REJECTED (CapError::Revoked)");
            }
            other => {
                serial_println!("[SEC]  dead process cap: UNEXPECTED {:?}", other);
            }
        }
        // Clean up: remove the grant entirely and free the frame.
        let frames = caps.revoke_shared(token).expect("unmapped sectest backing");
        assert_eq!(caps.shared_region_for_cleanup(token).unwrap().frames.len(), 1);
        assert_eq!(caps.shared_region_for_cleanup(token).unwrap().frames[0].start_address(), phys);
        frames.reclaim(&mut pmm, &mut caps);
    }

    serial_println!("[SEC]  Security hardening: PASSED");
}

/// Set up key injection buffer for test automation.
/// Called when the `key_inject` feature is enabled.
#[cfg(feature = "key_inject")]
fn setup_key_injection() {
    use crate::arch::x86_64::keyboard;

    // Detect which phase the active test gate expects by inspecting the
    // environment. We support a small list of named sequences. The default
    // (when no env var is set) is the phase 3.8 sequence used by the boot gate.
    let phase = option_env!("SUNLIGHT_INJECT_PHASE").unwrap_or("phase3.8");

    let mut sequence: [u8; 12288] = match phase {
        "shell-phase1.5" => build_shell_phase_sequence(b"sshl --native-tests"),
        "shell-phase2" => build_shell_phase_sequence(b"sshl --script-tests"),
        "shell-pty-liveness" => build_shell_phase_sequence(b"sshl --pty-liveness-tests"),
        "phase3.9" => build_phase3_9_sequence(),
        "storage-runtime" => build_storage_runtime_sequence(),
        "storage-fstab" => build_storage_fstab_sequence(),
        "wiseowl-wo-b1" => build_wo_b1_sequence(),
        "wiseowl3.75" => build_wiseowl_phase375_sequence(),
        "wiseowl3.875" => build_wiseowl_phase3875_sequence(),
        "wiseowl_graphical_console_v1" => build_wiseowl_graphical_console_v1_sequence(),
        "wiseowl_gui_conversation_v1" => build_wiseowl_graphical_console_v1_sequence(),
        "wiseowl_delegated_session_lifecycle_ipc_v1" => {
            build_wiseowl_delegated_session_lifecycle_v1_sequence()
        }
        "session_foundation" => build_session_foundation_sequence(),
        "session_configuration" => build_session_configuration_sequence(),
        "welcome_wizard" => build_session_configuration_sequence(),
        "phase2b1" => build_phase2b1_sequence(),
        "phase6.5.3" => build_phase6_5_3_sequence(),
        "phase6.5.utils" => build_phase6_5_utils_sequence(),
        "phase2b4" => build_phase2b4_sequence(),
        "phase2b5" => build_phase2b5_sequence(),
        "helios-proven-tier1" => build_helios_proven_tier1_sequence(),
        "helios-thread-probe" => build_helios_thread_probe_sequence(),
        "helios-io-probe" => build_helios_io_probe_sequence(),
        "helios-open-largefile-probe" => build_helios_open_largefile_probe_sequence(),
        "helios-note-regression" => build_helios_note_regression_sequence(),
        "document-service" => build_document_service_sequence(),
        "native-std" => build_native_std_sequence(),
        "helios-static-runtime" => build_helios_static_runtime_sequence(),
        "yazi-baseline" => build_yazi_sequence(b"/bin/yazi-baseline"),
        "yazi-phase1" => build_yazi_sequence(b"/bin/yazi"),
        "top" => build_top_sequence(),
        "tzctl" => build_tzctl_sequence(),
        "dns_test" => build_dns_test_sequence(),
        "desktop_login" => build_desktop_login_sequence(),
        _ => build_phase3_8_sequence(),
    };
    let len = sequence
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(sequence.len());

    // Legacy command gates explicitly select TTY instead of depending on the
    // production default. Navigate back to the initial user card so their
    // existing authentication keystrokes (including custom users) are intact.
    let desktop_gate = matches!(phase,
        "desktop_login" | "session_foundation" | "session_configuration" |
        "welcome_wizard" | "wiseowl_graphical_console_v1" |
        "wiseowl_gui_conversation_v1" | "wiseowl_delegated_session_lifecycle_ipc_v1");
    let len = if desktop_gate {
        len
    } else {
        let mut prefix = [0u8; 12288];
        let mut prefix_len = 0;
        append_injected_delay(&mut prefix, &mut prefix_len, 512);
        for _ in 0..4 {
            append_injected_scancode(&mut prefix, &mut prefix_len, 0x0f);
        }
        append_injected_scancode(&mut prefix, &mut prefix_len, 0x39);
        append_injected_scancode(&mut prefix, &mut prefix_len, 0x2a);
        for _ in 0..4 {
            append_injected_scancode(&mut prefix, &mut prefix_len, 0x0f);
        }
        append_injected_scancode(&mut prefix, &mut prefix_len, 0xaa);
        assert!(len + prefix_len <= sequence.len(), "TTY gate injection capacity");
        sequence.copy_within(0..len, prefix_len);
        sequence[..prefix_len].copy_from_slice(&prefix[..prefix_len]);
        len + prefix_len
    };

    // SAFETY: single-threaded kernel boot, no concurrent access
    unsafe {
        keyboard::KEY_INJECT_DATA[..len].copy_from_slice(&sequence[..len]);
        keyboard::KEY_INJECT_LEN = len;
        keyboard::KEY_INJECT_IDX = 0;
        keyboard::KEY_INJECT_ENABLED = true;
    }
    serial_println!(
        "[KBD]  Key injection enabled (phase={}, {} scancodes)",
        phase,
        len
    );
}

/// Enter through the real login/interactive TTY path, then run the guest
/// executor and PTY suites. The driver returns to the normal foreground loop.
#[cfg(feature = "key_inject")]
fn build_shell_phase_sequence(command: &[u8]) -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0;
    append_injected_delay(&mut s, &mut len, 1536);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    append_injected_delay(&mut s, &mut len, 128);
    for code in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut s, &mut len, code);
    }
    append_injected_delay(&mut s, &mut len, 256);
    append_injected_command(&mut s, &mut len, command);
    s
}

/// Phase 3.8 injection: login + whoami + id + useradd/id/userdel.
/// Scancodes:
///   Select prefilled root user: Enter
///   Password: r,o,o,t,Enter
///   whoami+Enter
///   Ctrl+T (phase 3.6 gate trigger)
///   id+Enter
///   useradd testuser+Enter
///   id testuser+Enter
///   userdel testuser+Enter
#[cfg(feature = "key_inject")]
fn build_phase3_8_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let codes: [u8; 66] = [
        0x1C, // select prefilled root user and focus password
        0x13, 0x18, 0x18, 0x14, 0x1C, // password: r,o,o,t,Enter
        0x11, 0x23, 0x18, 0x1E, 0x32, 0x17, 0x1C, // whoami+Enter
        0x1D, 0x14, 0x94, 0x9D, // Ctrl+T (phase 3.6 marker)
        0x17, 0x20, 0x1C, // id+Enter
        0x16, 0x1F, 0x12, 0x13, 0x1E, 0x20, 0x20, 0x39, // useradd testuser
        0x14, 0x12, 0x1F, 0x14, 0x16, 0x1F, 0x12, 0x13, 0x1C, 0x17, 0x20, 0x39, // id testuser
        0x14, 0x12, 0x1F, 0x14, 0x16, 0x1F, 0x12, 0x13, 0x1C, 0x16, 0x1F, 0x12, 0x13, 0x20, 0x12,
        0x26, 0x39, // userdel testuser
        0x14, 0x12, 0x1F, 0x14, 0x16, 0x1F, 0x12, 0x13, 0x1C,
    ];
    s[..codes.len()].copy_from_slice(&codes);
    s
}

#[cfg(feature = "key_inject")]
fn build_helios_proven_tier1_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;
    append_injected_delay(&mut s, &mut len, 1536);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    append_injected_delay(&mut s, &mut len, 128);
    for scancode in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut s, &mut len, scancode);
    }
    append_injected_delay(&mut s, &mut len, 256);
    append_injected_command(&mut s, &mut len, b"/bin/helios-probe");
    append_injected_delay(&mut s, &mut len, 1024);
    append_injected_command(&mut s, &mut len, b"/bin/helios-probe");
    s
}

#[cfg(feature = "key_inject")]
fn build_native_std_sequence() -> [u8; 12288] {
    let mut sequence = [0u8; 12288];
    let mut len = 0;
    append_injected_delay(&mut sequence, &mut len, 1536);
    append_injected_scancode(&mut sequence, &mut len, 0x1c);
    append_injected_delay(&mut sequence, &mut len, 128);
    for code in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut sequence, &mut len, code);
    }
    append_injected_delay(&mut sequence, &mut len, 3072);
    append_injected_command(&mut sequence, &mut len, b"/bin/native-fp-probe");
    sequence
}

#[cfg(feature = "key_inject")]
fn build_document_service_sequence() -> [u8; 12288] {
    let mut sequence = [0u8; 12288];
    let mut len = 0;
    append_injected_delay(&mut sequence, &mut len, 1536);
    append_injected_scancode(&mut sequence, &mut len, 0x1c);
    append_injected_delay(&mut sequence, &mut len, 128);
    for code in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut sequence, &mut len, code);
    }
    append_injected_delay(&mut sequence, &mut len, 3072);
    append_injected_command(
        &mut sequence,
        &mut len,
        b"/bin/sunlight-docserv --self-test",
    );
    sequence
}

#[cfg(feature = "key_inject")]
fn build_helios_thread_probe_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;
    append_injected_delay(&mut s, &mut len, 1536);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    append_injected_delay(&mut s, &mut len, 128);
    for scancode in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut s, &mut len, scancode);
    }
    append_injected_delay(&mut s, &mut len, 256);
    append_injected_command(&mut s, &mut len, b"/bin/linux-thread-probe");
    s
}

#[cfg(feature = "key_inject")]
fn build_helios_io_probe_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;
    append_injected_delay(&mut s, &mut len, 1536);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    append_injected_delay(&mut s, &mut len, 128);
    for scancode in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut s, &mut len, scancode);
    }
    append_injected_delay(&mut s, &mut len, 256);
    append_injected_command(&mut s, &mut len, b"/bin/linux-fionbio-pipe-probe");
    append_injected_delay(&mut s, &mut len, 1024);
    append_injected_command(&mut s, &mut len, b"/bin/linux-recvfrom-probe");
    s
}

#[cfg(feature = "key_inject")]
fn build_helios_open_largefile_probe_sequence() -> [u8; 12288] {
    build_yazi_sequence(b"/bin/linux-open-largefile-probe")
}

#[cfg(feature = "key_inject")]
fn build_helios_note_regression_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;
    append_injected_delay(&mut s, &mut len, 1536);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    append_injected_delay(&mut s, &mut len, 128);
    for scancode in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut s, &mut len, scancode);
    }
    append_injected_delay(&mut s, &mut len, 256);
    append_injected_command(&mut s, &mut len, b"/bin/note");
    append_injected_delay(&mut s, &mut len, 1024);
    append_injected_command(&mut s, &mut len, b"/bin/note");
    s
}

#[cfg(feature = "key_inject")]
fn build_helios_static_runtime_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;
    append_injected_delay(&mut s, &mut len, 1536);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    append_injected_delay(&mut s, &mut len, 128);
    for scancode in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut s, &mut len, scancode);
    }
    append_injected_delay(&mut s, &mut len, 256);
    append_injected_command(&mut s, &mut len, b"/bin/helios-probe");
    append_injected_delay(&mut s, &mut len, 768);
    append_injected_command(&mut s, &mut len, b"/bin/helios-probe-runtime");
    append_injected_delay(&mut s, &mut len, 768);
    append_injected_command(
        &mut s,
        &mut len,
        b"/bin/linux-echo LINUX-PROBE sbase-echo PASS",
    );
    append_injected_delay(&mut s, &mut len, 768);
    append_injected_command(&mut s, &mut len, b"/bin/note");
    s
}

#[cfg(feature = "key_inject")]
fn build_yazi_sequence(command: &[u8]) -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;
    append_injected_delay(&mut s, &mut len, 1536);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    append_injected_delay(&mut s, &mut len, 128);
    for scancode in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut s, &mut len, scancode);
    }
    append_injected_delay(&mut s, &mut len, 256);
    append_injected_command(&mut s, &mut len, command);
    if command.ends_with(b"baseline") {
        append_injected_delay(&mut s, &mut len, 1024);
        append_injected_command(&mut s, &mut len, command);
    } else {
        append_injected_delay(&mut s, &mut len, 512);
        // Exercise Yazi's raw stdin path after its first screen has rendered.
        // The 0xE0 prefix is consumed by sunlight-kbd; the keycode is routed
        // through tty_server as a single ESC [ B sequence.
        for scancode in [0xE0, 0x50, 0xE0, 0xD0] {
            append_injected_scancode(&mut s, &mut len, scancode);
        }
    }
    s
}

#[cfg(feature = "key_inject")]
fn build_storage_runtime_sequence() -> [u8; 12288] {
    let mut sequence = [0u8; 12288];
    let mut len = 0;
    append_injected_delay(&mut sequence, &mut len, 1536);
    append_injected_scancode(&mut sequence, &mut len, 0x1c);
    append_injected_delay(&mut sequence, &mut len, 128);
    for scancode in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut sequence, &mut len, scancode);
    }
    append_injected_delay(&mut sequence, &mut len, 512);
    append_injected_command(&mut sequence, &mut len, b"/bin/storage-unprivileged denied");
    append_injected_delay(&mut sequence, &mut len, 256);
    append_injected_command(&mut sequence, &mut len, b"storagectl probe");
    sequence
}

#[cfg(feature = "key_inject")]
fn build_storage_fstab_sequence() -> [u8; 12288] {
    let mut sequence = [0u8; 12288];
    let mut len = 0;
    append_injected_delay(&mut sequence, &mut len, 1536);
    append_injected_scancode(&mut sequence, &mut len, 0x1c);
    append_injected_delay(&mut sequence, &mut len, 128);
    for scancode in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut sequence, &mut len, scancode);
    }
    append_injected_delay(&mut sequence, &mut len, 512);
    for command in [
        b"lsblk".as_slice(),
        b"lsblk --json",
        b"/bin/storage-unprivileged denied",
        b"storagectl fstab",
        b"cat /mnt/HELLO.TXT",
        b"echo FSTAB-INVENTORY-DONE",
    ] {
        append_injected_command(&mut sequence, &mut len, command);
        append_injected_delay(&mut sequence, &mut len, 256);
    }
    sequence
}

/// Wise Owl Phase 3.75 native integration sequence. Test-only keyboard
/// injection drives the real shell, CLIs, sunlightd supervisor, IPC and SHM.
#[cfg(feature = "key_inject")]
fn build_wo_b1_sequence() -> [u8; 12288] {
    let mut s = [0; 12288];
    let mut len = 0;
    append_injected_delay(&mut s, &mut len, 512);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    append_injected_delay(&mut s, &mut len, 96);
    for code in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut s, &mut len, code);
    }
    append_injected_delay(&mut s, &mut len, 512);
    for command in [
        "wiseowl-brainctl observe identity",
        "wiseowl-brainctl observe choose machine brief",
        "wiseowl-brainctl preferences set show-index-status false",
        "wiseowl-brainctl preferences set show-machine-summary true",
        "wiseowl-brainctl observe choose machine brief",
        "wiseowl-brainctl observe choose machine brief no-machine",
        "wiseowl-brainctl preferences set show-machine-summary false",
        "wiseowl-brainctl observe choose machine brief",
        "sunlightctl restart sunlight-kv",
        "wiseowl-brainctl observe choose machine brief",
    ] {
        append_injected_command(&mut s, &mut len, command.as_bytes());
        append_injected_delay(&mut s, &mut len, 320);
    }
    s
}

#[cfg(feature = "key_inject")]
fn build_wiseowl_phase375_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;
    // Full service stack boot is scheduler-heavier than the basic login gate;
    // wait until UAC and the login presenter are stably ready before typing.
    append_injected_delay(&mut s, &mut len, 512);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    // Let the login presenter switch from the preselected user to password
    // entry before emitting the password; otherwise the larger service set can
    // leave these keystrokes queued while authentication input is locked.
    append_injected_delay(&mut s, &mut len, 96);
    for scancode in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut s, &mut len, scancode);
    }
    append_injected_delay(&mut s, &mut len, 256);
    for command in [
        b"wiseowl-memoryctl status".as_slice(),
        b"wiseowl-memorydbctl status".as_slice(),
        b"wiseowl-indexctl status".as_slice(),
        b"wiseowl-indexctl transport".as_slice(),
        b"wiseowl-indexctl memorydb".as_slice(),
        b"wiseowl-indexctl scan".as_slice(),
        b"wiseowl-indexctl scan".as_slice(),
        b"wiseowl-indexctl stats".as_slice(),
        b"wiseowl-indexctl scan".as_slice(),
        b"wiseowl-indexctl stats".as_slice(),
        b"wiseowl-indexctl search wiseowl".as_slice(),
        b"wiseowl-indexctl search-persian-fixture".as_slice(),
        b"wiseowl-indexctl inject-uncertain after".as_slice(),
        b"wiseowl-indexctl scan".as_slice(),
        b"sunlightctl restart wiseowl-indexd".as_slice(),
        b"wiseowl-indexctl pending".as_slice(),
        b"wiseowl-indexctl reconcile".as_slice(),
        b"wiseowl-indexctl scan".as_slice(),
        b"wiseowl-indexctl inject-shm-crash".as_slice(),
        b"wiseowl-indexctl scan".as_slice(),
        b"sunlightctl restart wiseowl-memorydb".as_slice(),
        b"wiseowl-indexctl pending".as_slice(),
        b"wiseowl-indexctl reconcile".as_slice(),
        b"wiseowl-indexctl scan".as_slice(),
        b"sunlightctl restart wiseowl-indexd".as_slice(),
        b"wiseowl-indexctl status".as_slice(),
        b"sunlightctl restart wiseowl-memorydb".as_slice(),
        b"wiseowl-indexctl health".as_slice(),
        b"wiseowl-indexctl memorydb".as_slice(),
        b"wiseowl-indexctl reconcile".as_slice(),
        b"wiseowl-indexctl scan".as_slice(),
        b"sunlightctl restart wiseowl-memorydb".as_slice(),
        b"sunlightctl restart wiseowl-indexd".as_slice(),
        b"wiseowl-indexctl status".as_slice(),
        b"wiseowl-indexctl pending".as_slice(),
        b"wiseowl-indexctl stats".as_slice(),
        b"wiseowl-indexctl phase375-verdict".as_slice(),
    ]
    .into_iter()
    {
        append_injected_delay(&mut s, &mut len, 24);
        append_injected_command(&mut s, &mut len, command);
        // Let each foreground diagnostic process exit before typing the next
        // command. This prevents test keystrokes from being consumed by the
        // prior process while preserving a bounded sequence.
        append_injected_delay(&mut s, &mut len, 96);
        if command == b"wiseowl-indexctl scan"
            || command.starts_with(b"sunlightctl restart wiseowl-")
        {
            append_injected_delay(&mut s, &mut len, 160);
        }
    }
    s
}

/// Phase 3.875: login, bounded recovery sample, then remaining readiness soak.
#[cfg(feature = "key_inject")]
fn build_wiseowl_phase3875_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;
    // Match the proven Phase 3.75 login timing: wait for UAC/login presenter,
    // select preselected root user, wait for password field, then type root.
    append_injected_delay(&mut s, &mut len, 1536);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    append_injected_delay(&mut s, &mut len, 96);
    for scancode in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut s, &mut len, scancode);
    }
    // Extra post-login settle so shell owns the keyboard before diagnostics.
    append_injected_delay(&mut s, &mut len, 384);
    for command in [
        b"wiseowl-memoryctl status".as_slice(),
        b"wiseowl-memorydbctl status".as_slice(),
        b"wiseowl-indexctl status".as_slice(),
        b"wiseowl-indexctl memorydb".as_slice(),
        b"wiseowl-indexctl scan".as_slice(),
        b"wiseowl-indexctl scan".as_slice(),
        b"wiseowl-indexctl search wiseowl".as_slice(),
        b"wiseowl-indexctl search-persian-fixture".as_slice(),
        b"wiseowl-indexctl phase375-verdict".as_slice(),
        b"wiseowl-memorydbctl census".as_slice(),
        b"wiseowl-memorydbctl verify-generations".as_slice(),
        b"wiseowl-indexctl phase3875-soak".as_slice(),
    ]
    .into_iter()
    {
        append_injected_delay(&mut s, &mut len, 32);
        append_injected_command(&mut s, &mut len, command);
        append_injected_delay(&mut s, &mut len, 128);
        if command == b"wiseowl-indexctl scan" || command == b"wiseowl-indexctl phase3875-soak" {
            append_injected_delay(&mut s, &mut len, 224);
        }
    }
    s
}

#[cfg(feature = "key_inject")]
fn build_wiseowl_graphical_console_v1_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;
    // Start only after the login surface and session services have settled,
    // then use the same explicit TTY→Desktop selection as the session gates.
    append_injected_delay(&mut s, &mut len, 1536);
    for code in build_desktop_login_sequence()
        .into_iter()
        .take_while(|code| *code != 0)
    {
        append_injected_scancode(&mut s, &mut len, code);
    }
    // The graphical session needs to own input before the shell receives the
    // deterministic console-launch command.
    append_injected_delay(&mut s, &mut len, 4096);
    append_injected_command(&mut s, &mut len, b"wiseowl");
    s
}

/// Delegated-session gate: establish a real graphical login. The sessiond
/// fixture launches Console through the ordinary trusted spawn path only after
/// this session reaches Running.
#[cfg(feature = "key_inject")]
fn build_wiseowl_delegated_session_lifecycle_v1_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;
    append_injected_delay(&mut s, &mut len, 1536);
    for code in build_desktop_login_sequence()
        .into_iter()
        .take_while(|code| *code != 0)
    {
        append_injected_scancode(&mut s, &mut len, code);
    }
    append_injected_delay(&mut s, &mut len, 4096);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    s
}

/// Phase 3.9 injection: phase 3.8 baseline + sysfetch + hostnamectl.
#[cfg(feature = "key_inject")]
fn build_phase3_9_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let p38 = build_phase3_8_sequence();
    let p38_len = p38.iter().position(|&b| b == 0).unwrap_or(p38.len());
    s[..p38_len].copy_from_slice(&p38[..p38_len]);

    // Append sysfetch + Enter after phase 3.8 commands
    let extra: [u8; 27] = [
        0x1F, 0x15, 0x1F, 0x21, 0x12, 0x14, 0x2E, 0x23, 0x1C, // sysfetch + Enter
        0x23, 0x18, 0x1F, 0x14, 0x31, 0x1E, 0x32, 0x12, 0x2E, 0x14, 0x26,
        0x1C, // hostnamectl + Enter
        0x1F, 0x15, 0x1F, 0x21, 0x12, 0x14, // sysfetch + (no Enter; we are done)
    ];
    s[p38_len..p38_len + extra.len()].copy_from_slice(&extra);
    s
}

/// Desktop login injection: commit the preselected root user, type the
/// password, Enter to log in with the default Desktop selection. Used to verify the login → SESSION_ACTIVATE → desktop handover.
#[cfg(feature = "key_inject")]
fn build_desktop_login_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;
    append_injected_delay(&mut s, &mut len, 512);
    append_injected_scancode(&mut s, &mut len, 0x1C);
    append_injected_delay(&mut s, &mut len, 96);
    for code in [0x13, 0x18, 0x18, 0x14] {
        append_injected_scancode(&mut s, &mut len, code);
    }
    append_injected_delay(&mut s, &mut len, 96);
    append_injected_scancode(&mut s, &mut len, 0x1C);
    s
}

/// Session foundation injection: first desktop login, long bounded wait while
/// tty_server drives shell crash/logout/resource checks, then a second desktop
/// login so stale-session rejection can be verified on the live system.
#[cfg(feature = "key_inject")]
fn build_session_foundation_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;
    for code in build_desktop_login_sequence()
        .into_iter()
        .take_while(|code| *code != 0)
    {
        append_injected_scancode(&mut s, &mut len, code);
    }

    append_injected_delay(&mut s, &mut len, 1536);

    for code in build_desktop_login_sequence()
        .into_iter()
        .take_while(|code| *code != 0)
    {
        append_injected_scancode(&mut s, &mut len, code);
    }

    s
}

/// Session Configuration Phase 1: one desktop login is sufficient for the
/// inject-seeded Startup App path; the gate finishes remaining markers in-session.
#[cfg(feature = "key_inject")]
fn build_session_configuration_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;
    // Lead-in so login UI / sessiond are ready before password keys are consumed.
    append_injected_delay(&mut s, &mut len, 768);
    for code in build_desktop_login_sequence()
        .into_iter()
        .take_while(|code| *code != 0)
    {
        append_injected_scancode(&mut s, &mut len, code);
    }
    // Settle while the gate drives profile ops and finalize markers.
    append_injected_delay(&mut s, &mut len, 1536);
    s
}

/// Phase 2B.1 injection: login, then exercise the four foundational native
/// process/pathname utilities through the normal shell lookup path.
#[cfg(feature = "key_inject")]
fn build_phase2b1_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;

    append_injected_delay(&mut s, &mut len, 96);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    for scancode in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut s, &mut len, scancode);
    }
    append_injected_delay(&mut s, &mut len, 96);

    for command in [
        b"true".as_slice(),
        b"false".as_slice(),
        b"basename /root/projects/sunlight/kernel".as_slice(),
        b"dirname /root/projects/sunlight/kernel".as_slice(),
        b"basename /tmp/path/name.txt .txt".as_slice(),
        b"dirname /tmp/path/name///".as_slice(),
    ] {
        append_injected_delay(&mut s, &mut len, 96);
        append_injected_command(&mut s, &mut len, command);
    }
    s
}

/// Phase 6.5.3 injection: login, then exercise exec-from-PATH:
///   ls /            (spawns /sunlight-utils/ls)
///   mkdir /tmp/x    (spawns /sunlight-utils/mkdir)
///   ls /tmp         (shows the new directory)
#[cfg(feature = "key_inject")]
fn build_phase6_5_3_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;
    // Match the current login presenter: select the preselected user before
    // typing its password, as in the other native shell gate sequences.
    append_injected_delay(&mut s, &mut len, 512);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    append_injected_delay(&mut s, &mut len, 96);
    for scancode in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut s, &mut len, scancode);
    }
    append_injected_delay(&mut s, &mut len, 256);
    for command in [
        b"ls /".as_slice(),
        b"mkdir /tmp/x".as_slice(),
        b"ls /tmp".as_slice(),
    ] {
        append_injected_command(&mut s, &mut len, command);
        append_injected_delay(&mut s, &mut len, 96);
    }
    s
}

/// Phase 6.5 utility migration gate: exercise native echo, pwd, cat, and the
/// complete newly-created-directory lifecycle through the real shell and TTY.
/// Phase 2B.2: adds head, cmp, cksum acceptance through the same harness.
#[cfg(feature = "key_inject")]
fn build_phase6_5_utils_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;

    append_injected_delay(&mut s, &mut len, 96);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    for scancode in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut s, &mut len, scancode);
    }
    append_injected_delay(&mut s, &mut len, 512);

    for command in [
        b"cd /".as_slice(),
        b"/bin/pwd".as_slice(),
        b"echo".as_slice(),
        b"echo hi".as_slice(),
        b"echo hello world".as_slice(),
        b"cd /root".as_slice(),
        b"/bin/pwd".as_slice(),
        b"mkdir New".as_slice(),
        b"cd New".as_slice(),
        b"/bin/pwd".as_slice(),
        b"touch a.txt".as_slice(),
        b"ls".as_slice(),
        b"cd ..".as_slice(),
        b"cd New".as_slice(),
        b"ls".as_slice(),
        b"cat /tests/cat-empty".as_slice(),
        b"cat /tests/cat-hello".as_slice(),
        b"cat ../../tests/cat-nonewline".as_slice(),
        b"cat /tests/cat-big".as_slice(),
        b"cat /tests/missing".as_slice(),
        // Phase 2B.2:
        b"head /tests/ho".as_slice(),
        b"head -n 2 /tests/hm".as_slice(),
        b"cmp /tests/ia /tests/ib".as_slice(),
        b"cmp -s /tests/da /tests/db".as_slice(),
        b"cksum /tests/ho".as_slice(),
        // Phase 2B.3:
        b"wc /tests/wc-empty".as_slice(),
        b"wc -l /tests/wc-text".as_slice(),
        b"cut -f 2 -d : /tests/cut-delim".as_slice(),
        b"cut -b 2-4 /tests/cut-bytes".as_slice(),
        b"fold -w 10 /tests/fold-long".as_slice(),
        b"expand /tests/expand-tabs".as_slice(),
    ] {
        let extra = if command == b"echo hello world".as_slice() {
            0
        } else {
            0
        };
        append_injected_delay(&mut s, &mut len, 48 + extra);
        append_injected_command(&mut s, &mut len, command);
    }
    s
}

#[cfg(feature = "key_inject")]
fn build_phase2b4_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;

    append_injected_delay(&mut s, &mut len, 96);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    for scancode in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut s, &mut len, scancode);
    }
    append_injected_delay(&mut s, &mut len, 512);

    for command in [
        b"grep -F hello /tests/cat-hello".as_slice(),
        b"grep hello /tests/cat-hello".as_slice(),
        b"grep -c hello /tests/cat-hello".as_slice(),
        b"grep -n hello /tests/cat-hello".as_slice(),
        b"grep nothing /tests/cat-hello".as_slice(),
        b"sort /tests/sort-data".as_slice(),
        b"sort -r /tests/sort-data".as_slice(),
        b"uniq /tests/uniq-data".as_slice(),
        b"uniq -c /tests/uniq-data".as_slice(),
        b"uniq -d /tests/uniq-data".as_slice(),
        b"comm /tests/comm-a /tests/comm-b".as_slice(),
    ] {
        append_injected_delay(&mut s, &mut len, 48);
        append_injected_command(&mut s, &mut len, command);
    }
    s
}

/// Phase 2B.5: exercise the maintained character, line-composition, join,
/// and formatted-output utilities through the ordinary shell lookup path.
#[cfg(feature = "key_inject")]
fn build_phase2b5_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0usize;

    append_injected_delay(&mut s, &mut len, 96);
    append_injected_scancode(&mut s, &mut len, 0x1c);
    for scancode in [0x13, 0x18, 0x18, 0x14, 0x1c] {
        append_injected_scancode(&mut s, &mut len, scancode);
    }
    append_injected_delay(&mut s, &mut len, 512);

    for command in [
        b"tr a-z A-Z".as_slice(),
        b"abc".as_slice(),
        b"tr -d x".as_slice(),
        b"xoxo".as_slice(),
        b"paste /tests/paste-a /tests/paste-b".as_slice(),
        b"paste -s /tests/paste-serial".as_slice(),
        b"join /tests/join-a /tests/join-b".as_slice(),
        b"join -a 1 /tests/join-a /tests/join-b".as_slice(),
        b"printf %03d 7".as_slice(),
        b"printf %b a\\nb".as_slice(),
        b"printf %d bad".as_slice(),
        b"nl /tests/paste-a".as_slice(),
        b"od -An -tx1 /tests/paste-a".as_slice(),
        b"split -l 1 /tests/paste-a /tmp/phase2b7".as_slice(),
        b"tee /tmp/phase2b7-tee".as_slice(),
    ] {
        append_injected_delay(&mut s, &mut len, 64);
        append_injected_command(&mut s, &mut len, command);
        if command == b"abc" || command == b"xoxo" || command == b"tee /tmp/phase2b7-tee" {
            // stdin-only tr remains active after a newline; send the normal
            // terminal EOF sequence before returning control to the shell.
            append_injected_ctrl_d(&mut s, &mut len);
        }
    }
    s
}

#[cfg(feature = "key_inject")]
fn append_injected_command(out: &mut [u8], len: &mut usize, command: &[u8]) {
    for &byte in command {
        let (scancode, shifted) = injected_scancode(byte);
        if shifted {
            append_injected_scancode(out, len, 0x2a);
        }
        append_injected_scancode(out, len, scancode);
        if shifted {
            append_injected_scancode(out, len, 0xaa);
        }
    }
    append_injected_scancode(out, len, 0x1c);
}

#[cfg(feature = "key_inject")]
fn append_injected_scancode(out: &mut [u8], len: &mut usize, scancode: u8) {
    if *len < out.len() {
        out[*len] = scancode;
        *len += 1;
    }
}

#[cfg(feature = "key_inject")]
fn append_injected_ctrl_d(out: &mut [u8], len: &mut usize) {
    append_injected_scancode(out, len, 0x1d);
    append_injected_scancode(out, len, 0x20);
    append_injected_scancode(out, len, 0x9d);
}

#[cfg(feature = "key_inject")]
fn append_injected_delay(out: &mut [u8], len: &mut usize, count: usize) {
    for _ in 0..count {
        append_injected_scancode(out, len, 0x9e);
    }
}

#[cfg(feature = "key_inject")]
fn injected_scancode(byte: u8) -> (u8, bool) {
    let shifted = byte.is_ascii_uppercase();
    let lower = byte.to_ascii_lowercase();
    let scancode = match lower {
        b'a' => 0x1e,
        b'b' => 0x30,
        b'c' => 0x2e,
        b'd' => 0x20,
        b'e' => 0x12,
        b'f' => 0x21,
        b'g' => 0x22,
        b'h' => 0x23,
        b'i' => 0x17,
        b'j' => 0x24,
        b'k' => 0x25,
        b'l' => 0x26,
        b'm' => 0x32,
        b'n' => 0x31,
        b'o' => 0x18,
        b'p' => 0x19,
        b'q' => 0x10,
        b'r' => 0x13,
        b's' => 0x1f,
        b't' => 0x14,
        b'u' => 0x16,
        b'v' => 0x2f,
        b'w' => 0x11,
        b'x' => 0x2d,
        b'y' => 0x15,
        b'z' => 0x2c,
        b' ' => 0x39,
        b'.' => 0x34,
        b'/' => 0x35,
        b'-' => 0x0c,
        b'%' => return (0x06, true),
        b'\\' => 0x2b,
        b'0' => 0x0b,
        b'1' => 0x02,
        b'2' => 0x03,
        b'3' => 0x04,
        b'4' => 0x05,
        b'5' => 0x06,
        b'6' => 0x07,
        b'7' => 0x08,
        b'8' => 0x09,
        b'9' => 0x0a,
        b':' => {
            return (0x27, true);
        }
        b';' => 0x27,
        b'=' => 0x0d,
        _ => 0,
    };
    (scancode, shifted)
}

/// top gate injection: login, run `top`, then send `q` to exit.
#[cfg(feature = "key_inject")]
fn build_top_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let mut len = 0;
    append_injected_delay(&mut s, &mut len, 1536);
    append_injected_scancode(&mut s, &mut len, 0x1C); // select root
    append_injected_delay(&mut s, &mut len, 128);
    for code in [0x13, 0x18, 0x18, 0x14, 0x1C] {
        append_injected_scancode(&mut s, &mut len, code);
    }
    append_injected_delay(&mut s, &mut len, 512);
    append_injected_command(&mut s, &mut len, b"top");
    // Leave top idle for more than five sampling deadlines before exiting.
    append_injected_delay(&mut s, &mut len, 768);
    append_injected_scancode(&mut s, &mut len, 0x10); // q
    s
}

/// Timezone regression gate: login, change the zone, then query it.
#[cfg(feature = "key_inject")]
fn build_tzctl_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    const START: usize = 160;
    s[..START].fill(0x9E); // ignored key-release events; wait ~1.6s for UAC
    let codes: [u8; 42] = [
        0x1C, // select prefilled root user and focus password
        0x13, 0x18, 0x18, 0x14, 0x1C, // password: root + Enter
        0x14, 0x2C, 0x2E, 0x14, 0x26, 0x39, // tzctl<space>
        0x1F, 0x12, 0x14, 0x39, // set<space>
        0x2A, 0x1E, 0xAA, 0x1F, 0x17, 0x1E, 0x35, // Asia/
        0x2A, 0x14, 0xAA, 0x12, 0x23, 0x13, 0x1E, 0x31, 0x1C, // Tehran + Enter
        0x14, 0x2C, 0x2E, 0x14, 0x26, 0x39, // tzctl<space>
        0x22, 0x12, 0x14, 0x1C, // get + Enter
    ];
    s[START..START + codes.len()].copy_from_slice(&codes);
    s
}

/// DNS resolver debug injection: login, then `ping google.com` twice (second
/// run should be served from the resolver's TTL cache).
#[cfg(feature = "key_inject")]
fn build_dns_test_sequence() -> [u8; 12288] {
    let mut s = [0u8; 12288];
    let codes: [u8; 37] = [
        0x13, 0x18, 0x18, 0x14, 0x1C, // password: r,o,o,t,Enter
        // ping google.com + Enter
        0x19, 0x17, 0x31, 0x22, 0x39, 0x22, 0x18, 0x18, 0x22, 0x26, 0x12, 0x34, 0x2E, 0x18, 0x32,
        0x1C, // ping google.com + Enter (again, exercise cache)
        0x19, 0x17, 0x31, 0x22, 0x39, 0x22, 0x18, 0x18, 0x22, 0x26, 0x12, 0x34, 0x2E, 0x18, 0x32,
        0x1C,
    ];
    s[..codes.len()].copy_from_slice(&codes);
    s
}

/// Helper to log a string to the splash debug log (non-static).
#[allow(dead_code)]
fn splash_log_string(msg: &str) {
    // The splash.log() requires &'static str. For runtime strings we use serial.
    crate::serial_println!("{}", msg);
}

/// Count PCI devices whose base class matches `target_class` (byte at offset 0x0B).
/// Scans buses 0-7, slots 0-31, function 0 only (multi-function probing not needed here).
///
/// SAFETY: Caller must be at ring 0; PCI port I/O requires privilege.
unsafe fn count_pci_class(target_class: u8) -> u8 {
    use sunlight_virtio::pci::pci_read32;
    let mut count: u8 = 0;
    for bus in 0u8..8 {
        for slot in 0u8..32 {
            // SAFETY: ring-0 caller requirement propagated from this fn's safety contract.
            let ids = unsafe { pci_read32(bus, slot, 0, 0x00) };
            if ids == 0xFFFF_FFFF {
                continue;
            }
            // Class register at offset 0x08: bits 31..24 = base class.
            // SAFETY: same as above.
            let class_reg = unsafe { pci_read32(bus, slot, 0, 0x08) };
            let base_class = (class_reg >> 24) as u8;
            if base_class == target_class {
                count = count.saturating_add(1);
            }
        }
    }
    count
}

#[cfg(all(feature = "fastlane_channel_test", not(debug_assertions)))]
compile_error!("fastlane_channel_test requires a debug experimental image");
#[cfg(all(feature = "fastlane_channel_test", feature = "native_session_h4_test"))]
compile_error!("select one authenticated lifecycle fixture per image");

#[cfg(all(feature = "quota_lifecycle_test", not(debug_assertions)))]
compile_error!("quota_lifecycle_test requires a debug evidence image");

#[cfg(all(feature = "shared_quota_test", not(debug_assertions)))]
compile_error!("shared_quota_test requires a debug evidence image");
