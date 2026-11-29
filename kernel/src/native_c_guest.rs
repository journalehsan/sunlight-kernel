//! Boot and resource accounting for the opt-in Ring 3 Native C runner.
use crate::memory::accounting::{class_frame_count, PhysicalMemoryClass as Class};
use crate::process::address_space::ReclaimStats;
use crate::process::fd_table::{CapRights, FdTable, FileHandle};
use crate::process::Process;
use crate::sched::Scheduler;
use core::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use x86_64::VirtAddr;

// The generated case manifest is consumed by the Ring 3 runner. The kernel
// only needs the support images and the network setup decision.
include!(env!("SUNLIGHT_NATIVE_C_MANIFEST"));

const RUNNER: usize = 5;
const NET: usize = 6;
const SUPPORT: usize = 7;
const RUNNER_ELF: &[u8] = include_bytes!(env!("SUNLIGHT_NATIVE_C_RUNNER"));
static CASE: AtomicUsize = AtomicUsize::new(0);
static SERVICE_EXIT: AtomicI64 = AtomicI64::new(i64::MIN);

fn support(sched: &mut Scheduler, hhdm: VirtAddr, pid: usize, name: &str, bytes: &[u8]) {
    let mut pmm = crate::PMM.lock();
    let mut process = unsafe { Process::new(pid, 0, name, &mut pmm, hhdm) };
    process.system_allocation = true;
    if pid == RUNNER {
        process.uid = if PROTECTED_STAGING { 0 } else { 1000 };
        process.gid = process.uid;
        process.vfs_root_metadata = true;
        process.vfs_boot_root = true;
        process.vfs_stat_routed = true;
        process.vfs_file_routed = true;
    }
    crate::process::spawn::exec_into_process(
        bytes, &mut process, &mut pmm, hhdm, &[name.as_bytes()], &[], false,
    ).unwrap_or_else(|error| panic!("native C support ELF {}: {:?}", name, error));
    drop(pmm);
    let slot = sched.add_process(process);
    sched.enqueue_ready(slot);
}

pub fn boot(hhdm: VirtAddr) -> ! {
    crate::serial_println!(
        "[NATIVE-C-RUNNER] cpus={} entropy={}",
        crate::sched::ONLINE_CORES.load(Ordering::Acquire),
        crate::entropy::is_ready()
    );
    crate::sched::with_scheduler(|sched| {
        // Init with zero spawn token runs the production registry only.
        support(sched, hhdm, 1, "init", INIT_ELF);
        support(sched, hhdm, 2, "rand_service", RAND_ELF);
        let mut pmm = crate::PMM.lock();
        let mut vfs = unsafe { Process::new(3, 0, "vfs_server", &mut pmm, hhdm) };
        vfs.system_allocation = true;
        vfs.trusted_vfs_service = true;
        let entry = crate::process::elf_loader::load_elf(
            crate::VFS_SERVER_ELF_BYTES, &mut vfs, &mut pmm, hhdm,
        ).expect("Native C VFS ELF");
        crate::process::spawn::map_boot_user_stack(&mut vfs, &mut pmm, hhdm)
            .expect("Native C VFS stack");
        vfs.init_context(entry, crate::layout::USER_STACK_TOP);
        drop(pmm);
        let slot = sched.add_process(vfs);
        sched.enqueue_ready(slot);
        support(sched, hhdm, RUNNER, "native-c-runner", RUNNER_ELF);
        if !NET_ELF.is_empty() {
            support(sched, hhdm, NET, "net_server", NET_ELF);
        }
        if !SERVICE_ELF.is_empty() {
            support(sched, hhdm, SUPPORT, "tcp-echo-service", SERVICE_ELF);
        }
    });
    crate::sched::enter_first_process()
}

pub fn configure_child(child: &mut Process, terminal_identity: bool) {
    if child.ppid == RUNNER && terminal_identity {
        assert_eq!(
            child.fd_table.open(FileHandle::tty_stdin(255), CapRights::new(CapRights::READ), 0),
            Ok(3)
        );
    }
}

fn is_case(p: &Process) -> bool {
    p.ppid == RUNNER && p.name_str() == "native-c.elf"
}

pub fn before_reap(p: &Process) {
    if is_case(p) {
        let fds = (0..256).filter(|&fd| p.fd_table.get(fd).is_some()).count();
        crate::serial_println!(
            "[NATIVE-C-REAP-BEGIN] case={} fds={} file_frames={}",
            CASE.load(Ordering::Acquire), fds, class_frame_count(Class::RamFsFileData)
        );
    }
}

pub fn after_reap(p: &Process, stats: &ReclaimStats) {
    if p.pid == SUPPORT || p.pid == NET {
        if p.pid == SUPPORT {
            SERVICE_EXIT.store(p.exit_code as i64, Ordering::Release);
        }
        crate::serial_println!("[NATIVE-C-SUPPORT-REAP] pid={} name={} exit={} owned_frames={}",
            p.pid, p.name_str(), p.exit_code, crate::PMM.lock().owned_frame_count(p.pid as u32));
    }
    if is_case(p) {
        let owned = crate::PMM.lock().owned_frame_count(p.pid as u32);
        assert_eq!(owned, 0, "native C process-owned frames leaked");
        assert!(p.kernel_stack.is_none() && !p.exit_cleanup_pending);
        assert!((0..256).all(|fd| p.fd_table.get(fd).is_none()));
        crate::serial_println!(
            "[NATIVE-C-REAP-END] case={} exit={} user_frames={} page_tables={} owned_frames={} fds=0 stack=0",
            CASE.load(Ordering::Acquire), p.exit_code, stats.user_frames, stats.page_tables, owned
        );
    }
}

pub fn control(command: u64, argument: u64, output: u64) -> u64 {
    if crate::sched::with_scheduler(|s| s.current_pid()) != RUNNER {
        return u64::MAX;
    }
    match command {
        0 => {
            CASE.store(argument as usize, Ordering::Release);
            let (rows, refs) = FdTable::service_description_counts();
            let values = [
                class_frame_count(Class::RamFsFileData),
                class_frame_count(Class::UserPrivate),
                class_frame_count(Class::PageTable),
                rows as u64,
                refs as u64,
                crate::process::inet_socket::references() as u64,
            ];
            let mut record = [0; 48];
            for (bytes, value) in record.chunks_exact_mut(8).zip(values) {
                bytes.copy_from_slice(&value.to_le_bytes());
            }
            crate::memory::user::copy_to_current(output, &record).map_or(u64::MAX, |()| 0)
        }
        1 if SERVICE_ELF.is_empty() => 0,
        1 => SERVICE_EXIT.load(Ordering::Acquire) as u64,
        2 => {
            unsafe {
                x86_64::instructions::port::Port::<u32>::new(0xf4)
                    .write(if argument == 0 { 0x10 } else { 0x11 });
            }
            0
        }
        3 if PROTECTED_STAGING && !cfg!(feature = "vfs_c2j3a_candidate") => {
            crate::sched::with_scheduler(|sched| {
                let index = sched.current_process_index().unwrap();
                sched.processes[index].service_lookup_restrictions =
                    Some(crate::ipc::ServiceCapability::HostKeyAdmin.bit());
            });
            0
        }
        _ => u64::MAX,
    }
}
