//! Boot discovery for a dedicated xHCI storage controller. Service ownership is opt-in.
use crate::{
    memory::vmm::VirtualMemoryManager,
    usb_xhci::{Controller, Deadline},
};
use core::sync::atomic::{AtomicU64, Ordering};
use sunlight_block::{usb_msc::Disk, BlockDevice};
use sunlight_ipc::input_diag::Source;
use sunlight_ipc::usb_storage::{SettlementLatch, SettlementOwner};
use sunlight_virtio::pci::{pci_read32, pci_write32};

pub static DISK: spin::Mutex<Option<Disk<Controller>>> = spin::Mutex::new(None);
pub static DEVICE_ID: AtomicU64 = AtomicU64::new(0);
static RESERVED: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
pub const DIAGNOSTIC_READ_ONLY: bool = matches!(option_env!("SUNLIGHT_USB_DIAGNOSTIC_READ_ONLY"), Some(value) if value.as_bytes().len() == 1 && value.as_bytes()[0] == b'1');

// Qualification profile: Q35 built-in qemu-xhci at an explicitly assigned BDF.
pub const DIRECT_REQUESTED: bool = matches!(option_env!("SUNLIGHT_USB_DIRECT_QEMU"), Some(value) if value.as_bytes().len() == 1 && value.as_bytes()[0] == b'1');
pub const DIRECT_BDF: (u8, u8, u8) = (0, 4, 0);
pub const DIRECT_BAR_SIZE: u64 = 0x4000;
pub static DIRECT_BAR: AtomicU64 = AtomicU64::new(0);
const FIRMWARE_TAKEOVER: bool = matches!(option_env!("SUNLIGHT_USB_FIRMWARE_QEMU"), Some(value) if value.as_bytes().len() == 1 && value.as_bytes()[0] == b'1');
const PCI_MEM: u16 = 1 << 1;
const PCI_MASTER: u16 = 1 << 2;
const PCI_INTX_DISABLE: u16 = 1 << 10;
const CHECK_MMIO: u64 = 0xffff_c100_0100_0000;

pub fn reserved(bar: u64) -> bool {
    RESERVED.iter().any(|p| p.load(Ordering::Acquire) == bar)
}

fn snapshot_read(offset: u64) -> u32 {
    // Callers hold the private, uncached boot-time alias and bound each offset.
    unsafe { core::ptr::read_volatile((CHECK_MMIO + offset) as *const u32) }
}

fn capability_length() -> Result<u64, &'static str> {
    let length = u64::from(snapshot_read(0) & 0xff);
    if !(0x20..=0x100).contains(&length) || length & 3 != 0 {
        return Err("invalid capability length");
    }
    Ok(length)
}

fn firmware_snapshot(
    cap_length: u64,
    mapped_bytes: u64,
    mut emit: impl FnMut(core::fmt::Arguments<'_>),
) {
    let read = snapshot_read;
    let command = read(cap_length);
    let status = read(cap_length + 4);
    let capabilities = [0, 4, 8, 12, 16, 20, 24, 28].map(read);
    emit(format_args!(
            "[USB-FW] CAP={:08x?} USBCMD={command:#x} USBSTS={status:#x} CRCR={:08x?} DCBAAP={:08x?} CONFIG={:#x}",
            capabilities, [read(cap_length + 0x1c), read(cap_length + 0x18)],
            [read(cap_length + 0x34), read(cap_length + 0x30)], read(cap_length + 0x38)
        ));
    let runtime = u64::from(capabilities[6] & !31);
    if runtime >= cap_length && runtime <= mapped_bytes - 0x40 {
        emit(format_args!(
            "[USB-FW] interrupter0 IMAN/IMOD/ERSTSZ/RSVD/ERSTBA/ERDP={:08x?}",
            [0x20, 0x24, 0x28, 0x2c, 0x30, 0x34, 0x38, 0x3c].map(|reg| read(runtime + reg))
        ));
    }
    let mut extended = u64::from(capabilities[4] >> 16) * 4;
    for _ in 0..64 {
        if extended == 0 || extended > mapped_bytes - 16 {
            break;
        }
        let header = read(extended);
        emit(format_args!(
            "[USB-FW] xECP={extended:#x} header={header:#010x}"
        ));
        match header & 255 {
            1 => {
                emit(format_args!(
                    "[USB-FW] USBLEGSUP={header:#010x} USBLEGCTLSTS={:#010x}",
                    read(extended + 4)
                ));
            }
            2 => {
                emit(format_args!(
                    "[USB-FW] protocol name={:#010x} ports={:#010x} slot={:#010x}",
                    read(extended + 4),
                    read(extended + 8),
                    read(extended + 12)
                ));
            }
            _ => {}
        }
        let next = u64::from((header >> 8) & 255) * 4;
        if next == 0 {
            break;
        }
        extended += next;
    }
    for port in 0..(capabilities[1] >> 24) {
        let offset = cap_length + 0x400 + u64::from(port) * 16;
        if offset >= mapped_bytes {
            break;
        }
        emit(format_args!(
            "[USB-FW] port={} PORTSC={:#010x}",
            port + 1,
            read(offset)
        ));
    }
    if runtime < cap_length || runtime > mapped_bytes - 0x40 {
        emit(format_args!(
            "[USB-FW] interrupter0 outside snapshot mapping"
        ));
    }
}

fn diagnostic_firmware_state(vmm: &mut VirtualMemoryManager, bdf: (u8, u8, u8), bar: u64) {
    let (bus, slot, function) = bdf;
    let command = unsafe { pci_read32(bus, slot, function, 4) } as u16;
    let id = unsafe { pci_read32(bus, slot, function, 0) };
    fn emit(args: core::fmt::Arguments<'_>) {
        crate::input_diag::record(Source::Usb, args);
    }
    emit(format_args!("[USB-FW] PCI {bus:02x}:{slot:02x}.{function} id={id:#010x} BAR0={bar:#x} command={command:#06x} bus_master={}", command & 4 != 0));
    // Keep diagnostic mappings within the first page of the PCI resource.
    // The audit never enables decoding, sizes the BAR, or reads ring memory.
    if command & 2 == 0 || bar & 0xfff != 0 {
        emit(format_args!(
            "[USB-FW] MMIO decoding disabled or BAR0 unaligned"
        ));
        return;
    }
    if crate::try_map_kernel_mmio_range(vmm, &mut crate::PMM.lock(), CHECK_MMIO, bar, 4096).is_err()
    {
        emit(format_args!("[USB-FW] initial MMIO mapping failed"));
        return;
    }
    match capability_length() {
        Ok(length) => firmware_snapshot(length, 4096, emit),
        Err(error) => emit(format_args!("[USB-FW] {error}")),
    }
    let page =
        x86_64::structures::paging::Page::containing_address(x86_64::VirtAddr::new(CHECK_MMIO));
    if vmm.unmap_page(page, &mut crate::PMM.lock()).is_err() {
        emit(format_args!("[USB-FW] initial MMIO unmap failed"));
    }
}

#[derive(Clone, Copy)]
enum InitialFailure {
    Denied(&'static str),
    Quarantine(&'static str),
}

impl From<&'static str> for InitialFailure {
    fn from(reason: &'static str) -> Self {
        Self::Denied(reason)
    }
}

fn initial_eligibility(cap: u64) -> Result<(), &'static str> {
    let status = snapshot_read(cap + 4);
    let command = snapshot_read(cap);
    if status == u32::MAX || status & 0x801 != 1 || command & 7 != 0 {
        return Err("controller is active, inaccessible or still resetting");
    }
    if [0x18, 0x1c, 0x30, 0x34]
        .into_iter()
        .any(|offset| snapshot_read(cap + offset) != 0)
    {
        return Err("firmware command ring or device context remains programmed");
    }
    Ok(())
}

fn wait_register(offset: u64, mask: u32, expected: u32) -> bool {
    let deadline = Deadline::new();
    while !deadline.expired() {
        let value = snapshot_read(offset);
        if value == u32::MAX {
            return false;
        }
        if value & mask == expected {
            return true;
        }
        core::hint::spin_loop();
    }
    false
}

fn prepare_qemu_firmware(cap: u64, pci_command: u16) -> Result<(), InitialFailure> {
    let hypervisor = core::arch::x86_64::__cpuid(0x4000_0000);
    let tcg = core::arch::x86_64::__cpuid(1).ecx & (1 << 31) != 0
        && [hypervisor.ebx, hypervisor.ecx, hypervisor.edx]
            == [
                u32::from_le_bytes(*b"TCGT"),
                u32::from_le_bytes(*b"CGTC"),
                u32::from_le_bytes(*b"GTCG"),
            ];
    let q35 = unsafe { pci_read32(0, 0, 0, 0) } == 0x29c0_8086;
    // The operator opt-in selects QEMU 11.1.3, the audited firmware and
    // emulated peripherals. A flat register signature alone is no attestation.
    // These checks exclude other xHC profiles and any USB legacy semaphore.
    if !tcg
        || !q35
        || cap != 0x40
        || [0, 4, 8, 12, 16, 20, 24].map(snapshot_read)
            != [0x01000040, 0x03001040, 0xf, 0, 0x00087001, 0x2000, 0x1000]
        || [0x20, 0x24, 0x28, 0x2c, 0x30, 0x34, 0x38, 0x3c].map(snapshot_read)
            != [
                0x02000402, 0x20425355, 0x301, 0, 0x03000002, 0x20425355, 1, 0,
            ]
    {
        return Err(InitialFailure::Denied(
            "firmware preparation requires the audited Q35 TCG xHCI profile",
        ));
    }
    let status = snapshot_read(cap + 4);
    let command = snapshot_read(cap);
    if !matches!((command, status), (1, 8) | (0, 9)) || pci_command & PCI_MASTER == 0 {
        return Err(InitialFailure::Denied(
            "firmware command/status outside the audited handover states",
        ));
    }

    let (bus, slot, function) = DIRECT_BDF;
    let read_pci = || unsafe { pci_read32(bus, slot, function, 4) } as u16;
    let write_pci = |command| unsafe { pci_write32(bus, slot, function, 4, u32::from(command)) };
    let write_op = |offset, value| unsafe {
        core::ptr::write_volatile((CHECK_MMIO + cap + offset) as *mut u32, value)
    };
    crate::serial_println!("[USB-FW] exclusive preparation PCI 00:04.0 q35-tcg");
    let masked = pci_command | PCI_INTX_DISABLE;
    write_pci(masked);
    if read_pci() & PCI_INTX_DISABLE == 0 {
        return Err(InitialFailure::Quarantine("PCI INTx mask did not settle"));
    }
    // Clear Run/Stop and the controller interrupt enables. No doorbells
    // or firmware-owned contexts are ever dereferenced by SunlightOS.
    write_op(0, 0);
    if !wait_register(cap + 4, 0x801, 1) {
        return Err(InitialFailure::Quarantine("HCHalted/CNR deadline"));
    }
    write_pci(masked & !PCI_MASTER);
    if read_pci() & (PCI_MASTER | PCI_MEM | PCI_INTX_DISABLE) != PCI_MEM | PCI_INTX_DISABLE {
        return Err(InitialFailure::Quarantine(
            "PCI bus-master fence did not read back",
        ));
    }

    // QEMU 11.1.3 HCRST completes in the MMIO handler. It clears DCBAAP
    // before disabling slots, cancels and unmaps USB packets, destroys
    // endpoint timers and clears the interrupt rings without touching old
    // contexts. PCI bus-master fencing alone provides none of that proof.
    write_op(0, 1 << 1);
    if !wait_register(cap, 1 << 1, 0) || !wait_register(cap + 4, 0x801, 1) {
        return Err(InitialFailure::Quarantine("HCRST/CNR deadline"));
    }
    initial_eligibility(cap).map_err(InitialFailure::Quarantine)?;
    if snapshot_read(cap + 4) != 1
        || snapshot_read(cap + 0x38) != 0
        || (0..16).any(|interrupter| {
            let base = 0x1020 + interrupter * 0x20;
            [0, 8, 16, 20, 24, 28]
                .into_iter()
                .any(|reg| snapshot_read(base + reg) != 0)
        })
    {
        return Err(InitialFailure::Quarantine(
            "firmware interrupt or ring state survived reset",
        ));
    }
    crate::serial_println!("[USB-FW] preparation settled HCH=1 CNR=0 BME=0 rings=clear irq=masked");
    QEMU_PREPARED.store(true, Ordering::Release);
    crate::usb_boot_record::capture();
    Ok(())
}

fn direct_initial_state(vmm: &mut VirtualMemoryManager, bar: u64) -> Result<(), InitialFailure> {
    let (bus, slot, function) = DIRECT_BDF;
    let read_config = |offset| unsafe { pci_read32(bus, slot, function, offset) };
    let command = read_config(4);
    crate::serial_println!(
        "[USB-FW] PCI 00:04.0 BAR0={bar:#x} command={:#06x} bus_master={}",
        command as u16,
        command & 4 != 0
    );
    if command & 2 == 0 {
        return Err(InitialFailure::Denied(
            "firmware did not enable MMIO decoding",
        ));
    }
    check_message_interrupts(command, read_config)?;

    // The registered QEMU identity has a 16 KiB BAR. This private alias
    // also covers the runtime interrupter registers.
    if bar & 0x3fff != 0 {
        return Err(InitialFailure::Denied("misaligned BAR0"));
    }
    crate::try_map_kernel_mmio_range(
        vmm,
        &mut crate::PMM.lock(),
        CHECK_MMIO,
        bar,
        DIRECT_BAR_SIZE,
    )
    .map_err(|_| "initial MMIO mapping failed")?;
    let result = (|| {
        let cap = capability_length()?;
        firmware_snapshot(cap, DIRECT_BAR_SIZE, |args| {
            crate::serial_println!("{}", args);
        });
        match initial_eligibility(cap) {
            Ok(()) => {
                crate::serial_println!(
                    "[USB-DIRECT] initial USBCMD={:#x} USBSTS={:#x} command and device rings clear",
                    snapshot_read(cap),
                    snapshot_read(cap + 4)
                );
                Ok(())
            }
            Err(_) if FIRMWARE_TAKEOVER => prepare_qemu_firmware(cap, command as u16),
            Err(reason) => Err(InitialFailure::Denied(reason)),
        }
    })();
    let mut unmap_failed = false;
    for offset in (0..DIRECT_BAR_SIZE).step_by(4096) {
        let page = x86_64::structures::paging::Page::containing_address(x86_64::VirtAddr::new(
            CHECK_MMIO + offset,
        ));
        unmap_failed |= vmm.unmap_page(page, &mut crate::PMM.lock()).is_err();
    }
    if unmap_failed {
        return Err(InitialFailure::Quarantine("initial MMIO unmap failed"));
    }
    result
}

fn quarantine(reason: &str) -> ! {
    let (bus, slot, function) = DIRECT_BDF;
    let command = unsafe { pci_read32(bus, slot, function, 4) } as u16;
    unsafe {
        pci_write32(
            bus,
            slot,
            function,
            4,
            u32::from((command | PCI_INTX_DISABLE) & !PCI_MASTER),
        )
    };
    crate::serial_println!("[USB-DIRECT] quarantined PCI 00:04.0: {reason}");
    // Stop startup before any owner, fallback probe, or further reclamation
    // can reuse state whose firmware DMA lifecycle was impossible to establish.
    x86_64::instructions::interrupts::disable();
    loop {
        x86_64::instructions::hlt();
    }
}

pub fn init(vmm: &mut VirtualMemoryManager, hhdm: u64, direct_boot: bool) {
    let mut count = 0;
    for bus in 0..8 {
        for slot in 0..32 {
            for function in 0..8 {
                if count == RESERVED.len() {
                    return;
                }
                let class = unsafe { pci_read32(bus, slot, function, 8) };
                if (class >> 8) & 0xffffff != 0x0c0330 {
                    continue;
                }
                if crate::input_diag::enabled(Source::Usb)
                    && unsafe { pci_read32(bus, slot, function, 0) } == 0x8c31_8086
                {
                    let [usb2, usb2_mask, usb3, usb3_mask] = [0xd0, 0xd4, 0xd8, 0xdc]
                        .map(|reg| unsafe { pci_read32(bus, slot, function, reg) });
                    crate::input_diag::record(Source::Usb, format_args!(
                        "[USB-HW] PCI {:02x}:{:02x}.{} 8086:8c31 USB2PR={:#x} USB2PRM={:#x} USB3_PSSEN={:#x} USB3PRM={:#x}",
                        bus, slot, function, usb2, usb2_mask, usb3, usb3_mask,
                    ));
                }
                let low = unsafe { pci_read32(bus, slot, function, 0x10) };
                if low & 1 != 0 {
                    continue;
                }
                let wide = (low >> 1) & 3 == 2;
                let high = if wide {
                    unsafe { pci_read32(bus, slot, function, 0x14) }
                } else {
                    0
                };
                let bar = (low & !15) as u64 | ((high as u64) << 32);
                if bar == 0 {
                    continue;
                }
                if DIRECT_REQUESTED && (bus, slot, function) == DIRECT_BDF {
                    let ids = unsafe { pci_read32(bus, slot, function, 0) };
                    if !direct_boot {
                        crate::serial_println!("[USB-DIRECT] denied PCI 00:04.0: boot mount policy may require storage");
                    } else if ids != 0x000d_1b36 {
                        crate::serial_println!(
                            "[USB-DIRECT] denied PCI 00:04.0: unsupported PCI identity"
                        );
                    } else {
                        match direct_initial_state(vmm, bar) {
                            Ok(()) => {
                                // The halted controller has no command or device ring.
                                // Configure the polling-only PCI route before APs start.
                                let command = unsafe { pci_read32(bus, slot, function, 4) } as u16;
                                unsafe {
                                    pci_write32(
                                        bus,
                                        slot,
                                        function,
                                        4,
                                        u32::from(
                                            command | PCI_MEM | PCI_MASTER | PCI_INTX_DISABLE,
                                        ),
                                    )
                                };
                                let command = unsafe { pci_read32(bus, slot, function, 4) } as u16;
                                if command & (PCI_MEM | PCI_MASTER | PCI_INTX_DISABLE)
                                    != PCI_MEM | PCI_MASTER | PCI_INTX_DISABLE
                                {
                                    quarantine("operational PCI command did not read back");
                                }
                                DIRECT_BAR.store(bar, Ordering::Release);
                                crate::serial_println!("[USB-DIRECT] reserved PCI 00:04.0 bar={:#x} before legacy probe", bar);
                                continue;
                            }
                            Err(InitialFailure::Quarantine(reason)) => quarantine(reason),
                            Err(InitialFailure::Denied(reason)) => {
                                crate::serial_println!(
                                    "[USB-DIRECT] denied PCI 00:04.0: {}",
                                    reason
                                );
                            }
                        }
                    }
                }
                if crate::input_diag::enabled(Source::Usb) && !DIRECT_REQUESTED {
                    diagnostic_firmware_state(vmm, (bus, slot, function), bar);
                }
                let command = unsafe { pci_read32(bus, slot, function, 4) } as u16;
                // BAR sizing before controller ownership, with decoding and DMA disabled.
                unsafe {
                    pci_write32(bus, slot, function, 4, (command & !6) as u32);
                    pci_write32(bus, slot, function, 0x10, u32::MAX);
                    if wide {
                        pci_write32(bus, slot, function, 0x14, u32::MAX);
                    }
                }
                let mask_low = unsafe { pci_read32(bus, slot, function, 0x10) };
                let mask_high = if wide {
                    unsafe { pci_read32(bus, slot, function, 0x14) }
                } else {
                    0
                };
                unsafe {
                    pci_write32(bus, slot, function, 0x10, low);
                    if wide {
                        pci_write32(bus, slot, function, 0x14, high);
                    }
                    pci_write32(bus, slot, function, 4, (command | 6) as u32);
                }
                let mask = (mask_low & !15) as u64 | ((mask_high as u64) << 32);
                let size = (!mask).wrapping_add(1) & if wide { u64::MAX } else { u32::MAX as u64 };
                if !(4096..=1024 * 1024).contains(&size) || !size.is_power_of_two() {
                    continue;
                }
                // Distinct uncached mapping, never use a possibly write-back huge HHDM MMIO leaf.
                let virtual_bar = 0xffff_c100_0000_0000 + count as u64 * 0x20_0000;
                if crate::try_map_kernel_mmio_range(
                    vmm,
                    &mut crate::PMM.lock(),
                    virtual_bar,
                    bar,
                    size,
                )
                .is_err()
                {
                    continue;
                }
                // Pin all DMA memory even on failure; a timed-out controller can retain pointers.
                let Some(physical) = crate::PMM.lock().alloc_frames(crate::usb_xhci::DMA_PAGES)
                else {
                    return;
                };
                let dma = (physical.as_u64() + hhdm) as *mut u8;
                unsafe {
                    core::ptr::write_bytes(dma, 0, crate::usb_xhci::DMA_PAGES * 4096);
                }
                RESERVED[count].store(bar, Ordering::Release);
                crate::serial_println!(
                    "[USB-MSC] probing PCI {}:{}:{} bar={:#x}",
                    bus,
                    slot,
                    function,
                    bar
                );
                crate::input_diag::record(
                    Source::Usb,
                    format_args!(
                        "[USB-HW] storage probe PCI {bus:02x}:{slot:02x}.{function} bar={bar:#x}"
                    ),
                );
                let controller = unsafe {
                    Controller::initialize(
                        virtual_bar as *mut u8,
                        size as usize,
                        dma,
                        physical.as_u64(),
                    )
                };
                match controller {
                    Ok(controller) => {
                        crate::input_diag::record(
                            Source::Usb,
                            format_args!("[USB-HW] kernel retains controller bar={bar:#x}"),
                        );
                        // Keep ownership even on SCSI/geometry rejection. Ring-3 cannot reset this controller.
                        match Disk::initialize(controller) {
                            Ok(mut disk) => {
                                use sunlight_block::registry::{FLUSH, READ, USB, WRITE};
                                let operations = READ | USB
                                    | if DIAGNOSTIC_READ_ONLY { 0 } else { WRITE | FLUSH };
                                if DIAGNOSTIC_READ_ONLY {
                                    crate::input_diag::record(
                                        Source::Usb,
                                        format_args!("[USB-HW] kernel storage read-only; write and flush disabled"),
                                    );
                                }
                                let Some(id) = crate::storage::DEVICES
                                    .lock()
                                    .register_disk(disk.block_count(), operations)
                                else {
                                    return;
                                };
                                match sunlight_block::partition::discover(&mut disk) {
                                    Ok(table) => {
                                        if crate::storage::DEVICES
                                            .lock()
                                            .register_partitions(id, &table)
                                            .is_none()
                                        {
                                            crate::serial_println!(
                                                "[USB-MSC] partition registry exhausted"
                                            );
                                        }
                                        for p in table.partitions() {
                                            crate::serial_println!(
                                                "[USB-MSC] {:?} parent={} start={} blocks={}",
                                                table.layout,
                                                id,
                                                p.start,
                                                p.blocks
                                            );
                                        }
                                    }
                                    Err(e) => {
                                        crate::serial_println!(
                                            "[USB-MSC] media discovery rejected: {:?}",
                                            e
                                        );
                                    }
                                }
                                crate::serial_println!("[USB-MSC] registered USB-backed disk id={} lun=0 blocks={} sector=512",id,disk.block_count());
                                if DIAGNOSTIC_READ_ONLY {
                                    crate::serial_println!(
                                        "[USB-MSC] diagnostic parent={id}: read-only, writable service admission disabled"
                                    );
                                    *DISK.lock() = Some(disk);
                                    DEVICE_ID.store(id, Ordering::Release);
                                    count += 1;
                                    continue;
                                }
                                #[cfg(feature = "vfs_c2j2b_candidate")]
                                {
                                    if let Some(source) =
                                        crate::persistent_boot_mount::automatic_usb_source(id)
                                    {
                                        if disk.flush().is_ok() {
                                            let automatic = !cfg!(feature = "vfs_c2j2c_on_demand");
                                            install_service_disk(
                                                disk,
                                                physical,
                                                source,
                                                (bus, slot, function),
                                                id,
                                                automatic,
                                            );
                                        } else {
                                            // Preserve the discovered aliases for PARTUUID ambiguity and readiness.
                                            crate::serial_println!(
                                                "[VFS-C2J2B] USB flush refused parent={}",
                                                id
                                            );
                                        }
                                    } else if disk.flush().is_ok() {
                                        // Eligible transport without a unique automatic source remains
                                        // available for authorized on-demand extent selection.
                                        install_service_disk(
                                            disk,
                                            physical,
                                            id,
                                            (bus, slot, function),
                                            id,
                                            false,
                                        );
                                    }
                                    count += 1;
                                    continue;
                                }
                                #[cfg(all(
                                    feature = "vfs_c2i1_candidate",
                                    not(feature = "vfs_c2j2b_candidate")
                                ))]
                                if option_env!("SUNLIGHT_VFS_C2J2A_USB_PCI").is_some_and(
                                    |allowed| {
                                        allowed == alloc::format!("{bus:02x}:{slot:02x}.{function}")
                                    },
                                ) {
                                    let mut marker = [0; 512];
                                    let magic = b"VFS-C2J2A-DISPOSABLE-ONLY!";
                                    let eligible = disk.read_block(0, &mut marker).is_ok()
                                        && marker[400..].starts_with(magic);
                                    if let Some(source) = eligible
                                        .then(|| {
                                            crate::persistent_boot_mount::explicit_usb_source(id)
                                        })
                                        .flatten()
                                    {
                                        if disk.flush().is_ok() {
                                            install_service_disk(
                                                disk,
                                                physical,
                                                source,
                                                (bus, slot, function),
                                                id,
                                            );
                                            return;
                                        }
                                    }
                                    // An explicitly designated controller has no legacy fallback.
                                    crate::storage::DEVICES.lock().remove_disk(id);
                                    crate::serial_println!(
                                        "[VFS-C2J2A] USB reservation refused parent={}",
                                        id
                                    );
                                    return;
                                }
                                #[cfg(not(feature = "vfs_c2j2b_candidate"))]
                                {
                                    *DISK.lock() = Some(disk);
                                    DEVICE_ID.store(id, Ordering::Release);
                                }
                            }
                            Err(e) => {
                                crate::serial_println!(
                                    "[USB-MSC] SCSI/sector profile rejected: {:?}",
                                    e
                                );
                            }
                        }
                        #[cfg(not(feature = "vfs_c2j2b_candidate"))]
                        return;
                        #[cfg(feature = "vfs_c2j2b_candidate")]
                        {
                            count += 1;
                        }
                    }
                    Err(e) => {
                        crate::input_diag::record(
                            Source::Usb,
                            format_args!(
                                "[USB-HW] storage rejected controller bar={bar:#x} error={e:?}"
                            ),
                        );
                        crate::serial_println!("[USB-MSC] controller profile rejected: {:?}", e);
                        // Stop before permitting legacy HID to reinitialize. If halt cannot
                        // be confirmed, retain reservation and all DMA buffers permanently.
                        let mmio = virtual_bar as *mut u8;
                        let op = unsafe { mmio.add(core::ptr::read_volatile(mmio) as usize) };
                        unsafe {
                            let cmd = op.cast::<u32>();
                            core::ptr::write_volatile(cmd, core::ptr::read_volatile(cmd) & !1);
                        }
                        let start = unsafe { core::arch::x86_64::_rdtsc() };
                        let budget = crate::arch::x86_64::interrupts::tsc_hz();
                        while unsafe { core::ptr::read_volatile(op.add(4).cast::<u32>()) } & 1 == 0
                            && unsafe { core::arch::x86_64::_rdtsc() }.wrapping_sub(start) < budget
                        {
                            core::hint::spin_loop();
                        }
                        if unsafe { core::ptr::read_volatile(op.add(4).cast::<u32>()) } & 1 != 0 {
                            RESERVED[count].store(0, Ordering::Release);
                            crate::input_diag::record(
                                Source::Usb,
                                format_args!(
                                    "[USB-HW] storage halt confirmed; released bar={bar:#x}"
                                ),
                            );
                        } else {
                            crate::input_diag::record(
                                Source::Usb,
                                format_args!(
                                    "[USB-HW] storage halt unconfirmed; retained bar={bar:#x}"
                                ),
                            );
                        }
                        count += 1;
                    }
                }
            }
        }
    }
}

#[cfg(feature = "vfs_c2i1_candidate")]
fn install_service_disk(
    disk: Disk<Controller>,
    dma: x86_64::PhysAddr,
    source: u64,
    pci: (u8, u8, u8),
    parent: u64,
    #[cfg(feature = "vfs_c2j2b_candidate")] automatic: bool,
) {
    let (bus, slot, function) = pci;
    let incarnation = disk.geometry().unwrap().identity.incarnation;
    #[cfg(feature = "vfs_c2j2b_candidate")]
    if automatic {
        crate::serial_println!(
            "[VFS-C2J2A] PCI {:02x}:{:02x}.{} lun=0 parent={} source={} incarnation={:?} dma={:#x} bytes={} transport_bytes={}",
            bus, slot, function, parent, source, incarnation,
            dma.as_u64(), crate::usb_xhci::DMA_PAGES * 4096, core::mem::size_of_val(&disk)
        );
    } else {
        crate::serial_println!(
            "[VFS-C2J2C] USB installed unreserved PCI {:02x}:{:02x}.{} lun=0 parent={} source={} incarnation={:?} dma={:#x} bytes={} transport_bytes={}",
            bus, slot, function, parent, source, incarnation,
            dma.as_u64(), crate::usb_xhci::DMA_PAGES * 4096, core::mem::size_of_val(&disk)
        );
    }
    #[cfg(not(feature = "vfs_c2j2b_candidate"))]
    crate::serial_println!(
        "[VFS-C2J2A] PCI {:02x}:{:02x}.{} lun=0 parent={} source={} incarnation={:?} dma={:#x} bytes={} transport_bytes={}",
        bus, slot, function, parent, source, incarnation,
        dma.as_u64(), crate::usb_xhci::DMA_PAGES * 4096, core::mem::size_of_val(&disk)
    );
    crate::vfs_n1j_test::install_usb(
        disk,
        dma,
        source,
        #[cfg(feature = "vfs_c2j2b_candidate")]
        automatic,
    );
}

static QEMU_PREPARED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Exactly one shutdown-only terminal settlement per boot. The owner and the
/// awaiting VFS reply target must match across both PCI fences.
static TERMINAL_SETTLEMENT: spin::Mutex<SettlementLatch> =
    spin::Mutex::new(SettlementLatch::new());

fn check_message_interrupts(command: u32, read_config: impl Fn(u8) -> u32) -> Result<(), InitialFailure> {
    if command & (1 << 20) != 0 {
        let mut next = (read_config(0x34) & 0xff) as u8;
        for _ in 0..48 {
            if next == 0 {
                break;
            }
            if next < 0x40 || next & 3 != 0 {
                return Err(InitialFailure::Denied("invalid PCI capability list"));
            }
            let capability = read_config(next);
            if (capability as u8 == 5 && capability & (1 << 16) != 0)
                || (capability as u8 == 0x11 && capability & (1 << 31) != 0)
            {
                return Err(InitialFailure::Denied(
                    "firmware MSI or MSI-X remains enabled",
                ));
            }
            next = (capability >> 8) as u8;
        }
        if next != 0 {
            return Err(InitialFailure::Denied("unterminated PCI capability list"));
        }
    }

    Ok(())
}

/// One-way PCI fence for the polling owner. Reset and packet retirement
/// remain the owner's responsibility. Readback alone cannot prove drainage.
pub fn terminal_pci_fence(verify_only: bool) -> bool {
    if !DIRECT_REQUESTED || !FIRMWARE_TAKEOVER || !QEMU_PREPARED.load(Ordering::Acquire) {
        return false;
    }
    let (bus, slot, function) = DIRECT_BDF;
    let read = |offset| unsafe { pci_read32(bus, slot, function, offset) };
    let command = read(4);
    if read(0) != 0x000d_1b36
        || !crate::usb_direct_grant::matches_xhci_bar(
            DIRECT_BAR.load(Ordering::Acquire),
            read(0x10),
            read(0x14),
        )
        || command as u16 & (PCI_MEM | PCI_INTX_DISABLE) != PCI_MEM | PCI_INTX_DISABLE
        || check_message_interrupts(command, read).is_err()
    {
        return false;
    }
    if !verify_only {
        unsafe { pci_write32(bus, slot, function, 4, u32::from(command as u16 & !PCI_MASTER)) };
    }
    let after = read(4) as u16;
    crate::serial_println!("[USB-TERM] PCI 00:04.0 verify={verify_only} command={after:#x} MSI/MSIX=off");
    after & (PCI_MASTER | PCI_MEM | PCI_INTX_DISABLE) == PCI_MEM | PCI_INTX_DISABLE
}

/// Shutdown-only terminal settlement entry point. Admits exactly one owner
/// per boot, keeps the awaiting VFS reply target stable across both fences and
/// serializes the shared PCI configuration mechanism. The controller MMIO and
/// DMA remain single-owner and single-threaded, so no cross-core rendezvous is
/// required. Returns false (shutdown refused) on any contract violation.
pub fn terminal_settlement(
    owner: SettlementOwner,
    reply: SettlementOwner,
    verify_only: bool,
    cpu: usize,
) -> bool {
    if !DIRECT_REQUESTED || !FIRMWARE_TAKEOVER || !QEMU_PREPARED.load(Ordering::Acquire) {
        return false;
    }
    let mut latch = TERMINAL_SETTLEMENT.lock();
    let step = if verify_only {
        latch.confirm(owner, reply)
    } else {
        latch.begin(owner, reply)
    };
    if let Err(error) = step {
        crate::serial_println!(
            "[USB-TERM] settlement refused error={error:?} phase={:?} verify={verify_only} cpu={cpu}",
            latch.phase()
        );
        return false;
    }
    let ok = terminal_pci_fence(verify_only);
    latch.note_fence();
    crate::serial_println!(
        "[USB-TERM] settlement phase={:?} verify={verify_only} cpu={cpu} ok={ok} fences={}",
        latch.phase(),
        latch.fences()
    );
    ok
}
