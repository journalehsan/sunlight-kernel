//! Boot discovery for a dedicated xHCI storage controller. Service ownership is opt-in.
use crate::{memory::vmm::VirtualMemoryManager, usb_xhci::Controller};
use core::sync::atomic::{AtomicU64, Ordering};
use sunlight_block::{usb_msc::Disk, BlockDevice};
use sunlight_ipc::input_diag::Source;
use sunlight_virtio::pci::{pci_read32, pci_write32};

pub static DISK: spin::Mutex<Option<Disk<Controller>>> = spin::Mutex::new(None);
pub static DEVICE_ID: AtomicU64 = AtomicU64::new(0);
static RESERVED: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

pub fn reserved(bar: u64) -> bool {
    RESERVED.iter().any(|p| p.load(Ordering::Acquire) == bar)
}

pub fn init(vmm: &mut VirtualMemoryManager, hhdm: u64) {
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
                    let [usb2, usb2_mask, usb3, usb3_mask] =
                        [0xd0, 0xd4, 0xd8, 0xdc].map(|reg| unsafe {
                            pci_read32(bus, slot, function, reg)
                        });
                    crate::input_diag::record(Source::Usb, format_args!(
                        "[USB-HW] PCI {:02x}:{:02x}.{} 8086:8c31 USB2PR={:#x} USB2PRM={:#x} USB3_PSSEN={:#x} USB3PRM={:#x}",
                        bus, slot, function, usb2, usb2_mask, usb3, usb3_mask,
                    ));
                }
                let low = unsafe { pci_read32(bus, slot, function, 0x10) };
                if low & 1 != 0 || low & !15 == 0 {
                    continue;
                }
                let wide = (low >> 1) & 3 == 2;
                let high = if wide {
                    unsafe { pci_read32(bus, slot, function, 0x14) }
                } else {
                    0
                };
                let bar = (low & !15) as u64 | ((high as u64) << 32);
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
                crate::input_diag::record(Source::Usb, format_args!(
                    "[USB-HW] storage probe PCI {bus:02x}:{slot:02x}.{function} bar={bar:#x}"
                ));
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
                        crate::input_diag::record(Source::Usb, format_args!(
                            "[USB-HW] kernel retains controller bar={bar:#x}"
                        ));
                        // Keep ownership even on SCSI/geometry rejection. Ring-3 cannot reset this controller.
                        match Disk::initialize(controller) {
                            Ok(mut disk) => {
                                let operations = sunlight_block::registry::READ
                                    | sunlight_block::registry::WRITE
                                    | sunlight_block::registry::FLUSH
                                    | sunlight_block::registry::USB;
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
                                #[cfg(feature = "vfs_c2j2b_candidate")]
                                {
                                    if let Some(source) = crate::persistent_boot_mount::automatic_usb_source(id) {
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
                                            crate::serial_println!("[VFS-C2J2B] USB flush refused parent={}", id);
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
                                #[cfg(all(feature = "vfs_c2i1_candidate", not(feature = "vfs_c2j2b_candidate")))]
                                if option_env!("SUNLIGHT_VFS_C2J2A_USB_PCI").is_some_and(|allowed| {
                                    allowed == alloc::format!("{bus:02x}:{slot:02x}.{function}")
                                }) {
                                    let mut marker = [0; 512];
                                    let magic = b"VFS-C2J2A-DISPOSABLE-ONLY!";
                                    let eligible = disk.read_block(0, &mut marker).is_ok()
                                        && marker[400..].starts_with(magic);
                                    if let Some(source) = eligible.then(|| {
                                        crate::persistent_boot_mount::explicit_usb_source(id)
                                    }).flatten() {
                                        if disk.flush().is_ok() {
                                            install_service_disk(disk, physical, source, (bus, slot, function), id);
                                            return;
                                        }
                                    }
                                    // An explicitly designated controller has no legacy fallback.
                                    crate::storage::DEVICES.lock().remove_disk(id);
                                    crate::serial_println!("[VFS-C2J2A] USB reservation refused parent={}", id);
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
                        { count += 1; }
                    }
                    Err(e) => {
                        crate::input_diag::record(Source::Usb, format_args!(
                            "[USB-HW] storage rejected controller bar={bar:#x} error={e:?}"
                        ));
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
                            crate::input_diag::record(Source::Usb, format_args!(
                                "[USB-HW] storage halt confirmed; released bar={bar:#x}"
                            ));
                        } else {
                            crate::input_diag::record(Source::Usb, format_args!(
                                "[USB-HW] storage halt unconfirmed; retained bar={bar:#x}"
                            ));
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
    crate::vfs_n1j_test::install_usb(disk, dma, source, #[cfg(feature = "vfs_c2j2b_candidate")] automatic);
}
